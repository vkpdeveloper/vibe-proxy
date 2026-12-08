package auth

import (
	"context"
	"testing"
	"time"

	"github.com/router-for-me/CLIProxyAPI/v8/internal/clientpolicy"
	cliproxyexecutor "github.com/router-for-me/CLIProxyAPI/v8/sdk/cliproxy/executor"
)

// A client key limited to two Claude accounts drains exactly those two, in quota order,
// and never falls back to other accounts. Providers without a selection stay open.
func TestSchedulerQuotaDrain_ClientKeyDrainsOnlyAllowedAuths(t *testing.T) {
	now := time.Now()
	reset := now.Add(3 * time.Hour)
	capacity := func(remaining float64) CapacityState {
		return quotaDrainTestCapacity(now, now.Add(time.Hour), quotaDrainTestWindow(remaining, reset))
	}
	first := &Auth{ID: "first.json", Provider: "claude", Capacity: capacity(40)}
	second := &Auth{ID: "second.json", Provider: "claude", Capacity: capacity(70)}
	other := &Auth{ID: "other.json", Provider: "claude", Capacity: capacity(10)}
	codex := &Auth{ID: "codex.json", Provider: "codex"}
	scheduler := newSchedulerForTest(&QuotaDrainSelector{}, first, second, other, codex)

	ctx := clientpolicy.WithDecision(context.Background(), clientpolicy.Decision{
		Managed:      true,
		AllowedAuths: map[string][]string{"claude": {"first.json", "second.json"}},
	})
	pick := func(ctx context.Context, provider string) (string, error) {
		got, err := scheduler.pickSingle(ctx, provider, "", cliproxyexecutor.Options{}, nil)
		if err != nil {
			return "", err
		}
		return got.ID, nil
	}

	if got, _ := pick(context.Background(), "claude"); got != "other.json" {
		t.Fatalf("unrestricted pick = %q, want other.json", got)
	}
	if got, _ := pick(ctx, "claude"); got != "first.json" {
		t.Fatalf("restricted pick = %q, want first.json", got)
	}

	first.Capacity = capacity(0)
	scheduler.upsertAuth(first)
	if got, _ := pick(ctx, "claude"); got != "second.json" {
		t.Fatalf("pick after first.json is exhausted = %q, want second.json", got)
	}

	second.Capacity = capacity(0)
	scheduler.upsertAuth(second)
	if got, err := pick(ctx, "claude"); err == nil {
		t.Fatalf("pick with every allowed auth exhausted = %q, want an error", got)
	}

	if got, _ := pick(ctx, "codex"); got != "codex.json" {
		t.Fatalf("codex pick = %q, want codex.json (no codex selection)", got)
	}
}

// limitedKeyPinFixture returns two accounts a key may use plus a third that outranks
// both, so the shared (unrestricted) pin lands outside the key's selection.
func limitedKeyPinFixture(now time.Time) (social, kuru, other *Auth, limited context.Context) {
	social, kuru = quotaPinTestAccounts(now)
	other = &Auth{ID: "other", Provider: "claude", Capacity: quotaPinTestWindows(now, 100, time.Time{}, 80, now.Add(20*time.Hour))}
	limited = clientpolicy.WithDecision(context.Background(), clientpolicy.Decision{
		Managed:      true,
		AllowedAuths: map[string][]string{"claude": {"kuru", "social"}},
	})
	return social, kuru, other, limited
}

// A limited key keeps its own pin: it stays on one of its accounts until that account's
// window is exhausted, and its picks never move the pin other keys share.
func TestSchedulerQuotaDrain_LimitedKeyKeepsItsOwnPin(t *testing.T) {
	now := time.Now()
	social, kuru, other, limited := limitedKeyPinFixture(now)
	scheduler := newSchedulerForTest(&QuotaDrainSelector{}, social, kuru, other)
	pick := func(ctx context.Context) string {
		t.Helper()
		got, err := scheduler.pickSingle(ctx, "claude", "", cliproxyexecutor.Options{}, nil)
		if err != nil {
			t.Fatalf("pickSingle() error = %v", err)
		}
		return got.ID
	}
	unrestricted := context.Background()

	if got := pick(unrestricted); got != "other" {
		t.Fatalf("unrestricted pick = %q, want other", got)
	}
	if got := pick(limited); got != "kuru" {
		t.Fatalf("limited pick = %q, want kuru", got)
	}

	// Heavy use drops kuru below social's urgency; the limited key's pin holds.
	kuru.Capacity = quotaPinTestWindows(now, 5, now.Add(4*time.Hour), 10, now.Add(34*time.Hour))
	scheduler.upsertAuth(kuru)
	if got := pick(limited); got != "kuru" {
		t.Fatalf("limited pick with drained kuru = %q, want pinned kuru", got)
	}
	if got := pick(unrestricted); got != "other" {
		t.Fatalf("unrestricted pick after limited picks = %q, want other", got)
	}

	// Kuru's 5h window is exhausted: the limited key moves to its other account.
	kuru.Capacity = quotaPinTestWindows(now, 0, now.Add(2*time.Hour), 10, now.Add(34*time.Hour))
	scheduler.upsertAuth(kuru)
	if got := pick(limited); got != "social" {
		t.Fatalf("limited pick with exhausted kuru = %q, want social", got)
	}
	if got := pick(limited); got != "social" {
		t.Fatalf("repeat limited pick = %q, want social", got)
	}
}

// The legacy selector path receives already-filtered candidates; a limited key must not
// reset the pin other keys share, and must keep its own.
func TestQuotaDrainSelector_LimitedKeyKeepsItsOwnPin(t *testing.T) {
	now := time.Now()
	social, kuru, other, limited := limitedKeyPinFixture(now)
	selector := &QuotaDrainSelector{}
	pick := func(ctx context.Context, auths ...*Auth) string {
		t.Helper()
		got, err := selector.Pick(ctx, "claude", "", cliproxyexecutor.Options{}, auths)
		if err != nil {
			t.Fatalf("Pick() error = %v", err)
		}
		return got.ID
	}
	unrestricted := context.Background()

	if got := pick(unrestricted, social, kuru, other); got != "other" {
		t.Fatalf("unrestricted pick = %q, want other", got)
	}
	// Heavy use drops other below the rest; only its pin keeps unrestricted traffic there.
	other.Capacity = quotaPinTestWindows(now, 5, now.Add(4*time.Hour), 10, now.Add(20*time.Hour))
	if got := pick(limited, social, kuru); got != "kuru" {
		t.Fatalf("limited pick = %q, want kuru", got)
	}
	kuru.Capacity = quotaPinTestWindows(now, 5, now.Add(4*time.Hour), 10, now.Add(34*time.Hour))
	if got := pick(limited, social, kuru); got != "kuru" {
		t.Fatalf("limited pick with drained kuru = %q, want pinned kuru", got)
	}
	if got := pick(unrestricted, social, kuru, other); got != "other" {
		t.Fatalf("unrestricted pick after limited picks = %q, want pinned other", got)
	}
}
