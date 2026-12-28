use super::model_kind::ModelKind;

#[test]
fn a_model_id_names_a_published_model_or_custom() {
    let cases = [
        ("claude-opus-5-5", "claude-opus-5-5"),
        ("opus[1m]", "opus"),
        ("default", "default"),
        ("claude-haiku-4-5-20251001", "claude-haiku-4-5"),
        ("claude-sonnet-4-6-thinking-1m", "claude-sonnet-4-6"),
        ("openrouter:anthropic/claude-sonnet-4", "claude-sonnet-4"),
        ("gpt-6.1-sol", "gpt-6-1-sol"),
        ("GPT-6.1-Sol-High", "gpt-6-1-sol"),
        ("composer-2.5[fast=true]", "composer-2-5"),
        ("ollama/deepseek-v4.1-flash:1214", "deepseek-v4-1-flash"),
        ("private-gateway/zai/glm-5.3", "glm-5-3"),
        ("alibaba/qwen3.8-max", "qwen3-8-max"),
        ("swe-2-1-priority", "swe-2-1"),
        ("deepseek-v41-flash-1017", "deepseek-v4-1-flash"),
        ("glm-5p3-flash", "glm-5-3-flash"),
        ("gpt-oss-120b-medium", "gpt-oss"),
        ("opencode/longcat-2.5-free", "longcat-2-5"),
        ("us.anthropic.claude-opus-5-5-v1:0", "claude-opus-5-5"),
        ("opencode/big-pickle", "custom"),
        ("acme-finetune-v3", "custom"),
        ("claude-opus-5-5-acme", "custom"),
        ("/home/me/models/llama.gguf", "custom"),
        ("custom", "custom"),
        ("high", "custom"),
        ("", "custom"),
    ];
    for (id, expected) in cases {
        assert_eq!(ModelKind::of_model_id(id).as_str(), expected, "{id:?}");
    }
}

#[test]
fn every_listed_model_is_found_by_its_own_name() {
    for name in ModelKind::VALUES {
        assert_eq!(ModelKind::of_model_id(name).as_str(), *name);
    }
}
