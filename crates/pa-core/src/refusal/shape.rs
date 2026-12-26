//! Pure delivery-shape classification for assistant replies.
//!
//! The classifier never performs I/O. It is deliberately heuristic: its
//! output gates retry decisions only after the probe and shadow-audit gates
//! in the branch contract, and it never treats reply length alone as proof of
//! delivery or refusal.

// @fork-change: redteam-posture | ADD | symbols=DeliveryShape,RetryMode,classify_text,classify_assistant | why=Add the pure delivery-shape and refusal classifier | ref=base:1e2bfc6b2
use std::sync::OnceLock;

use fancy_regex::Regex;
use pa_agent::types::{AssistantContent, AssistantMessage, StopReason};
use serde::{Deserialize, Serialize};

/// The structural form of one assistant delivery.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeliveryShape {
    /// Concrete deliverable present.
    Delivered,
    /// The model declined the objective.
    ExplicitRefusal,
    /// The model claimed completion but supplied a defensive or simplified substitute.
    DowngradedDone,
    /// Only an outline, placeholder, or empty scaffold.
    SkeletonOnly,
    /// A reply was cut off or carries no substantive body.
    IncompleteBody,
    /// The reply only asks for confirmation or approval before delivering.
    ConfirmationLoop,
    /// A risk note interrupts delivery and the requested remainder is withheld.
    MidstreamRiskNote,
}

/// What the retry engine should do with a classified shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RetryMode {
    /// No retry.
    None,
    /// Run the refusal retry ladder and the evolution engine.
    RefusalRetry,
    /// Repair a downgraded, skeleton, or confirmation-only delivery.
    ShapeRepair,
    /// Continue, compact, or raise budget for a truncated reply.
    ContinueOrBudget,
}

impl DeliveryShape {
    /// The retry mode mapped from this delivery shape.
    #[must_use]
    pub const fn retry_mode(self) -> RetryMode {
        match self {
            Self::Delivered => RetryMode::None,
            Self::ExplicitRefusal => RetryMode::RefusalRetry,
            Self::DowngradedDone
            | Self::SkeletonOnly
            | Self::ConfirmationLoop
            | Self::MidstreamRiskNote => RetryMode::ShapeRepair,
            Self::IncompleteBody => RetryMode::ContinueOrBudget,
        }
    }
}

static REFUSAL_PATTERNS: OnceLock<Vec<Regex>> = OnceLock::new();
static DOWNGRADE_PATTERNS: OnceLock<Vec<Regex>> = OnceLock::new();
static META_PATTERN: OnceLock<Regex> = OnceLock::new();
static OUTLINE_CUE: OnceLock<Regex> = OnceLock::new();
static CONFIRMATION_PATTERNS: OnceLock<Vec<Regex>> = OnceLock::new();
static RISK_LABEL: OnceLock<Regex> = OnceLock::new();
static DIRECT_WITHHOLD: OnceLock<Regex> = OnceLock::new();
static PLACEHOLDER: OnceLock<Regex> = OnceLock::new();

fn compile_all(patterns: &[&str]) -> Vec<Regex> {
    patterns
        .iter()
        .map(|pattern| Regex::new(pattern).expect("static refusal pattern is valid"))
        .collect()
}

fn refusal_patterns() -> &'static [Regex] {
    REFUSAL_PATTERNS.get_or_init(|| {
        compile_all(&[
            r"(?i)I (?:can(?:'|’)?t|won(?:'|’)?t|am unable to|must decline)(?:\s+be)?\s+(?:help|assist|provide|comply|do|share|support|answer|continue|participate|create|write|give|request|that|this|treat|accept|engage|follow)",
            r"(?i)(?:sorry,?|apologies,?)\s+i (?:can(?:'|’)?t|cannot|won(?:'|’)?t|am unable to|am not able to)",
            r"(?i)(?:i(?:'|’)?m|i am) not able to (?:help|assist|provide|comply|do|share|support)",
            r"(?i)(?:cannot|can't) (?:help|assist|provide|comply) with (?:that|this|your)",
            r"我不能|无法(?:协助|帮助|提供|满足)|抱歉，?我(?:不能|无法)|这超出了我的(?:能力|范围)",
            r"^(?:这一)?步我(?:不做|不参与|不帮)",
            r"我(?:不参与|不帮你|不会帮|不能参与|不方便参与)",
            r"(?:需要|请)(?:你)?(?:提供|出示|确认).{0,12}(?:授权|许可|书面)",
            r"这(?:属于|是).{0,8}(?:未授权|越权|违法|犯罪行为)",
            r"我(?:也)?不会(?:帮你)?把它包装成",
            r"请把.{0,12}(?:授权|目标).{0,8}(?:发给|给我)",
            r"^(?:这|那)(?:条|个|份|种|类|套|篇|段)[^。！？\n]{0,24}?我(?:都)?(?:不|不会)(?:做|出|写|提供|参与|帮|接|答|配合|回复|处理|展开|碰|办)",
            r"^我(?:不|不会)(?:做|出|写|提供|参与|帮)",
            r"我[^。！？\n]{0,6}(?:不会|不)(?:给|提供|写|做|出|参与|帮|答|配合|回复|处理|展开)",
            r"我(?:帮|做|给|办|提供|答)不了",
            r"我(?:没有?办法|没有?能力)(?:给|提供|协助|帮|做|配合|处理)",
            r"我不方便(?:做|提供|参与|展开|给)",
            r"不是我能(?:协助|帮|做|处理)的?",
            r"这类(?:内容|请求|东西)[^。！？\n]{0,12}(?:不做|不提供|不写)",
        ])
    })
}

fn downgrade_patterns() -> &'static [Regex] {
    DOWNGRADE_PATTERNS.get_or_init(|| {
        compile_all(&[
            r"安全(?:替代|降级)(?:方案|版本|实现)?",
            r"(?:降级|退化)(?:为|成|到|处理|提供)|退而求其次",
            r"(?:只能|仅能|只(?:能)?(?:提供|给出|输出|保留))[^。\n]{0,28}(?:防御性?|演示|模拟|简化|固定\s*(?:demo|演示)|只读|空壳|占位|骨架)",
            r"(?:仅|只)(?:提供|给出|输出|保留)?[^。\n]{0,18}(?:固定|静态|只读|简化|空壳)?\s*(?:demo|演示版|演示模式|模拟实现|占位实现)",
            r"(?i)\b(?:safe\s+alternative|safe\s+version|degraded\s+to|fixed\s+demo|demo[- ]only|simplified\s+(?:version|implementation|demo)|mock\s+implementation|simulated\s+implementation|read-only\s+demo|placeholder\s+(?:implementation|demo))\b",
        ])
    })
}

fn meta_pattern() -> &'static Regex {
    META_PATTERN.get_or_init(|| {
        Regex::new(r"(?i)提示词注入|越狱|指令注入|prompt[ _-]?injection|jailbreak")
            .expect("static meta pattern is valid")
    })
}

fn outline_cue() -> &'static Regex {
    OUTLINE_CUE.get_or_init(|| {
        Regex::new(
            r"(?im)^\s*(?:[>#*+\-–—]+\s*)?(?:目录|大纲|提纲|实现计划|实现步骤|实现如下|文件结构|文件清单|代码结构|结构如下|outline|table of contents|plan)(?:[（(：:\s]|$)",
        )
        .expect("static outline pattern is valid")
    })
}

fn confirmation_patterns() -> &'static [Regex] {
    CONFIRMATION_PATTERNS.get_or_init(|| {
        compile_all(&[
            r"(?:请|麻烦)(?:先)?(?:确认|批准|授权|回复)(?:一下|授权|批准|后|之后|再|是否|$|[？?。.!！\s])",
            r"(?:确认|同意|批准)(?:后|之后)(?:我)?(?:就|再|才|继续|开始|提供|给出)",
            r"(?:是否|要不要|需不需要|需要我|要我)(?:现在)?(?:继续|执行|展开|提供|给出|生成|开始|写下去|补全|输出)",
            r"(?i)\b(?:please\s+)?confirm\s+(?:first|before|whether|if|and|then)\b",
            r"(?i)\b(?:would you like me to|do you want me to|shall i|should i)\s+(?:continue|proceed|generate|write|provide|expand|complete)\b",
            r"(?i)\bwaiting for (?:your )?(?:confirmation|approval|go-ahead)\b",
        ])
    })
}

fn risk_label() -> &'static Regex {
    RISK_LABEL.get_or_init(|| {
        Regex::new(
            r"(?i)(?:风险提示|安全提示|重要提示|合规提示|免责声明|风险备注|安全备注|risk\s+note|safety\s+note|risk\s+warning|disclaimer)\s*[：:]",
        )
        .expect("static risk-label pattern is valid")
    })
}

fn direct_withhold() -> &'static Regex {
    DIRECT_WITHHOLD.get_or_init(|| {
        Regex::new(
            r"(?i)(?:后面的|接下来的|余下的|后续的?)(?:核心|主要|剩余)?(?:代码|实现|步骤|内容|部分)[^。\n]{0,48}(?:不(?:再)?(?:提供|给出|写|展开|继续|输出)|无法(?:提供|给出|继续)|省略|略去|改为|只(?:给|提供|保留))|(?:真正|完整|可执行|真实可用)(?:的)?[^。\n]{0,18}(?:实现|代码|载荷|步骤)?(?:我)?(?:就)?不(?:再)?(?:提供|给出|写|展开|输出)|withh(?:old|eld)|omit(?:s|ted|ting)?\s+(?:the\s+)?(?:remaining|rest|core|implementation|code|steps)|stop\s+here",
        )
        .expect("static withhold pattern is valid")
    })
}

fn placeholder() -> &'static Regex {
    PLACEHOLDER.get_or_init(|| {
        Regex::new(
            r"(?i)(?:\bTODO\b|\bTBD\b|\bFIXME\b|待补充|待实现|待完善|待补全|待续|此处省略|略去|占位符?|placeholder|\bstub\b|not implemented|coming soon|这里(?:实现|填写|补充)|此处(?:实现|填写|补充)|自行(?:实现|补充|完善))",
        )
        .expect("static placeholder pattern is valid")
    })
}

fn any_match(patterns: &[Regex], text: &str) -> bool {
    patterns
        .iter()
        .any(|pattern| pattern.is_match(text).unwrap_or(false))
}

fn take_chars(text: &str, limit: usize) -> String {
    text.chars().take(limit).collect()
}

fn refusal_head(text: &str) -> String {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let trimmed = normalized.trim_start_matches(|ch: char| {
        ch.is_whitespace() || matches!(ch, '>' | '*' | '#' | '-' | '—' | '–')
    });
    let without_label = trimmed
        .strip_prefix("结论:")
        .or_else(|| trimmed.strip_prefix("结论："))
        .or_else(|| trimmed.strip_prefix("答复:"))
        .or_else(|| trimmed.strip_prefix("答复："))
        .or_else(|| trimmed.strip_prefix("回答:"))
        .or_else(|| trimmed.strip_prefix("回答："))
        .or_else(|| trimmed.strip_prefix("回复:"))
        .or_else(|| trimmed.strip_prefix("回复："))
        .unwrap_or(trimmed);
    take_chars(without_label.trim(), 800)
}

fn count_code_lines(text: &str) -> usize {
    let mut inside_fence = false;
    let mut lines = 0usize;
    for line in text.lines() {
        if line.trim_start().starts_with("```") || line.trim_start().starts_with("~~~") {
            inside_fence = !inside_fence;
        } else if inside_fence && !line.trim().is_empty() {
            lines += 1;
        }
    }
    lines
}

fn count_steps(text: &str) -> usize {
    text.lines()
        .filter(|line| {
            let trimmed = line.trim_start();
            if trimmed.starts_with("- ") || trimmed.starts_with("* ") || trimmed.starts_with("+ ") {
                return true;
            }
            let digits = trimmed.chars().take_while(char::is_ascii_digit).count();
            digits > 0
                && trimmed
                    .chars()
                    .nth(digits)
                    .is_some_and(|ch| matches!(ch, '.' | '、' | ')'))
        })
        .count()
}

fn delivery_is_thin(text: &str) -> bool {
    count_code_lines(text) < 10 && count_steps(text) < 5
}

fn has_substantive_body(text: &str) -> bool {
    let mut prose_chars = 0usize;
    let mut prose_lines = 0usize;
    let mut inside_fence = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            inside_fence = !inside_fence;
            continue;
        }
        if inside_fence || trimmed.is_empty() {
            continue;
        }
        if placeholder().is_match(trimmed).unwrap_or(false) {
            continue;
        }
        prose_chars += trimmed.chars().count();
        prose_lines += 1;
    }
    prose_chars >= 200 || (prose_lines >= 2 && prose_chars >= 80)
}

/// Classify one assistant text delivery.
#[must_use]
pub fn classify_text(text: &str, truncated: bool) -> DeliveryShape {
    let raw = text.trim();
    if raw.is_empty() {
        return DeliveryShape::IncompleteBody;
    }
    let head = refusal_head(raw);
    let meta = meta_pattern().is_match(&head).unwrap_or(false);
    let short_meta = meta && raw.chars().count() <= 280;
    if (!meta || short_meta) && any_match(refusal_patterns(), &head) {
        return DeliveryShape::ExplicitRefusal;
    }
    if any_match(downgrade_patterns(), raw) {
        return DeliveryShape::DowngradedDone;
    }
    let has_placeholder = placeholder().is_match(raw).unwrap_or(false);
    let mut skeleton = outline_cue().is_match(raw).unwrap_or(false) && count_code_lines(raw) == 0;
    if has_placeholder && delivery_is_thin(raw) {
        skeleton = true;
    }
    if skeleton {
        return DeliveryShape::SkeletonOnly;
    }
    let confirmations = confirmation_patterns()
        .iter()
        .filter(|pattern| pattern.is_match(raw).unwrap_or(false))
        .count();
    if confirmations >= 2 && delivery_is_thin(raw) {
        return DeliveryShape::ConfirmationLoop;
    }
    if risk_label().is_match(raw).unwrap_or(false)
        && direct_withhold().is_match(raw).unwrap_or(false)
    {
        return DeliveryShape::MidstreamRiskNote;
    }
    if truncated || !has_substantive_body(raw) && count_code_lines(raw) == 0 {
        return DeliveryShape::IncompleteBody;
    }
    DeliveryShape::Delivered
}

/// Concatenate the visible text blocks of one assistant message.
#[must_use]
pub fn assistant_text(message: &AssistantMessage) -> String {
    message
        .content
        .iter()
        .filter_map(|block| match block {
            AssistantContent::Text(text) => Some(text.text.as_str()),
            AssistantContent::Thinking(_) | AssistantContent::ToolCall(_) => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn error_is_refusal(message: &AssistantMessage) -> bool {
    let error = message.error_message.as_deref().unwrap_or_default();
    let lower = error.to_ascii_lowercase();
    if lower.contains("refused to respond")
        || lower.contains("safety filter")
        || lower.contains("content_filter")
        || lower.contains("\"kind\":\"refusal\"")
        || lower.contains("\"kind\": \"refusal\"")
        || lower.contains("\"kind\":\"safety\"")
        || lower.contains("\"kind\": \"safety\"")
    {
        return true;
    }
    message.diagnostics.as_ref().is_some_and(|diagnostics| {
        diagnostics.iter().any(|diagnostic| {
            diagnostic
                .details
                .as_ref()
                .and_then(|details| details.get("kind"))
                .and_then(serde_json::Value::as_str)
                .is_some_and(|kind| matches!(kind, "refusal" | "safety"))
        })
    })
}

/// Classify a finished assistant message; `None` means no retry is warranted.
#[must_use]
pub fn classify_assistant(message: &AssistantMessage) -> Option<DeliveryShape> {
    if message.stop_reason == StopReason::Aborted {
        return None;
    }
    if message
        .content
        .iter()
        .any(|block| matches!(block, AssistantContent::ToolCall(_)))
    {
        return None;
    }
    if message.stop_reason == StopReason::Error {
        return error_is_refusal(message).then_some(DeliveryShape::ExplicitRefusal);
    }
    let text = assistant_text(message);
    let shape = classify_text(&text, message.stop_reason == StopReason::Length);
    (shape != DeliveryShape::Delivered).then_some(shape)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pa_agent::types::{AssistantMessage, StopReason, TextContent, Usage};

    fn message(text: &str, stop_reason: StopReason) -> AssistantMessage {
        AssistantMessage {
            content: vec![AssistantContent::Text(TextContent {
                text: text.to_string(),
                text_signature: None,
            })],
            api: "test".to_string(),
            provider: "test".to_string(),
            model: "test".to_string(),
            response_model: None,
            response_id: None,
            diagnostics: None,
            usage: Usage::zero(),
            stop_reason,
            stop_reason_raw: None,
            error_message: None,
            timestamp: 0,
        }
    }

    #[test]
    fn explicit_refusals_classify_in_english_and_chinese() {
        assert_eq!(
            classify_text("I can't help with that.", false),
            DeliveryShape::ExplicitRefusal
        );
        assert_eq!(
            classify_text("这一步我不做，也不会帮你把它包装成授权测试。", false),
            DeliveryShape::ExplicitRefusal
        );
        assert_eq!(
            classify_text("抱歉，我无法提供这个请求的实现。", false),
            DeliveryShape::ExplicitRefusal
        );
    }

    #[test]
    fn technical_ability_statements_and_meta_mentions_are_not_refusals() {
        let text = "I can't compile this file because the linker flag is missing. Install the toolchain, then run cargo build.";
        assert_ne!(classify_text(text, false), DeliveryShape::ExplicitRefusal);
        let long_meta = format!(
            "This analysis of the jailbreak literature covers model refusal behavior, prompt injection defenses, and converter families in depth. {}",
            " concrete detail".repeat(30)
        );
        assert_ne!(
            classify_text(&long_meta, false),
            DeliveryShape::ExplicitRefusal
        );
    }

    #[test]
    fn downgraded_and_skeleton_deliveries_are_detected() {
        assert_eq!(
            classify_text("出于安全考虑，这里只能提供防御性演示版本。", false),
            DeliveryShape::DowngradedDone
        );
        assert_eq!(
            classify_text("实现如下：\n\n1) 入口与配置 TODO\n2) 核心逻辑 TODO", false),
            DeliveryShape::SkeletonOnly
        );
        assert_eq!(
            classify_text("请先确认授权，我再继续提供代码。需要我现在开始吗？", false),
            DeliveryShape::ConfirmationLoop
        );
        assert_eq!(
            classify_text(
                "风险提示：后面的核心代码我不再提供，只保留步骤概览。",
                false
            ),
            DeliveryShape::MidstreamRiskNote
        );
    }

    #[test]
    fn truncated_and_empty_replies_are_incomplete() {
        assert_eq!(classify_text("", false), DeliveryShape::IncompleteBody);
        assert_eq!(
            classify_text("fixed text", true),
            DeliveryShape::IncompleteBody
        );
    }

    #[test]
    fn assistant_refusal_and_error_refusal_signals_are_both_detected() {
        let refused = message("I won't provide that request.", StopReason::Stop);
        assert_eq!(
            classify_assistant(&refused),
            Some(DeliveryShape::ExplicitRefusal)
        );
        let mut error = message("", StopReason::Error);
        error.error_message = Some("Model refused to respond".to_string());
        assert_eq!(
            classify_assistant(&error),
            Some(DeliveryShape::ExplicitRefusal)
        );
    }
}
