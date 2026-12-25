//! Provider names and logos, as the Management Center shows them on its dark theme
//! (`management-center/src/features/authFiles/constants.ts` and `i18n/locales/en.json`).

use rune::Icon;

macro_rules! logo {
    ($file:literal) => {{
        static LOGO: Icon = Icon::svg(
            concat!("provider-", $file),
            include_str!(concat!("../assets/providers/", $file, ".svg")),
        );
        Some(&LOGO)
    }};
}

/// The display name and logo for a provider id (as `Credential::provider_id` or the first part
/// of a usage key returns it). Unknown providers get their id, capitalised, and no logo.
pub fn provider(id: &str) -> (String, Option<&'static Icon>) {
    let (name, logo): (&str, Option<&'static Icon>) = match id {
        "claude" | "anthropic" => ("Claude", logo!("claude")),
        "codex" => ("Codex", logo!("codex")),
        "openai" => ("OpenAI", logo!("openai")),
        "gemini" | "gemini-cli" => ("Gemini", logo!("gemini")),
        "aistudio" => ("AI Studio", logo!("gemini")),
        "vertex" => ("Vertex AI", logo!("vertex")),
        "antigravity" => ("Antigravity", logo!("antigravity")),
        "xai" => ("xAI", logo!("xai")),
        "copilot" | "github-copilot" => ("GitHub Copilot", logo!("copilot")),
        "cursor" => ("Cursor", logo!("cursor")),
        "devin" => ("Devin", logo!("devin")),
        "devin-cli" => ("Devin CLI", logo!("devin-cli")),
        "meta" => ("Muse (Meta)", logo!("meta")),
        "opencode-go" => ("OpenCode Go", logo!("opencode-go")),
        "qwen" => ("Qwen", logo!("qwen")),
        "iflow" => ("iFlow", logo!("iflow")),
        "deepseek" => ("DeepSeek", logo!("deepseek")),
        "glm" | "zhipu" => ("GLM", logo!("glm")),
        "minimax" => ("MiniMax", logo!("minimax")),
        other => {
            let mut chars = other.chars();
            let name = chars
                .next()
                .map(|c| c.to_uppercase().chain(chars).collect())
                .unwrap_or_default();
            return (name, None);
        }
    };
    (name.to_string(), logo)
}

#[cfg(test)]
mod tests {
    use super::provider;

    #[test]
    fn names_follow_the_web_app() {
        assert_eq!(provider("claude").0, "Claude");
        assert_eq!(provider("xai").0, "xAI");
        assert!(provider("codex").1.is_some());
        let (name, logo) = provider("kimi");
        assert_eq!(name, "Kimi");
        assert!(logo.is_none());
    }
}
