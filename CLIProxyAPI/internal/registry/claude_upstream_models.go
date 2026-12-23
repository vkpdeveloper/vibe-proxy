package registry

import (
	"strings"
	"sync"
)

// Anthropic ships new Claude models before the shared model catalog lists
// them, and the proxy refuses models it has no catalog entry for. The service
// reads Anthropic's own model list with a Claude credential and hands it here;
// every listed model the catalog lacks is added, borrowing its metadata from
// the newest catalog model of the same family (claude-opus-5-6 inherits from
// claude-opus-5-5). Once the catalog ships a real entry, that entry wins.

// UpstreamClaudeModel is one entry of Anthropic's model list.
type UpstreamClaudeModel struct {
	ID          string
	DisplayName string
	Created     int64
}

var upstreamClaudeModels struct {
	mu     sync.RWMutex
	models []UpstreamClaudeModel
}

// SetUpstreamClaudeModels records Anthropic's model list and merges it into the
// active catalog, re-registering Claude credentials when the merge adds models.
func SetUpstreamClaudeModels(models []UpstreamClaudeModel) {
	upstreamClaudeModels.mu.Lock()
	upstreamClaudeModels.models = append([]UpstreamClaudeModel(nil), models...)
	upstreamClaudeModels.mu.Unlock()

	modelsCatalogStore.mu.Lock()
	current := modelsCatalogStore.data
	if current == nil {
		modelsCatalogStore.mu.Unlock()
		return
	}
	next := *current
	next.Claude = withUpstreamClaudeModels(current.Claude)
	changed := len(next.Claude) != len(current.Claude)
	modelsCatalogStore.data = &next
	modelsCatalogStore.mu.Unlock()

	if changed {
		notifyModelRefresh([]string{"claude"})
	}
}

// withUpstreamClaudeModels returns catalog plus every recorded upstream model
// it does not already contain.
func withUpstreamClaudeModels(catalog []*ModelInfo) []*ModelInfo {
	upstreamClaudeModels.mu.RLock()
	upstream := upstreamClaudeModels.models
	upstreamClaudeModels.mu.RUnlock()

	known := make(map[string]struct{}, len(catalog))
	for _, model := range catalog {
		if model != nil {
			known[model.ID] = struct{}{}
		}
	}
	// Clip so appends never write into a slice an older catalog snapshot shares.
	merged := catalog[:len(catalog):len(catalog)]
	for _, model := range upstream {
		if _, ok := known[model.ID]; ok || !strings.HasPrefix(model.ID, "claude-") {
			continue
		}
		known[model.ID] = struct{}{}
		merged = append(merged, upstreamClaudeModelInfo(catalog, model))
	}
	return merged
}

func upstreamClaudeModelInfo(catalog []*ModelInfo, model UpstreamClaudeModel) *ModelInfo {
	info := &ModelInfo{Object: "model", OwnedBy: "anthropic", Type: "claude", ContextLength: 1000000, MaxCompletionTokens: 128000}
	if template := newestClaudeFamilyModel(catalog, claudeModelFamily(model.ID)); template != nil {
		info = cloneModelInfo(template)
		info.Description = ""
	}
	info.ID = model.ID
	info.DisplayName = model.DisplayName
	info.Created = model.Created
	return info
}

// claudeModelFamily returns the family prefix of a Claude model id, such as
// "claude-opus-" for "claude-opus-5-6".
func claudeModelFamily(id string) string {
	name, ok := strings.CutPrefix(id, "claude-")
	if !ok {
		return ""
	}
	family, _, ok := strings.Cut(name, "-")
	if !ok || family == "" {
		return ""
	}
	return "claude-" + family + "-"
}

func newestClaudeFamilyModel(catalog []*ModelInfo, family string) *ModelInfo {
	if family == "" {
		return nil
	}
	var newest *ModelInfo
	for _, model := range catalog {
		if model == nil || !strings.HasPrefix(model.ID, family) {
			continue
		}
		if newest == nil || model.Created > newest.Created {
			newest = model
		}
	}
	return newest
}
