use pm_protocol::domain::ModelDialect;

/// A seeded host, or custom when the stored URLs match none of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preset {
    OpenRouter,
    Vercel,
    Anthropic,
    Openai,
    Xai,
    Groq,
    Google,
    Custom,
}

pub struct PresetUrl {
    pub dialect: ModelDialect,
    pub base_url: &'static str,
}

const OPENROUTER_MESSAGES: &str = "https://openrouter.ai/api";
const OPENROUTER_RESPONSES: &str = "https://openrouter.ai/api/v1";
const VERCEL_MESSAGES: &str = "https://ai-gateway.vercel.sh/claude-code";
const VERCEL_RESPONSES: &str = "https://ai-gateway.vercel.sh/codex/v1";
const ANTHROPIC_MESSAGES: &str = "https://api.anthropic.com";
const OPENAI_RESPONSES: &str = "https://api.openai.com/v1";
const XAI_RESPONSES: &str = "https://api.x.ai/v1";
const GROQ_RESPONSES: &str = "https://api.groq.com/openai/v1";
const GOOGLE_GENAI: &str = "https://generativelanguage.googleapis.com";

impl Preset {
    pub const ALL: &'static [Self] = &[
        Self::OpenRouter,
        Self::Vercel,
        Self::Anthropic,
        Self::Openai,
        Self::Xai,
        Self::Groq,
        Self::Google,
        Self::Custom,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::OpenRouter => "openrouter",
            Self::Vercel => "vercel",
            Self::Anthropic => "anthropic",
            Self::Openai => "openai",
            Self::Xai => "xai",
            Self::Groq => "groq",
            Self::Google => "google",
            Self::Custom => "custom",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::OpenRouter => "OpenRouter",
            Self::Vercel => "Vercel AI Gateway",
            Self::Anthropic => "Anthropic",
            Self::Openai => "OpenAI",
            Self::Xai => "xAI",
            Self::Groq => "Groq",
            Self::Google => "Google AI Studio",
            Self::Custom => "Custom",
        }
    }

    pub fn parse(value: &str) -> Self {
        Self::ALL
            .iter()
            .copied()
            .find(|preset| preset.id() == value)
            .unwrap_or(Self::Custom)
    }

    pub fn hint(self) -> Option<&'static str> {
        match self {
            Self::Vercel => Some("Messages is the Claude Code path. Responses is the Codex path."),
            Self::Custom => Some(
                "If an API URL is omitted, some harnesses may not work with this model profile.",
            ),
            _ => None,
        }
    }

    pub fn urls(self) -> &'static [PresetUrl] {
        match self {
            Self::OpenRouter => &[
                PresetUrl {
                    dialect: ModelDialect::AnthropicMessages,
                    base_url: OPENROUTER_MESSAGES,
                },
                PresetUrl {
                    dialect: ModelDialect::OpenaiResponses,
                    base_url: OPENROUTER_RESPONSES,
                },
            ],
            Self::Vercel => &[
                PresetUrl {
                    dialect: ModelDialect::AnthropicMessages,
                    base_url: VERCEL_MESSAGES,
                },
                PresetUrl {
                    dialect: ModelDialect::OpenaiResponses,
                    base_url: VERCEL_RESPONSES,
                },
            ],
            Self::Anthropic => &[PresetUrl {
                dialect: ModelDialect::AnthropicMessages,
                base_url: ANTHROPIC_MESSAGES,
            }],
            Self::Openai => &[PresetUrl {
                dialect: ModelDialect::OpenaiResponses,
                base_url: OPENAI_RESPONSES,
            }],
            Self::Xai => &[PresetUrl {
                dialect: ModelDialect::OpenaiResponses,
                base_url: XAI_RESPONSES,
            }],
            Self::Groq => &[PresetUrl {
                dialect: ModelDialect::OpenaiResponses,
                base_url: GROQ_RESPONSES,
            }],
            Self::Google => &[PresetUrl {
                dialect: ModelDialect::GoogleGenai,
                base_url: GOOGLE_GENAI,
            }],
            Self::Custom => &[],
        }
    }
}

impl std::fmt::Display for Preset {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}

pub fn dialect_title(dialect: ModelDialect) -> &'static str {
    match dialect {
        ModelDialect::AnthropicMessages => "Anthropic Messages",
        ModelDialect::OpenaiResponses => "OpenAI Responses",
        ModelDialect::GoogleGenai => "Google GenAI",
    }
}

pub struct StoredEndpoint<'a> {
    pub dialect: ModelDialect,
    pub base_url: &'a str,
    pub model: &'a str,
}

/// The seeded host whose URLs are exactly the stored set. Anything else is custom.
pub fn detect(endpoints: &[StoredEndpoint<'_>]) -> Preset {
    let mut stored: Vec<String> = endpoints
        .iter()
        .map(|endpoint| {
            format!(
                "{}\0{}",
                endpoint.dialect.as_str(),
                endpoint.base_url.trim()
            )
        })
        .collect();
    stored.sort();
    for preset in Preset::ALL {
        if *preset == Preset::Custom {
            continue;
        }
        let mut want: Vec<String> = preset
            .urls()
            .iter()
            .map(|url| format!("{}\0{}", url.dialect.as_str(), url.base_url))
            .collect();
        want.sort();
        if stored == want {
            return *preset;
        }
    }
    Preset::Custom
}

/// One model name: the first non-empty entry in dialect order.
pub fn shared_model(endpoints: &[StoredEndpoint<'_>]) -> String {
    for dialect in ModelDialect::ALL {
        if let Some(model) = endpoints.iter().find_map(|endpoint| {
            (endpoint.dialect == *dialect && !endpoint.model.trim().is_empty())
                .then(|| endpoint.model.trim().to_string())
        }) {
            return model;
        }
    }
    String::new()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EndpointWrite {
    pub dialect: ModelDialect,
    pub base_url: String,
    pub model: String,
}

/// The endpoints one save writes. A blank custom URL is omitted.
pub fn writes(
    preset: Preset,
    model: &str,
    custom: &[(ModelDialect, String)],
) -> Vec<EndpointWrite> {
    let name = model.trim().to_string();
    if preset == Preset::Custom {
        return ModelDialect::ALL
            .iter()
            .filter_map(|dialect| {
                let base_url = custom
                    .iter()
                    .find(|(stored, _)| stored == dialect)
                    .map(|(_, url)| url.trim().to_string())
                    .unwrap_or_default();
                if base_url.is_empty() {
                    None
                } else {
                    Some(EndpointWrite {
                        dialect: *dialect,
                        base_url,
                        model: name.clone(),
                    })
                }
            })
            .collect();
    }
    preset
        .urls()
        .iter()
        .map(|url| EndpointWrite {
            dialect: url.dialect,
            base_url: url.base_url.to_string(),
            model: name.clone(),
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveBlock {
    Name,
    Model,
    Key,
}

pub const BASE_URL_NEEDS_KEY: &str = "A base URL needs a key.";

pub fn save_block(
    name: &str,
    writes: &[EndpointWrite],
    key_set: bool,
    pasted_key: &str,
) -> Option<SaveBlock> {
    if name.trim().is_empty() {
        return Some(SaveBlock::Name);
    }
    if writes.iter().any(|write| write.model.trim().is_empty()) {
        return Some(SaveBlock::Model);
    }
    if !writes.is_empty() && !key_set && pasted_key.trim().is_empty() {
        return Some(SaveBlock::Key);
    }
    None
}

pub fn summary(preset: Preset, model: &str) -> String {
    let name = model.trim();
    if name.is_empty() {
        preset.label().to_string()
    } else {
        format!("{} · {name}", preset.label())
    }
}

pub fn dirty(
    stored_name: &str,
    name: &str,
    preset: Preset,
    model: &str,
    custom: &[(ModelDialect, String)],
    pasted_key: &str,
    endpoints: &[StoredEndpoint<'_>],
) -> bool {
    if name.trim() != stored_name {
        return true;
    }
    if !pasted_key.trim().is_empty() {
        return true;
    }
    if preset != detect(endpoints) {
        return true;
    }
    if model.trim() != shared_model(endpoints) {
        return true;
    }
    if preset == Preset::Custom {
        for dialect in ModelDialect::ALL {
            let stored = endpoints
                .iter()
                .find(|endpoint| endpoint.dialect == *dialect)
                .map(|endpoint| endpoint.base_url.trim())
                .unwrap_or("");
            let next = custom
                .iter()
                .find(|(stored_dialect, _)| stored_dialect == dialect)
                .map(|(_, url)| url.trim())
                .unwrap_or("");
            if next != stored {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn endpoint<'a>(
        dialect: ModelDialect,
        base_url: &'a str,
        model: &'a str,
    ) -> StoredEndpoint<'a> {
        StoredEndpoint {
            dialect,
            base_url,
            model,
        }
    }

    #[test]
    fn a_custom_endpoint_says_an_omitted_url_can_leave_a_harness_unable_to_use_the_profile() {
        assert_eq!(
            Preset::Custom.hint(),
            Some("If an API URL is omitted, some harnesses may not work with this model profile.")
        );
    }

    #[test]
    fn a_seeded_host_matches_only_its_exact_urls() {
        assert_eq!(
            detect(
                &Preset::OpenRouter
                    .urls()
                    .iter()
                    .map(|url| endpoint(url.dialect, url.base_url, "opus"))
                    .collect::<Vec<_>>()
            ),
            Preset::OpenRouter
        );
        assert_eq!(
            detect(&[endpoint(
                ModelDialect::AnthropicMessages,
                ANTHROPIC_MESSAGES,
                "opus"
            )]),
            Preset::Anthropic
        );
        assert_eq!(
            detect(&[endpoint(
                ModelDialect::OpenaiResponses,
                XAI_RESPONSES,
                "grok"
            )]),
            Preset::Xai
        );
        assert_eq!(
            detect(&[endpoint(ModelDialect::GoogleGenai, GOOGLE_GENAI, "gemma")]),
            Preset::Google
        );
        assert_eq!(
            detect(&[endpoint(
                ModelDialect::AnthropicMessages,
                OPENROUTER_MESSAGES,
                "opus"
            )]),
            Preset::Custom
        );
        assert_eq!(
            detect(&[endpoint(ModelDialect::AnthropicMessages, "", "pinned")]),
            Preset::Custom
        );
        assert_eq!(detect(&[]), Preset::Custom);
    }

    #[test]
    fn one_model_name_is_copied_onto_every_url_and_a_blank_url_is_skipped() {
        assert_eq!(
            writes(Preset::OpenRouter, " anthropic/claude-opus-4.8 ", &[]),
            vec![
                EndpointWrite {
                    dialect: ModelDialect::AnthropicMessages,
                    base_url: OPENROUTER_MESSAGES.into(),
                    model: "anthropic/claude-opus-4.8".into(),
                },
                EndpointWrite {
                    dialect: ModelDialect::OpenaiResponses,
                    base_url: OPENROUTER_RESPONSES.into(),
                    model: "anthropic/claude-opus-4.8".into(),
                },
            ]
        );
        assert_eq!(
            writes(
                Preset::Custom,
                "gpt-5.4",
                &[
                    (ModelDialect::AnthropicMessages, "  ".into()),
                    (
                        ModelDialect::OpenaiResponses,
                        " https://gateway.internal/v1 ".into()
                    ),
                ]
            ),
            vec![EndpointWrite {
                dialect: ModelDialect::OpenaiResponses,
                base_url: "https://gateway.internal/v1".into(),
                model: "gpt-5.4".into(),
            }]
        );
    }

    #[test]
    fn save_requires_a_name_a_model_for_each_url_and_a_key() {
        let write = EndpointWrite {
            dialect: ModelDialect::OpenaiResponses,
            base_url: OPENAI_RESPONSES.into(),
            model: "gpt".into(),
        };
        assert_eq!(save_block(" ", &[], false, ""), Some(SaveBlock::Name));
        assert_eq!(
            save_block(
                "team",
                &[EndpointWrite {
                    model: String::new(),
                    ..write.clone()
                }],
                true,
                ""
            ),
            Some(SaveBlock::Model)
        );
        assert_eq!(
            save_block("team", &[write.clone()], false, " "),
            Some(SaveBlock::Key)
        );
        assert_eq!(save_block("team", &[write], true, ""), None);
        assert_eq!(save_block("team", &[], false, ""), None);
        assert_eq!(BASE_URL_NEEDS_KEY, "A base URL needs a key.");
    }

    #[test]
    fn the_shared_model_is_the_first_non_empty_one() {
        assert_eq!(
            shared_model(&[
                endpoint(ModelDialect::OpenaiResponses, OPENAI_RESPONSES, "gpt"),
                endpoint(ModelDialect::AnthropicMessages, ANTHROPIC_MESSAGES, "opus"),
            ]),
            "opus"
        );
    }
}
