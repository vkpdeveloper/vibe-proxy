package usage

import (
	"context"
	"errors"
	"fmt"
	"io"
	"net/http"
	"os"
	"path/filepath"
	"reflect"
	"strings"
	"time"

	"github.com/MoeForge/moego/json"
	"github.com/MoeForge/moego/ojson"
	"github.com/router-for-me/CLIProxyAPI/v8/internal/registry"
	"github.com/router-for-me/CLIProxyAPI/v8/internal/thinking"
	log "github.com/sirupsen/logrus"
)

const (
	modelsDevURL    = "https://models.dev/experimental/v2.0/providers/"
	pricingFileName = "models-dev-pricing.json"
)

type modelsDevPricing struct {
	AsOf  string                 `json:"as_of"`
	Rules map[string]PricingRule `json:"rules"`
}

// Use first-party API prices even when a subscription or relay served the request.
// The v2 provider feeds include long-context thresholds and cache write durations.
func (s *Store) StartPricingUpdater(ctx context.Context) {
	for _, provider := range []string{"openai", "anthropic", "google", "xai", "meta", "moonshotai"} {
		go func() {
			for ctx.Err() == nil {
				delay := registry.ModelsRefreshInterval
				if err := s.refreshPricing(ctx, provider, modelsDevURL+provider+".json"); err != nil && ctx.Err() == nil {
					log.WithError(err).WithField("provider", provider).Warn("usage: retaining previous prices after models.dev refresh failed")
					delay = 5 * time.Minute
				}
				select {
				case <-ctx.Done():
					return
				case <-time.After(delay):
				}
			}
		}()
	}
}

func (s *Store) loadCachedPricing() {
	s.modelsDev.Rules = make(map[string]PricingRule)
	raw, err := os.ReadFile(filepath.Join(s.dir, pricingFileName))
	if errors.Is(err, os.ErrNotExist) {
		return
	}
	var cached modelsDevPricing
	if err == nil {
		err = json.Unmarshal(raw, &cached)
	}
	if err != nil {
		log.WithError(err).Warn("usage: could not load cached models.dev pricing")
		return
	}
	if len(cached.Rules) > 0 {
		s.modelsDev = cached
	}
}

func (s *Store) refreshPricing(ctx context.Context, provider, url string) error {
	req, err := http.NewRequestWithContext(ctx, http.MethodGet, url, nil)
	if err != nil {
		return err
	}
	req.Header.Set("User-Agent", "vibe-proxy/1.0")
	req.Header.Set("Accept", "application/json")
	resp, err := http.DefaultClient.Do(req)
	if err != nil {
		return err
	}
	defer func() { _ = resp.Body.Close() }()
	if resp.StatusCode != http.StatusOK {
		return fmt.Errorf("models.dev returned HTTP %d", resp.StatusCode)
	}
	const maxBytes = 2 << 20
	raw, err := io.ReadAll(io.LimitReader(resp.Body, maxBytes+1))
	if err != nil {
		return err
	}
	if len(raw) > maxBytes {
		return errors.New("models.dev provider feed too large")
	}
	rules, err := parseModelsDevPricing(provider, raw)
	if err != nil {
		return err
	}
	if ctx.Err() != nil {
		return ctx.Err()
	}
	return s.updatePrices(provider, rules)
}

func (s *Store) updatePrices(provider string, rules map[string]PricingRule) error {
	s.mu.Lock()
	defer s.mu.Unlock()
	// Keep the last known rate for a model if the provider stops listing it.
	for model, rule := range rules {
		if reflect.DeepEqual(s.modelsDev.Rules[model], rule) {
			delete(rules, model)
			continue
		}
		s.modelsDev.Rules[model] = rule
	}
	today := time.Now().UTC().Format(time.DateOnly)
	if len(rules) == 0 && s.modelsDev.AsOf == today {
		return nil
	}
	s.modelsDev.AsOf = today
	if len(rules) > 0 {
		repriced := 0
		for i := range s.events {
			event := &s.events[i]
			if event.Failed {
				continue
			}
			if rule, ok := rules[pricingModelID(event.Model)]; ok {
				event.Cost = priceWithRule(*event, rule)
				repriced++
			}
		}
		log.WithFields(log.Fields{"provider": provider, "models": len(rules), "events": repriced}).Info("usage: updated models.dev prices")
	}

	data, err := json.Marshal(s.modelsDev)
	if err != nil {
		return err
	}
	path := filepath.Join(s.dir, pricingFileName)
	if err = os.WriteFile(path+".tmp", data, 0o600); err == nil {
		err = os.Rename(path+".tmp", path)
	}
	if err != nil {
		log.WithError(err).Warn("usage: could not persist models.dev prices")
	}
	return nil
}

func pricingModelID(model string) string {
	model = strings.ToLower(thinking.ParseSuffix(strings.TrimSpace(model)).ModelName)
	if prefix, id, ok := strings.Cut(model, "/"); ok {
		switch prefix {
		case "openai", "codex", "anthropic", "claude", "google", "gemini", "xai", "meta", "moonshotai", "kimi":
			return id
		}
	}
	return model
}

// Cache writes may have a single price or a price for each retention period.
type cacheWriteRates map[string]float64

func (rates *cacheWriteRates) UnmarshalJSON(raw []byte) error {
	if len(raw) > 0 && raw[0] == '{' {
		return json.Unmarshal(raw, (*map[string]float64)(rates))
	}
	var price float64
	if err := json.Unmarshal(raw, &price); err != nil {
		return err
	}
	*rates = cacheWriteRates{"default": price}
	return nil
}

type modelsDevRate struct {
	Price *float64 `json:"price"`
	Unit  string   `json:"unit"`
	Cache struct {
		Read  *float64        `json:"read"`
		Write cacheWriteRates `json:"write"`
	} `json:"cache"`
	When struct {
		Context struct {
			GT  int64 `json:"gt"`
			GTE int64 `json:"gte"`
		} `json:"context"`
	} `json:"when"`
	Overrides []modelsDevRate `json:"overrides"`
}

type modelsDevRates struct {
	Input  modelsDevRate `json:"input"`
	Output modelsDevRate `json:"output"`
}

func (r modelsDevRate) valid() bool {
	for _, rate := range r.Cache.Write {
		if rate < 0 {
			return false
		}
	}
	return r.Price != nil && *r.Price >= 0 && (r.Unit == "" || r.Unit == "token") &&
		(r.Cache.Read == nil || *r.Cache.Read >= 0)
}

func (r modelsDevRate) readRate() float64 {
	if r.Cache.Read != nil {
		return *r.Cache.Read
	}
	return *r.Price
}

func (r modelsDevRate) writeRate() float64 {
	for _, ttl := range []string{"default", "5m", "30m"} {
		if rate, ok := r.Cache.Write[ttl]; ok {
			return rate
		}
	}
	return *r.Price
}

func (r modelsDevRate) longContext() (int64, modelsDevRate) {
	for _, override := range r.Overrides {
		if !override.valid() {
			continue
		}
		window := override.When.Context
		if threshold := max(window.GT, window.GTE-1); threshold > 0 {
			return threshold, override
		}
	}
	return 0, modelsDevRate{}
}

// The ledger records the service tier, but not region or other billing conditions.
// Only apply factors that depend on the tier alone and cover the whole token cost.
func tierMultipliers(raw []byte) map[string]float64 {
	var rates map[string]float64
	for _, item := range ojson.GetBytes(raw, "cost.multipliers").Array() {
		when := item.Get("when")
		factor := item.Get("factor.text")
		if len(when.Map()) != 1 || factor.Type != ojson.Number || factor.Float() <= 0 {
			continue
		}
		tier := when.Get("service_tier.equals").String()
		if when.Get("batch.equals").Bool() {
			tier = "batch"
		}
		if tier != "" {
			if rates == nil {
				rates = make(map[string]float64)
			}
			rates[tier] = factor.Float()
		}
	}
	return rates
}

func parseModelsDevPricing(provider string, raw []byte) (map[string]PricingRule, error) {
	var feed struct {
		ID     string                     `json:"id"`
		Models map[string]json.RawMessage `json:"models"`
	}
	if err := json.Unmarshal(raw, &feed); err != nil {
		return nil, fmt.Errorf("decode models.dev pricing: %w", err)
	}
	if feed.ID != provider {
		return nil, errors.New("unexpected models.dev provider")
	}
	rules := make(map[string]PricingRule)
	for model, rawModel := range feed.Models {
		var entry struct {
			Type string `json:"type"`
			Cost struct {
				Text  modelsDevRates `json:"text"`
				Image modelsDevRates `json:"image"`
			} `json:"cost"`
		}
		if err := json.Unmarshal(rawModel, &entry); err != nil {
			continue
		}
		model = strings.ToLower(strings.TrimSpace(model))
		input, output := entry.Cost.Text.Input, entry.Cost.Text.Output
		if entry.Type == "image" {
			output = entry.Cost.Image.Output
		}
		if model == "" || !input.valid() || !output.valid() {
			continue
		}
		rule := PricingRule{
			ID:                      provider + "-" + model,
			TierMultipliers:         tierMultipliers(rawModel),
			Model:                   model,
			SourceURL:               modelsDevURL + provider + ".json",
			InputPerMillion:         *input.Price,
			OutputPerMillion:        *output.Price,
			CachedInputPerMillion:   input.readRate(),
			CacheWritePerMillion:    input.writeRate(),
			CacheWrite1hPerMillion:  input.Cache.Write["1h"],
			CacheWrite12hPerMillion: input.Cache.Write["12h"],
		}
		if provider == "anthropic" {
			rule.CacheAccounting = "separate"
		}
		if img := entry.Cost.Image.Input; img.valid() {
			rule.ImageInputPerMillion = *img.Price
			rule.CachedImagePerMillion = img.readRate()
		}
		if threshold, long := input.longContext(); threshold > 0 {
			rule.LongContextThreshold = threshold
			rule.LongInputPerMillion = *long.Price
			rule.LongCachedInputPerMillion = long.readRate()
			rule.LongCacheWritePerMillion = long.writeRate()
			rule.LongCacheWrite1hPerMillion = long.Cache.Write["1h"]
			rule.LongCacheWrite12hPerMillion = long.Cache.Write["12h"]
		}
		if threshold, long := output.longContext(); threshold > 0 && (rule.LongContextThreshold == 0 || threshold == rule.LongContextThreshold) {
			rule.LongContextThreshold = threshold
			rule.LongOutputPerMillion = *long.Price
		}
		rules[model] = rule
	}
	if len(rules) == 0 {
		return nil, errors.New("models.dev returned no usable token prices")
	}
	return rules, nil
}
