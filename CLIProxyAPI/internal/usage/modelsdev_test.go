package usage

import (
	"fmt"
	"math"
	"net/http"
	"net/http/httptest"
	"testing"
	"time"

	coreusage "github.com/router-for-me/CLIProxyAPI/v8/sdk/cliproxy/usage"
)

const openAIPrices = `{
	"id":"openai",
	"models":{
		"gpt-6.3-astra":{"cost":{"multipliers":[{"when":{"service_tier":{"equals":"priority"}},"factor":{"text":2}}],"text":{
			"input":{"price":8,"cache":{"read":0.4,"write":{"30m":10,"12h":20}},
				"overrides":[{"when":{"context":{"gt":272000}},"price":16,"cache":{"read":0.8,"write":{"30m":20,"12h":40}}}]},
			"output":{"price":40,"overrides":[{"when":{"context":{"gt":272000}},"price":60}]}
		}}},
		"gpt-image-2":{"type":"image","cost":{
			"text":{"input":{"price":5,"cache":{"read":1.25}}},
			"image":{"input":{"price":8,"cache":{"read":2}},"output":{"price":30}}
		}},
		"incomplete":{"cost":{"text":{"input":{"price":1}}}},
		"invalid":{"cost":{"text":{"input":{"price":-1},"output":{"price":1}}}}
	}
}`

func TestModelsDevRefreshRepricesUsageAndSurvivesRestart(t *testing.T) {
	dir := t.TempDir()
	store, err := NewStore(dir, "", true)
	if err != nil {
		t.Fatal(err)
	}
	at := time.Date(2026, 12, 27, 10, 0, 0, 0, time.UTC)
	record := coreusage.Record{
		Provider: "codex", Model: "gpt-6.3-astra", APIKey: "test-key", RequestedAt: at, ServiceTier: "priority",
		Detail: coreusage.Detail{
			InputTokens: 100_000, OutputTokens: 10_000, CachedTokens: 60_000,
			CacheCreationTokens: 20_000, CacheCreation12hTokens: coreusage.Int64Ptr(5_000),
		},
	}
	store.HandleUsage(t.Context(), record)
	record.RequestedAt = at.Add(time.Second)
	record.Failed = true
	store.HandleUsage(t.Context(), record)
	before := store.Report(Filter{})
	if before.Totals.UnpricedRequests != 1 {
		t.Fatalf("expected one successful request missing a price, got %+v", before.Totals)
	}
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		switch r.URL.Path {
		case "/openai.json":
			_, _ = fmt.Fprint(w, openAIPrices)
		case "/bad":
			_, _ = fmt.Fprint(w, `{"id":"openai","models":{}}`)
		default:
			w.WriteHeader(http.StatusServiceUnavailable)
		}
	}))
	defer server.Close()
	if err := store.refreshPricing(t.Context(), "openai", server.URL+"/openai.json"); err != nil {
		t.Fatal(err)
	}
	key := before.ByClientKey[0].ClientKeyID
	check := func(s *Store, wantCount int64, wantUSD float64) {
		t.Helper()
		got := s.Report(Filter{ClientKeyID: key})
		if got.Totals.PricedRequests != wantCount || got.Totals.Failed != 1 || len(got.UnpricedModels) != 0 ||
			len(got.ByProviderModel) != 1 || math.Abs(got.ByProviderModel[0].EstimatedUSD-wantUSD) > 1e-9 {
			t.Fatalf("report after refresh = %+v, want %d priced and $%f", got.Totals, wantCount, wantUSD)
		}
		snapshot := s.ClientUsage(key, at, at, at.Add(time.Minute))
		if math.Abs(snapshot.DailyUSD-wantUSD) > 1e-9 {
			t.Fatalf("daily client spend = %f, want %f", snapshot.DailyUSD, wantUSD)
		}
	}
	// 20k input, 60k cached, 15k short writes, 5k long writes and 10k output, at priority.
	check(store, 1, 1.668)
	record.Failed = false
	record.ServiceTier = "default"
	record.RequestedAt = at.Add(2 * time.Second)
	record.Detail = coreusage.Detail{InputTokens: 300_000, CachedTokens: 50_000, OutputTokens: 1_000}
	store.HandleUsage(t.Context(), record)
	check(store, 2, 1.668+4.1)
	if cost := store.Events()[2].Cost; !cost.LongContext || cost.SourceURL != modelsDevURL+"openai.json" {
		t.Fatalf("long-context price = %+v", cost)
	}
	for _, path := range []string{"/bad", "/unavailable"} {
		if err := store.refreshPricing(t.Context(), "openai", server.URL+path); err == nil {
			t.Fatalf("accepted bad prices from %s", path)
		}
	}
	check(store, 2, 1.668+4.1)
	reloaded, err := NewStore(dir, "", true)
	if err != nil {
		t.Fatal(err)
	}
	check(reloaded, 2, 1.668+4.1)
}

func TestModelsDevExactPriceOverridesOlderWildcard(t *testing.T) {
	store, err := NewStore(t.TempDir(), "", true)
	if err != nil {
		t.Fatal(err)
	}
	store.HandleUsage(t.Context(), coreusage.Record{
		Provider: "claude", Model: "claude-opus-5-6",
		Detail: coreusage.Detail{InputTokens: 1_000_000, OutputTokens: 1_000_000, CacheReadTokens: 1_000_000,
			CacheCreationTokens: 1_000_000, CacheCreation1hTokens: coreusage.Int64Ptr(500_000)},
	})
	rules, err := parseModelsDevPricing("anthropic", []byte(`{"id":"anthropic","models":{
		"claude-opus-5-6":{"cost":{"text":{"input":{"price":4,"cache":{"read":0.2,"write":{"5m":5,"1h":8}}},"output":{"price":20}}}}
	}}`))
	if err != nil {
		t.Fatal(err)
	}
	if err := store.updatePrices("anthropic", rules); err != nil {
		t.Fatal(err)
	}
	if cost := store.Events()[0].Cost; cost.RuleID != "anthropic-claude-opus-5-6" || math.Abs(cost.TotalUSD-30.7) > 1e-9 {
		t.Fatalf("expected separate input, read and write prices, got %+v", cost)
	}
}

func TestModelsDevImageTokenPrices(t *testing.T) {
	rules, err := parseModelsDevPricing("openai", []byte(openAIPrices))
	if err != nil || len(rules) != 2 {
		t.Fatalf("expected two models with usable prices, got %d: %v", len(rules), err)
	}
	store, err := NewStore(t.TempDir(), "", true)
	if err != nil {
		t.Fatal(err)
	}
	if err := store.updatePrices("openai", rules); err != nil {
		t.Fatal(err)
	}
	store.HandleUsage(t.Context(), coreusage.Record{
		Provider: "codex", Model: "gpt-image-2",
		Detail: coreusage.Detail{InputTokens: 100_000, OutputTokens: 100_000, CachedTokens: 20_000,
			ImageInputTokens: coreusage.Int64Ptr(50_000), CachedImageTokens: coreusage.Int64Ptr(10_000)},
	})
	if got := store.Events()[0].Cost.TotalUSD; math.Abs(got-3.5525) > 1e-9 {
		t.Fatalf("mixed image and text cost = %f, want 3.5525", got)
	}
}
