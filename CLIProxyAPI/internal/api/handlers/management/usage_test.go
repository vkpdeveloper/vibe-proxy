package management

import (
	"context"
	"net/http"
	"net/http/httptest"
	"path/filepath"
	"testing"
	"time"

	"github.com/MoeForge/moego/json"
	"github.com/gin-gonic/gin"
	"github.com/router-for-me/CLIProxyAPI/v8/internal/redisqueue"
	usageledger "github.com/router-for-me/CLIProxyAPI/v8/internal/usage"
	coreusage "github.com/router-for-me/CLIProxyAPI/v8/sdk/cliproxy/usage"
)

func TestGetUsageCostsFiltersByDatesAndBreakdown(t *testing.T) {
	dir := t.TempDir()
	store, errStore := usageledger.NewStore(filepath.Join(dir, "usage"), filepath.Join(dir, "logs"), true)
	if errStore != nil {
		t.Fatalf("NewStore() error = %v", errStore)
	}
	for _, record := range []struct{ at, provider, account, model string }{
		{"2026-09-01T23:59:59Z", "claude", "a@example.com", "claude-opus-5-5"},
		{"2026-09-02T00:00:00Z", "claude", "a@example.com", "claude-opus-5-5"},
		{"2026-09-02T23:59:59Z", "claude", "b@example.com", "claude-sonnet-5-5"},
		{"2026-09-03T00:00:00Z", "codex", "a@example.com", "gpt-5.4"},
	} {
		at, errParse := time.Parse(time.RFC3339, record.at)
		if errParse != nil {
			t.Fatalf("parse %q: %v", record.at, errParse)
		}
		store.HandleUsage(context.Background(), coreusage.Record{
			Provider:    record.provider,
			Model:       record.model,
			Source:      record.account,
			AuthType:    "oauth",
			RequestedAt: at,
			Detail:      coreusage.Detail{InputTokens: 10, OutputTokens: 10, TotalTokens: 20},
		})
	}
	h := &Handler{usageStore: store}

	for _, tc := range []struct {
		query    string
		status   int
		requests int64
	}{
		{"", http.StatusOK, 4},
		// Both dates are included, so one date twice is that whole UTC day.
		{"?from=2026-09-02&to=2026-09-02", http.StatusOK, 2},
		{"?from=2026-09-02&to=2026-09-03", http.StatusOK, 3},
		{"?provider=claude", http.StatusOK, 3},
		{"?account=a%40example.com", http.StatusOK, 3},
		{"?provider=claude&model=claude-sonnet-5-5", http.StatusOK, 1},
		{"?provider=codex&model=claude-sonnet-5-5", http.StatusOK, 0},
		{"?from=2026-09-02&to=2026-09-02&account=a%40example.com", http.StatusOK, 1},
		{"?from=2026-09-03&to=2026-09-02", http.StatusBadRequest, 0},
		{"?from=nope", http.StatusBadRequest, 0},
	} {
		rec := httptest.NewRecorder()
		ginCtx, _ := gin.CreateTestContext(rec)
		ginCtx.Request = httptest.NewRequest(http.MethodGet, "/v8/management/usage-costs"+tc.query, nil)
		h.GetUsageCosts(ginCtx)
		if rec.Code != tc.status {
			t.Fatalf("%q: status = %d, want %d body=%s", tc.query, rec.Code, tc.status, rec.Body.String())
		}
		if tc.status != http.StatusOK {
			continue
		}
		var report usageledger.Report
		if errUnmarshal := json.Unmarshal(rec.Body.Bytes(), &report); errUnmarshal != nil {
			t.Fatalf("%q: unmarshal report: %v", tc.query, errUnmarshal)
		}
		if report.Totals.Requests != tc.requests {
			t.Errorf("%q: requests = %d, want %d", tc.query, report.Totals.Requests, tc.requests)
		}
	}
}

func TestGetUsageQueuePopsRequestedRecords(t *testing.T) {
	withManagementUsageQueue(t, func() {
		redisqueue.Enqueue([]byte(`{"id":1}`))
		redisqueue.Enqueue([]byte(`{"id":2}`))
		redisqueue.Enqueue([]byte(`{"id":3}`))

		rec := httptest.NewRecorder()
		ginCtx, _ := gin.CreateTestContext(rec)
		ginCtx.Request = httptest.NewRequest(http.MethodGet, "/v0/management/usage-queue?count=2", nil)

		h := &Handler{}
		h.GetUsageQueue(ginCtx)

		if rec.Code != http.StatusOK {
			t.Fatalf("status = %d, want %d body=%s", rec.Code, http.StatusOK, rec.Body.String())
		}

		var payload []json.RawMessage
		if errUnmarshal := json.Unmarshal(rec.Body.Bytes(), &payload); errUnmarshal != nil {
			t.Fatalf("unmarshal response: %v", errUnmarshal)
		}
		if len(payload) != 2 {
			t.Fatalf("response records = %d, want 2", len(payload))
		}
		requireRecordID(t, payload[0], 1)
		requireRecordID(t, payload[1], 2)

		remaining := redisqueue.PopOldest(10)
		if len(remaining) != 1 || string(remaining[0]) != `{"id":3}` {
			t.Fatalf("remaining queue = %q, want third item only", remaining)
		}
	})
}

func TestGetUsageQueueInvalidCountDoesNotPop(t *testing.T) {
	withManagementUsageQueue(t, func() {
		redisqueue.Enqueue([]byte(`{"id":1}`))

		rec := httptest.NewRecorder()
		ginCtx, _ := gin.CreateTestContext(rec)
		ginCtx.Request = httptest.NewRequest(http.MethodGet, "/v0/management/usage-queue?count=0", nil)

		h := &Handler{}
		h.GetUsageQueue(ginCtx)

		if rec.Code != http.StatusBadRequest {
			t.Fatalf("status = %d, want %d body=%s", rec.Code, http.StatusBadRequest, rec.Body.String())
		}

		remaining := redisqueue.PopOldest(10)
		if len(remaining) != 1 || string(remaining[0]) != `{"id":1}` {
			t.Fatalf("remaining queue = %q, want original item", remaining)
		}
	})
}

func withManagementUsageQueue(t *testing.T, fn func()) {
	t.Helper()

	prevQueueEnabled := redisqueue.Enabled()
	redisqueue.SetEnabled(false)
	redisqueue.SetEnabled(true)

	defer func() {
		redisqueue.SetEnabled(false)
		redisqueue.SetEnabled(prevQueueEnabled)
	}()

	fn()
}

func requireRecordID(t *testing.T, raw json.RawMessage, want int) {
	t.Helper()

	var payload struct {
		ID int `json:"id"`
	}
	if errUnmarshal := json.Unmarshal(raw, &payload); errUnmarshal != nil {
		t.Fatalf("unmarshal record: %v", errUnmarshal)
	}
	if payload.ID != want {
		t.Fatalf("record id = %d, want %d", payload.ID, want)
	}
}
