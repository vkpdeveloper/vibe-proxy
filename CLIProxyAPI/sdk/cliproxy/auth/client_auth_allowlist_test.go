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
