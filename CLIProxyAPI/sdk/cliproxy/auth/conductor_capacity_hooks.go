package auth

import (
	"context"
	"strings"
	"time"

	"github.com/MoeForge/moego/ojson"
)

// RequestQuotaRefresh wakes the existing collector after a dashboard reset.
func (m *Manager) RequestQuotaRefresh() {
	m.mu.RLock()
	notify := m.quotaRefreshNotifier
	m.mu.RUnlock()
	if notify != nil {
		notify()
	}
}

// UpdateCapacity replaces the runtime-only proactive quota snapshot for an auth.
// Recovery updates the separate cooldown store. Polling never rewrites
// credential files or invokes credential lifecycle hooks.
func (m *Manager) UpdateCapacity(authID string, state CapacityState) bool {
	if m == nil || strings.TrimSpace(authID) == "" {
		return false
	}
	state.Provider = strings.ToLower(strings.TrimSpace(state.Provider))
	if len(state.Windows) > 0 {
		state.Windows = append([]CapacityWindow(nil), state.Windows...)
	}

	m.mu.Lock()
	auth := m.auths[authID]
	if auth == nil {
		m.mu.Unlock()
		return false
	}
	now := time.Now()
	restored := claudeCapacityRestored(auth, state, now)
	auth.Capacity = state
	if restored {
		releaseCredentialQuota(auth, auth, now)
		delete(m.quotaFailureCounts, authID)
		auth.Generation++
		auth.UpdatedAt = now
	}
	snapshot := auth.Clone()
	m.mu.Unlock()

	if restored {
		m.publishQuotaState(snapshot, now)
		m.persistCooldownStates(context.Background())
	} else if m.scheduler != nil {
		m.scheduler.upsertAuth(snapshot)
	}
	return true
}

// Claude can restore usage without changing the weekly reset date. Only a
// successful usage request started after the 429 can supersede that cooldown.
func claudeCapacityRestored(auth *Auth, state CapacityState, now time.Time) bool {
	if state.Provider != "claude" || executorKeyFromAuth(auth) != "claude" ||
		!auth.Quota.Exceeded || auth.Quota.Reason != "credential_quota" || !auth.Quota.NextRecoverAt.After(now) ||
		isAuthDisabled(auth) || hasUnauthorizedAuthFailure(auth) || effectiveCredQuotaForceUntil(auth).After(now) {
		return false
	}
	if !state.Supported || state.LastError != "" || state.FetchedAt.After(now) ||
		!state.FetchedAt.After(auth.UpdatedAt) || !state.FetchedAt.After(auth.Capacity.FetchedAt) ||
		!state.FetchedAt.After(auth.Quota.ObservedAt) ||
		!state.StaleAt.After(now) || ojson.GetBytesNoCopy(state.ResetGrants, "at_limit").Bool() {
		return false
	}

	var weekly, session bool
	for _, window := range state.Windows {
		if window.ID != "seven-day" && window.ID != "five-hour" {
			continue
		}
		if !window.Known || !window.Routing || window.HardExhausted || normalizedCapacityPercent(window.RemainingPercent) == 0 ||
			(!window.ResetAt.IsZero() && !window.ResetAt.After(now)) {
			return false
		}
		weekly = weekly || window.ID == "seven-day"
		session = session || window.ID == "five-hour"
	}
	// Some plans have no session window. A missing window is not proof of
	// recovery if the upstream rejection explicitly identified that limit.
	signals := auth.Quota.cooldownSignals
	sessionRejected := strings.EqualFold(signals["Anthropic-Ratelimit-Unified-5h-Status"], "rejected") ||
		strings.EqualFold(signals["Anthropic-Ratelimit-Unified-Representative-Claim"], "five_hour")
	return weekly && (session || !sessionRejected)
}

// RecordRoutingSelection marks authID as the provider's current routing choice.
// The marker is runtime-only and remains visible to management clients for ten
// minutes after the most recent selection.
func (m *Manager) RecordRoutingSelection(authID, model string) bool {
	if m == nil || strings.TrimSpace(authID) == "" {
		return false
	}
	now := time.Now().UTC()
	m.mu.Lock()
	selected := m.auths[authID]
	if selected == nil {
		m.mu.Unlock()
		return false
	}
	provider := executorKeyFromAuth(selected)
	for _, auth := range m.auths {
		if auth == nil || auth.ID == authID || executorKeyFromAuth(auth) != provider {
			continue
		}
		auth.RoutingSelection = RoutingSelectionState{}
	}
	selected.RoutingSelection = RoutingSelectionState{
		Selected:   true,
		Model:      strings.TrimSpace(model),
		SelectedAt: now,
		ExpiresAt:  now.Add(routingSelectionTTL),
	}
	m.mu.Unlock()
	return true
}

// routeReadyAuths filters out auths blocked for the given model so quota-drain
// selection only ranks credentials that can actually serve the request.
func (m *Manager) routeReadyAuths(auths []*Auth, routeModel string, now time.Time) []*Auth {
	ready := make([]*Auth, 0, len(auths))
	for _, candidate := range auths {
		checkModel := m.selectionModelForAuth(candidate, routeModel)
		blocked, _, _ := isAuthBlockedForModel(candidate, checkModel, now)
		if !blocked {
			ready = append(ready, candidate)
		}
	}
	return ready
}

func selectorUsesQuotaDrain(selector Selector) bool {
	switch typed := selector.(type) {
	case *QuotaDrainSelector:
		return true
	case *SessionAffinitySelector:
		return typed != nil && selectorUsesQuotaDrain(typed.fallback)
	default:
		return false
	}
}
