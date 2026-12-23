package cliproxy

import (
	"context"
	"fmt"
	"io"
	"net/http"
	"net/url"
	"strings"
	"time"

	"github.com/MoeForge/moego/json"
	"github.com/router-for-me/CLIProxyAPI/v8/internal/registry"
	"github.com/router-for-me/CLIProxyAPI/v8/internal/runtime/executor/helps"
	coreauth "github.com/router-for-me/CLIProxyAPI/v8/sdk/cliproxy/auth"
	log "github.com/sirupsen/logrus"
)

const (
	claudeUpstreamModelsURL      = "https://api.anthropic.com/v1/models"
	claudeUpstreamModelsInterval = time.Hour
	// Credentials may still be loading on the first pass, so retry sooner.
	claudeUpstreamModelsRetry = 5 * time.Minute
	// A failing credential should not stop discovery; try a few before waiting.
	claudeUpstreamModelsMaxAttempts = 3
	maxClaudeUpstreamModelsBytes    = 4 << 20
)

// runClaudeUpstreamModelDiscovery keeps the Claude catalog in step with
// Anthropic's own model list so new models route as soon as they ship.
func (s *Service) runClaudeUpstreamModelDiscovery(ctx context.Context) {
	for {
		wait := claudeUpstreamModelsInterval
		if errRefresh := s.refreshClaudeUpstreamModels(ctx); errRefresh != nil {
			if ctx.Err() != nil {
				return
			}
			log.Debugf("claude model discovery: %v", errRefresh)
			wait = claudeUpstreamModelsRetry
		}
		timer := time.NewTimer(wait)
		select {
		case <-ctx.Done():
			timer.Stop()
			return
		case <-timer.C:
		}
	}
}

func (s *Service) refreshClaudeUpstreamModels(ctx context.Context) error {
	if s == nil || s.coreManager == nil {
		return fmt.Errorf("service is not ready")
	}
	attempts := 0
	var lastErr error
	for _, item := range s.coreManager.List() {
		if attempts == claudeUpstreamModelsMaxAttempts {
			break
		}
		auth, ok := s.coreManager.GetByID(item.ID)
		// API key entries may point at other base URLs; account logins always reach Anthropic.
		if !ok || auth == nil || auth.Disabled || !strings.EqualFold(auth.Provider, "claude") || auth.AuthKind() == coreauth.AuthKindAPIKey {
			continue
		}
		attempts++
		models, errFetch := s.fetchClaudeUpstreamModels(ctx, auth)
		if errFetch != nil {
			lastErr = errFetch
			continue
		}
		registry.SetUpstreamClaudeModels(models)
		return nil
	}
	if lastErr != nil {
		return lastErr
	}
	return fmt.Errorf("no Claude account login available")
}

type claudeModelsPage struct {
	Data []struct {
		ID          string `json:"id"`
		DisplayName string `json:"display_name"`
		CreatedAt   string `json:"created_at"`
	} `json:"data"`
	HasMore bool   `json:"has_more"`
	LastID  string `json:"last_id"`
}

func (s *Service) fetchClaudeUpstreamModels(ctx context.Context, auth *coreauth.Auth) ([]registry.UpstreamClaudeModel, error) {
	var models []registry.UpstreamClaudeModel
	afterID := ""
	for {
		query := url.Values{"limit": {"1000"}}
		if afterID != "" {
			query.Set("after_id", afterID)
		}
		page, errPage := s.fetchClaudeModelsPage(ctx, auth, claudeUpstreamModelsURL+"?"+query.Encode())
		if errPage != nil {
			return nil, errPage
		}
		for _, entry := range page.Data {
			created, _ := time.Parse(time.RFC3339, entry.CreatedAt)
			models = append(models, registry.UpstreamClaudeModel{ID: entry.ID, DisplayName: entry.DisplayName, Created: created.Unix()})
		}
		if !page.HasMore || page.LastID == "" || page.LastID == afterID {
			return models, nil
		}
		afterID = page.LastID
	}
}

func (s *Service) fetchClaudeModelsPage(ctx context.Context, auth *coreauth.Auth, target string) (*claudeModelsPage, error) {
	req, errReq := http.NewRequestWithContext(ctx, http.MethodGet, target, nil)
	if errReq != nil {
		return nil, fmt.Errorf("build model list request: %w", errReq)
	}
	req.Header.Set("anthropic-version", "2023-06-01")
	req.Header.Set("anthropic-beta", "oauth-2025-04-20")
	req.Header.Set("User-Agent", "claude-cli/"+helps.DefaultClaudeVersion(nil)+" (external, cli)")
	resp, errDo := s.coreManager.HttpRequest(ctx, auth, req)
	if errDo != nil {
		return nil, fmt.Errorf("model list request for %s: %w", auth.ID, errDo)
	}
	defer func() {
		if errClose := resp.Body.Close(); errClose != nil {
			log.Debugf("claude model discovery: close response body: %v", errClose)
		}
	}()
	if resp.StatusCode != http.StatusOK {
		_, _ = io.Copy(io.Discard, io.LimitReader(resp.Body, maxClaudeUpstreamModelsBytes))
		return nil, fmt.Errorf("model list for %s returned HTTP %d", auth.ID, resp.StatusCode)
	}
	body, errRead := io.ReadAll(io.LimitReader(resp.Body, maxClaudeUpstreamModelsBytes))
	if errRead != nil {
		return nil, fmt.Errorf("read model list: %w", errRead)
	}
	var page claudeModelsPage
	if errDecode := json.Unmarshal(body, &page); errDecode != nil {
		return nil, fmt.Errorf("decode model list: %w", errDecode)
	}
	return &page, nil
}
