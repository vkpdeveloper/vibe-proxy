package auth

import (
	"net/http"
	"testing"
	"time"

	internallogging "github.com/router-for-me/CLIProxyAPI/v8/internal/logging"
	"github.com/router-for-me/CLIProxyAPI/v8/internal/registry"
	cliproxyexecutor "github.com/router-for-me/CLIProxyAPI/v8/sdk/cliproxy/executor"
)

func TestClaudeCapacityRestoresCredentialAfterWeeklyReset(t *testing.T) {
	const id, model = "claude-capacity-reset", "claude-capacity-opus"
	m := NewManager(nil, &QuotaDrainSelector{}, nil)
	store := &recordingCooldownStore{}
	m.SetCooldownStateStore(store)
	reg := registry.GetGlobalRegistry()
	reg.RegisterClient(id, "claude", []*registry.ModelInfo{{ID: model}})
	t.Cleanup(func() { reg.UnregisterClient(id) })
	if _, err := m.Register(t.Context(), &Auth{ID: id, Provider: "claude", Status: StatusActive}); err != nil {
		t.Fatal(err)
	}

	ctx := internallogging.WithResponseHeadersHolder(t.Context())
	internallogging.SetResponseHeaders(ctx, http.Header{
		"Anthropic-Ratelimit-Unified-7d-Status":            {"rejected"},
		"Anthropic-Ratelimit-Unified-Representative-Claim": {"seven_day"},
	})
	retry := 14 * time.Hour
	m.MarkResult(ctx, Result{AuthID: id, Provider: "claude", Model: model, CredentialScope: true,
		RetryAfter: &retry, Error: &Error{HTTPStatus: http.StatusTooManyRequests}})
	if reg.GetModelCount(model) != 0 || len(store.getRecords()) == 0 {
		t.Fatal("expected a persisted cooldown and unavailable model after 429")
	}

	now := time.Now()
	// Weekly-only accounts retain their original reset date after redemption.
	m.UpdateCapacity(id, CapacityState{Provider: "claude", Supported: true, FetchedAt: now, StaleAt: now.Add(time.Minute),
		Windows: []CapacityWindow{{ID: "seven-day", Routing: true, Known: true, RemainingPercent: 100, ResetAt: now.Add(retry)}},
	})
	if _, err := m.scheduler.pickSingle(t.Context(), "claude", model, cliproxyexecutor.Options{}, nil); err != nil {
		t.Fatalf("routing after reset: %v", err)
	}
	if reg.GetModelCount(model) != 1 || len(store.getRecords()) != 0 {
		t.Fatal("stale cooldown remained in registry or persistent store")
	}
}

func TestClaudeCapacityRequiresFreshRecoveryEvidence(t *testing.T) {
	now := time.Now()
	for name, change := range map[string]func(*Auth, *CapacityState){
		"poll started before rejection": func(a *Auth, s *CapacityState) { s.FetchedAt = a.UpdatedAt.Add(-time.Second) },
		"last poll failed":              func(_ *Auth, s *CapacityState) { s.LastError = "unavailable" },
		"expired snapshot":              func(_ *Auth, s *CapacityState) { s.StaleAt = now.Add(-time.Minute) },
		"still at limit":                func(_ *Auth, s *CapacityState) { s.ResetGrants = []byte(`{"at_limit":true}`) },
		"exhausted session": func(_ *Auth, s *CapacityState) {
			s.Windows = append(s.Windows, CapacityWindow{ID: "five-hour", Known: true, Routing: true, HardExhausted: true})
		},
		"missing rejected session": func(a *Auth, _ *CapacityState) {
			a.Quota.cooldownSignals = map[string]string{"Anthropic-Ratelimit-Unified-5h-Status": "rejected"}
		},
		"unrelated window": func(_ *Auth, s *CapacityState) { s.Windows[0].ID = "seven-day-fable" },
		"disabled":         func(a *Auth, _ *CapacityState) { a.Disabled = true },
		"model only":       func(a *Auth, _ *CapacityState) { a.Quota.Reason = "quota" },
		"forced cooldown": func(a *Auth, _ *CapacityState) {
			a.forceCooldownSeeded = true
			a.credQuotaForceUntil = now.Add(time.Hour)
		},
	} {
		t.Run(name, func(t *testing.T) {
			a := &Auth{Provider: "claude", UpdatedAt: now.Add(-time.Minute),
				Quota: QuotaState{Exceeded: true, Reason: "credential_quota", NextRecoverAt: now.Add(time.Hour)}}
			s := CapacityState{Provider: "claude", Supported: true, FetchedAt: now, StaleAt: now.Add(time.Minute),
				Windows: []CapacityWindow{{ID: "seven-day", Known: true, Routing: true, RemainingPercent: 100}}}
			change(a, &s)
			if claudeCapacityRestored(a, s, now) {
				t.Fatal("unexpected recovery")
			}
		})
	}
}

func TestClaudeCapacityPreservesIndependentModelLimit(t *testing.T) {
	m := NewManager(nil, nil, nil)
	const id = "claude-independent-limit"
	if _, err := m.Register(t.Context(), &Auth{ID: id, Provider: "claude", Status: StatusActive}); err != nil {
		t.Fatal(err)
	}
	delay := time.Hour
	result := Result{AuthID: id, Provider: "claude", Model: "limited", RetryAfter: &delay, Error: &Error{HTTPStatus: http.StatusTooManyRequests}}
	m.MarkResult(t.Context(), result)
	delay = 14 * time.Hour
	result.Model = "other"
	result.CredentialScope = true
	m.MarkResult(t.Context(), result)
	now := time.Now()
	m.UpdateCapacity(id, CapacityState{Provider: "claude", Supported: true, FetchedAt: now, StaleAt: now.Add(time.Minute),
		Windows: []CapacityWindow{{ID: "seven-day", Known: true, Routing: true, RemainingPercent: 100}}})
	a, _ := m.GetByID(id)
	if blocked, _, _ := isAuthBlockedForModel(a, "other", now); blocked {
		t.Fatal("shared quota was not released")
	}
	if blocked, _, until := isAuthBlockedForModel(a, "limited", now); !blocked || until.After(now.Add(time.Hour)) {
		t.Fatalf("independent limit lost: blocked=%v until=%v", blocked, until)
	}
}
