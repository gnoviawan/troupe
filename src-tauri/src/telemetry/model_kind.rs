use super::catalog::wire_enum;

// Model names the vendors publish, in lowercase with `-` for `.`. The ingest
// Worker checks against the same list, so redeploy it after a change here.
wire_enum!(ModelKind {
    Default => "default",
    Auto => "auto",
    Opus => "opus",
    Sonnet => "sonnet",
    Haiku => "haiku",
    Fable => "fable",
    Beam => "beam",
    ClaudeFable5 => "claude-fable-5",
    ClaudeFable5_1 => "claude-fable-5-1",
    ClaudeFable5_2 => "claude-fable-5-2",
    ClaudeHaiku4_5 => "claude-haiku-4-5",
    ClaudeHaiku5_5 => "claude-haiku-5-5",
    ClaudeOpus4_5 => "claude-opus-4-5",
    ClaudeOpus4_6 => "claude-opus-4-6",
    ClaudeOpus4_7 => "claude-opus-4-7",
    ClaudeOpus4_8 => "claude-opus-4-8",
    ClaudeOpus5 => "claude-opus-5",
    ClaudeOpus5_5 => "claude-opus-5-5",
    ClaudeOpus5_6 => "claude-opus-5-6",
    ClaudeSonnet4 => "claude-sonnet-4",
    ClaudeSonnet4_5 => "claude-sonnet-4-5",
    ClaudeSonnet4_6 => "claude-sonnet-4-6",
    ClaudeSonnet5 => "claude-sonnet-5",
    ClaudeSonnet5_5 => "claude-sonnet-5-5",
    ClaudeSonnet5_6 => "claude-sonnet-5-6",
    Composer2_5 => "composer-2-5",
    DeepseekV4Flash => "deepseek-v4-flash",
    DeepseekV4Pro => "deepseek-v4-pro",
    DeepseekV4_1Flash => "deepseek-v4-1-flash",
    Flint40b => "flint-40b",
    Gemini2_5Flash => "gemini-2-5-flash",
    Gemini2_5Pro => "gemini-2-5-pro",
    Gemini3Flash => "gemini-3-flash",
    Gemini3_1Pro => "gemini-3-1-pro",
    Gemini3_5Flash => "gemini-3-5-flash",
    Gemini3_6Flash => "gemini-3-6-flash",
    Gemini3_7Flash => "gemini-3-7-flash",
    Gemini3_8Flash => "gemini-3-8-flash",
    Gemini4Argon => "gemini-4-argon",
    Gemini4Carbon => "gemini-4-carbon",
    Gemini4Hydrogen => "gemini-4-hydrogen",
    Gemini4Neon => "gemini-4-neon",
    GeminiHelium => "gemini-helium",
    Glm5_1 => "glm-5-1",
    Glm5_2 => "glm-5-2",
    Glm5_3 => "glm-5-3",
    Glm5_3Flash => "glm-5-3-flash",
    Glm5_4 => "glm-5-4",
    Gpt5 => "gpt-5",
    Gpt5_1 => "gpt-5-1",
    Gpt5_2 => "gpt-5-2",
    Gpt5_3Codex => "gpt-5-3-codex",
    Gpt5_4 => "gpt-5-4",
    Gpt5_4Mini => "gpt-5-4-mini",
    Gpt5_4Nano => "gpt-5-4-nano",
    Gpt5_5 => "gpt-5-5",
    Gpt5_6Luna => "gpt-5-6-luna",
    Gpt5_6Sol => "gpt-5-6-sol",
    Gpt5_6Terra => "gpt-5-6-terra",
    Gpt6Astra => "gpt-6-astra",
    Gpt6Luna => "gpt-6-luna",
    Gpt6Sol => "gpt-6-sol",
    Gpt6_1Sol => "gpt-6-1-sol",
    Gpt6_1Terra => "gpt-6-1-terra",
    Gpt6_2Astra => "gpt-6-2-astra",
    Gpt6_2Sol => "gpt-6-2-sol",
    Gpt6_3Astra => "gpt-6-3-astra",
    GptOss => "gpt-oss",
    Grok4_5 => "grok-4-5",
    Grok4_6 => "grok-4-6",
    Grok4_7 => "grok-4-7",
    Hy4Flash => "hy4-flash",
    Inkling2Small => "inkling-2-small",
    KimiK2_6 => "kimi-k2-6",
    KimiK2_7 => "kimi-k2-7",
    KimiK2_7Code => "kimi-k2-7-code",
    KimiK3 => "kimi-k3",
    KimiK3_1Pro => "kimi-k3-1-pro",
    Longcat2_5 => "longcat-2-5",
    MimoV2_6Flash => "mimo-v2-6-flash",
    MimoV2_6Pro => "mimo-v2-6-pro",
    MinimaxM3 => "minimax-m3",
    MinimaxM3_1Flash => "minimax-m3-1-flash",
    MistralLarge4 => "mistral-large-4",
    MuseEmber1_1 => "muse-ember-1-1",
    MuseSpark1_3 => "muse-spark-1-3",
    MuseWonder1_0 => "muse-wonder-1-0",
    Nemotron3Super => "nemotron-3-super",
    Nemotron3Ultra => "nemotron-3-ultra",
    Nemotron3_5Lightning => "nemotron-3-5-lightning",
    Nemotron3_5Super => "nemotron-3-5-super",
    Nemotron3_5SuperVl => "nemotron-3-5-super-vl",
    Qwen3_7Max => "qwen3-7-max",
    Qwen3_7Plus => "qwen3-7-plus",
    Qwen3_8Flash => "qwen3-8-flash",
    Qwen3_8Max => "qwen3-8-max",
    SubqSavant1_4 => "subq-savant-1-4",
    Swe1_6 => "swe-1-6",
    Swe1_7 => "swe-1-7",
    Swe2 => "swe-2",
    Swe2Flash => "swe-2-flash",
    Swe2_1 => "swe-2-1",
    Custom => "custom",
});

/// Trailing parts of a model id that choose how the same model runs.
const VARIANTS: &[&str] = &[
    "none", "minimal", "low", "medium", "high", "xhigh", "max", "fast", "priority", "free",
    "thinking", "1m", "preview", "latest", "v1",
];

/// Other public spellings of a listed model.
const SPELLINGS: &[(&str, ModelKind)] = &[
    ("deepseek-v41-flash", ModelKind::DeepseekV4_1Flash),
    ("glm-5p3", ModelKind::Glm5_3),
    ("glm-5p3-flash", ModelKind::Glm5_3Flash),
    ("gpt-oss-120b", ModelKind::GptOss),
];

fn is_variant(part: &str) -> bool {
    let is_date = matches!(part.len(), 4 | 8) && part.bytes().all(|byte| byte.is_ascii_digit());
    is_date || VARIANTS.contains(&part)
}

impl ModelKind {
    /// The listed model behind an agent's model id, else `custom`. The provider
    /// path or cloud prefix, tags and run variants are dropped:
    /// `gateway/openai/gpt-6.1-sol-high` is `gpt-6-1-sol`, and a private model
    /// or gateway name never leaves.
    pub fn of_model_id(id: &str) -> Self {
        let name = id.rsplit('/').next().unwrap_or(id);
        let name = name.rsplit("anthropic.").next().unwrap_or(name);
        let name = name.split(['[', ':', '@']).next().unwrap_or(name);
        let slug = name.trim().to_ascii_lowercase().replace('.', "-");
        let mut rest = slug.as_str();
        loop {
            let spelling = SPELLINGS.iter().find(|(other, _)| *other == rest);
            if let Some(kind) = Self::from_wire(rest).or(spelling.map(|(_, kind)| *kind)) {
                return kind;
            }
            match rest.rsplit_once('-') {
                Some((shorter, part)) if is_variant(part) => rest = shorter,
                _ => return Self::Custom,
            }
        }
    }
}

impl serde::Serialize for ModelKind {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> serde::Deserialize<'de> for ModelKind {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let wire = <String as serde::Deserialize>::deserialize(deserializer)?;
        Ok(Self::from_wire(&wire).unwrap_or(Self::Custom))
    }
}
