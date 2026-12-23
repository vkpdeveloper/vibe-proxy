package registry

import "testing"

func TestWithUpstreamClaudeModelsAddsMissingModelsFromFamily(t *testing.T) {
	catalog := []*ModelInfo{
		{ID: "claude-opus-5", Created: 1, Type: "claude", ContextLength: 200000},
		{ID: "claude-opus-5-5", Created: 2, Type: "claude", ContextLength: 1000000, MaxCompletionTokens: 128000, Description: "Opus 5.5", Thinking: &ThinkingSupport{Levels: []string{"high", "max"}}},
	}
	upstreamClaudeModels.models = []UpstreamClaudeModel{
		{ID: "claude-opus-5-6", DisplayName: "Claude Opus 5.6", Created: 3},
		{ID: "claude-opus-5-5", DisplayName: "ignored, already listed", Created: 2},
		{ID: "claude-mythos-6", DisplayName: "Claude Mythos 6", Created: 4},
	}
	t.Cleanup(func() { upstreamClaudeModels.models = nil })

	merged := withUpstreamClaudeModels(catalog)
	if len(merged) != 4 {
		t.Fatalf("expected 4 models, got %d", len(merged))
	}
	opus := merged[2]
	if opus.ID != "claude-opus-5-6" || opus.DisplayName != "Claude Opus 5.6" || opus.Created != 3 {
		t.Fatalf("unexpected identity: %+v", opus)
	}
	if opus.ContextLength != 1000000 || opus.MaxCompletionTokens != 128000 || opus.Thinking == nil || len(opus.Thinking.Levels) != 2 || opus.Description != "" {
		t.Fatalf("expected metadata from claude-opus-5-5: %+v", opus)
	}
	// Changing the copy must not leak into the template.
	opus.Thinking.Levels[0] = "low"
	if catalog[1].Thinking.Levels[0] != "high" {
		t.Fatal("template thinking levels were shared with the new model")
	}
	// A family the catalog has never seen still routes, with Claude defaults.
	if mythos := merged[3]; mythos.ID != "claude-mythos-6" || mythos.Type != "claude" {
		t.Fatalf("unexpected new-family model: %+v", mythos)
	}
}
