//! UGC モデレーション方針・軽量コンテンツフィルタ・通報通知（STORE-2 / Guideline 1.2）。
//! 決定論的・高速なフィルタ（制御文字 / BiDi 偽装文字 / Zalgo 結合文字 / 設定可能禁止語 / 連投制限）と、
//! 通報受理時の構造化警告ログ + 任意 Webhook 通知を担う。

use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use icu_properties::props::{BidiControl, DefaultIgnorableCodePoint, GeneralCategory, Script};
use icu_properties::{CodePointMapData, CodePointSetData};
use serde_json::json;

use crate::config::ModerationConfig;
use crate::storage::AbuseReport;

pub const CURRENT_TERMS_VERSION: &str = "1.0";
const BURST_WINDOW: Duration = Duration::from_secs(10);
const MAX_CONSECUTIVE_COMBINING: usize = 8;
const MAX_TRACKED_ACTORS: usize = 10_000;

/// 誤検知を避けた最小限の重大禁止語（英語スラッグ / 一般技術用語 / `"spam"` は含めない）。
const DEFAULT_SEVERE_TERMS: &[&str] = &["kill yourself", "csam", "child porn", "死ね", "自殺しろ"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContentFilterError {
    Filtered(&'static str),
    RateLimited,
}

impl std::fmt::Display for ContentFilterError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Filtered(_) => f.write_str("message rejected by content filter"),
            Self::RateLimited => f.write_str("message rate limit exceeded"),
        }
    }
}

impl std::error::Error for ContentFilterError {}

impl ContentFilterError {
    pub fn reason(&self) -> &'static str {
        match self {
            Self::Filtered(_) => "content_filtered",
            Self::RateLimited => "rate_limited",
        }
    }
}

#[derive(Debug)]
pub struct ModerationPolicy {
    config: ModerationConfig,
    normalized_terms: Vec<String>,
    http: reqwest::Client,
    bursts: Mutex<HashMap<String, VecDeque<Instant>>>,
}

impl Default for ModerationPolicy {
    fn default() -> Self {
        Self::new(ModerationConfig::default())
    }
}

impl ModerationPolicy {
    pub fn new(config: ModerationConfig) -> Self {
        let normalized_terms = DEFAULT_SEVERE_TERMS
            .iter()
            .map(|s| normalize_for_match(s))
            .chain(config.blocked_terms.iter().map(|s| normalize_for_match(s)))
            .filter(|s| !s.is_empty())
            .collect();
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            config,
            normalized_terms,
            http,
            bursts: Mutex::new(HashMap::new()),
        }
    }

    pub fn config(&self) -> &ModerationConfig {
        &self.config
    }

    pub fn check_message(&self, actor_usr_id: &str, body: &str) -> Result<(), ContentFilterError> {
        if contains_disallowed_char(body) {
            return Err(ContentFilterError::Filtered("disallowed_char"));
        }
        if exceeds_combining_marks(body) {
            return Err(ContentFilterError::Filtered("combining_spam"));
        }
        if !self.normalized_terms.is_empty() {
            let normalized = normalize_for_match(body);
            if self
                .normalized_terms
                .iter()
                .any(|term| matches_term(&normalized, term))
            {
                return Err(ContentFilterError::Filtered("blocked_term"));
            }
        }
        if self.config.burst_limit > 0 {
            let now = Instant::now();
            let mut bursts = self.bursts.lock().unwrap_or_else(|e| e.into_inner());
            if !bursts.contains_key(actor_usr_id) && bursts.len() >= MAX_TRACKED_ACTORS {
                bursts.retain(|_, q| {
                    while q
                        .front()
                        .is_some_and(|t| now.duration_since(*t) >= BURST_WINDOW)
                    {
                        q.pop_front();
                    }
                    !q.is_empty()
                });
                if bursts.len() >= MAX_TRACKED_ACTORS {
                    return Err(ContentFilterError::RateLimited);
                }
            }
            let queue = bursts.entry(actor_usr_id.to_string()).or_default();
            while queue
                .front()
                .is_some_and(|t| now.duration_since(*t) >= BURST_WINDOW)
            {
                queue.pop_front();
            }
            if queue.len() >= self.config.burst_limit {
                return Err(ContentFilterError::RateLimited);
            }
            queue.push_back(now);
        }
        Ok(())
    }

    /// 通報受理時の通知（構造化警告ログ + 任意 Webhook）。本文スナップショットはログへ出さない。
    pub fn notify_report(&self, report: &AbuseReport) {
        tracing::warn!(
            target: "chronista_hub::moderation",
            report_id = %report.report_id,
            target_kind = %report.target_kind,
            target_user = ?report.target_user,
            room_id = ?report.room_id,
            msg_id = ?report.msg_id,
            reason = %report.reason,
            "UGC abuse report submitted"
        );
        let Some(url) = self.config.webhook_url.clone() else {
            return;
        };
        let http = self.http.clone();
        let target_label = report
            .msg_id
            .as_deref()
            .or(report.target_user.as_deref())
            .unwrap_or("unknown");
        let payload = json!({
            "event": "abuse_report.created",
            "reportId": report.report_id,
            "targetKind": report.target_kind,
            "targetUser": report.target_user,
            "roomId": report.room_id,
            "msgId": report.msg_id,
            "reason": report.reason,
            "createdAt": report.created_at,
            "text": format!(
                "[Chronista Hub] Abuse report {} ({}) reason={} target={}",
                report.report_id, report.target_kind, report.reason, target_label
            ),
        });
        tokio::spawn(async move {
            match http.post(&url).json(&payload).send().await {
                Ok(resp) if !resp.status().is_success() => {
                    tracing::warn!(
                        target: "chronista_hub::moderation",
                        status = %resp.status(),
                        "moderation webhook returned non-success status"
                    );
                }
                Ok(_) => {}
                Err(err) => {
                    tracing::warn!(
                        target: "chronista_hub::moderation",
                        error = %err.without_url(),
                        "moderation webhook delivery failed"
                    );
                }
            }
        });
    }
}

pub(crate) fn contains_disallowed_char(text: &str) -> bool {
    static BIDI_CONTROL: OnceLock<icu_properties::CodePointSetDataBorrowed<'static>> =
        OnceLock::new();
    let bidi = BIDI_CONTROL.get_or_init(CodePointSetData::new::<BidiControl>);
    text.chars().any(|c| {
        if c == '\n' || c == '\r' || c == '\t' {
            return false;
        }
        c.is_control() || bidi.contains(c)
    })
}

fn general_category(c: char) -> GeneralCategory {
    static GC: OnceLock<icu_properties::CodePointMapDataBorrowed<'static, GeneralCategory>> =
        OnceLock::new();
    GC.get_or_init(CodePointMapData::<GeneralCategory>::new)
        .get(c)
}

fn is_combining_mark(c: char) -> bool {
    matches!(
        general_category(c),
        GeneralCategory::NonspacingMark
            | GeneralCategory::EnclosingMark
            | GeneralCategory::SpacingMark
    )
}

fn exceeds_combining_marks(text: &str) -> bool {
    let mut run = 0usize;
    for c in text.chars() {
        if is_combining_mark(c) {
            run += 1;
            if run > MAX_CONSECUTIVE_COMBINING {
                return true;
            }
        } else {
            run = 0;
        }
    }
    false
}

fn is_default_ignorable(c: char) -> bool {
    static DI: OnceLock<icu_properties::CodePointSetDataBorrowed<'static>> = OnceLock::new();
    DI.get_or_init(CodePointSetData::new::<DefaultIgnorableCodePoint>)
        .contains(c)
}

fn normalize_for_match(text: &str) -> String {
    text.chars()
        .filter(|&c| {
            general_category(c) != GeneralCategory::Format
                && !is_default_ignorable(c)
                && !matches!(c, '\u{FE00}'..='\u{FE0F}' | '\u{E0100}'..='\u{E01EF}')
        })
        .flat_map(char::to_lowercase)
        .collect()
}

fn script_of(c: char) -> Script {
    static SCRIPT: OnceLock<icu_properties::CodePointMapDataBorrowed<'static, Script>> =
        OnceLock::new();
    SCRIPT.get_or_init(CodePointMapData::<Script>::new).get(c)
}

fn is_latin_word_char(c: char) -> bool {
    c.is_ascii_digit() || script_of(c) == Script::Latin || is_combining_mark(c)
}

fn matches_term(haystack: &str, term: &str) -> bool {
    if term.is_empty() || term.len() > haystack.len() {
        return false;
    }
    if term == "死ね" {
        let mut start = 0;
        while let Some(pos) = haystack[start..].find(term) {
            let abs = start + pos;
            let end = abs + term.len();
            let next = haystack[end..].chars().next();
            if !matches!(next, Some('ば' | 'な' | 'る')) {
                return true;
            }
            let step = haystack[abs..].chars().next().map_or(1, char::len_utf8);
            start = abs + step;
        }
        return false;
    }
    if !term.chars().any(|c| script_of(c) == Script::Latin) {
        return haystack.contains(term);
    }
    let mut start = 0;
    while let Some(pos) = haystack[start..].find(term) {
        let abs = start + pos;
        let end = abs + term.len();
        let left_ok = abs == 0
            || !haystack[..abs]
                .chars()
                .next_back()
                .is_some_and(is_latin_word_char);
        let right_ok = end == haystack.len()
            || !haystack[end..]
                .chars()
                .next()
                .is_some_and(is_latin_word_char);
        if left_ok && right_ok {
            return true;
        }
        let step = haystack[abs..].chars().next().map_or(1, char::len_utf8);
        start = abs + step;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_normal_japanese_english_and_multiline_messages() {
        let p = ModerationPolicy::default();
        assert!(
            p.check_message("usr_1", "こんにちは！\n調子はどうですか？\tOK")
                .is_ok()
        );
        assert!(p.check_message("usr_1", "spam").is_ok());
        assert!(
            p.check_message("usr_1", "check https://hub.chronista.club/@mako")
                .is_ok()
        );
    }

    #[test]
    fn rejects_control_and_bidi_override_chars() {
        let p = ModerationPolicy::default();
        assert_eq!(
            p.check_message("usr_1", "hello\u{0000}world"),
            Err(ContentFilterError::Filtered("disallowed_char"))
        );
        assert_eq!(
            p.check_message("usr_1", "hello\u{202E}dlrow"),
            Err(ContentFilterError::Filtered("disallowed_char"))
        );
        assert_eq!(
            p.check_message("usr_1", "hi\u{2066}spoof\u{2069}"),
            Err(ContentFilterError::Filtered("disallowed_char"))
        );
    }

    #[test]
    fn rejects_zalgo_combining_mark_flood() {
        let p = ModerationPolicy::default();
        let ok_text = format!("e{}", "\u{0301}".repeat(8));
        let bad_text = format!("e{}", "\u{0301}".repeat(9));
        assert!(p.check_message("usr_1", &ok_text).is_ok());
        assert_eq!(
            p.check_message("usr_1", &bad_text),
            Err(ContentFilterError::Filtered("combining_spam"))
        );
    }

    #[test]
    fn matches_custom_blocked_terms_with_latin_boundaries_and_cjk_substring() {
        let p = ModerationPolicy::new(ModerationConfig {
            webhook_url: None,
            blocked_terms: vec!["badword".into(), "禁止語".into()],
            burst_limit: 20,
        });
        assert!(p.check_message("usr_1", "mybadwordhere").is_ok());
        assert_eq!(
            p.check_message("usr_1", "this is BAD\u{200B}WORD!"),
            Err(ContentFilterError::Filtered("blocked_term"))
        );
        assert_eq!(
            p.check_message("usr_1", "これは禁止語を含む"),
            Err(ContentFilterError::Filtered("blocked_term"))
        );
    }

    #[test]
    fn rejects_default_severe_terms_without_false_positives() {
        let p = ModerationPolicy::default();
        assert_eq!(
            p.check_message("usr_1", "Please kill yourself"),
            Err(ContentFilterError::Filtered("blocked_term"))
        );
        assert_eq!(
            p.check_message("usr_1", "死ね"),
            Err(ContentFilterError::Filtered("blocked_term"))
        );
        assert!(p.check_message("usr_1", "spam").is_ok());
        assert!(
            p.check_message("usr_1", "Let's ship Chronista Hub v1.0!")
                .is_ok()
        );
    }

    #[test]
    fn enforces_per_user_burst_limit() {
        let p = ModerationPolicy::new(ModerationConfig {
            webhook_url: None,
            blocked_terms: vec![],
            burst_limit: 2,
        });
        assert!(p.check_message("usr_a", "1").is_ok());
        assert!(p.check_message("usr_a", "2").is_ok());
        assert_eq!(
            p.check_message("usr_a", "3"),
            Err(ContentFilterError::RateLimited)
        );
        assert!(p.check_message("usr_b", "1").is_ok());
    }

    #[test]
    fn caps_tracked_actors_at_max_tracked_actors() {
        let p = ModerationPolicy::new(ModerationConfig {
            webhook_url: None,
            blocked_terms: vec![],
            burst_limit: 5,
        });
        for i in 0..MAX_TRACKED_ACTORS {
            assert!(p.check_message(&format!("usr_{i}"), "ok").is_ok());
        }
        assert_eq!(
            p.check_message("usr_overflow", "ok"),
            Err(ContentFilterError::RateLimited)
        );
        assert!(p.check_message("usr_0", "still allowed").is_ok());
        assert_eq!(
            p.bursts.lock().unwrap_or_else(|e| e.into_inner()).len(),
            MAX_TRACKED_ACTORS
        );
    }

    #[test]
    fn redacts_webhook_url_in_config_debug() {
        let cfg = ModerationConfig {
            webhook_url: Some("https://hooks.example.com/services/SECRET_TOKEN".into()),
            blocked_terms: vec!["bad".into()],
            burst_limit: 10,
        };
        let debug = format!("{cfg:?}");
        assert!(!debug.contains("SECRET_TOKEN"), "{debug}");
        assert!(debug.contains("<redacted>"), "{debug}");
    }

    #[test]
    fn catches_unicode_bidi_combining_format_and_cjk_adjacent_ascii_counterexamples() {
        let p = ModerationPolicy::new(ModerationConfig {
            webhook_url: None,
            blocked_terms: vec!["badword".into()],
            burst_limit: 20,
        });
        // Japanese-adjacent ASCII terms must match.
        for s in [
            "お前はcsamを持ってる",
            "kill yourselfって言った",
            "このbadwordめ",
        ] {
            assert_eq!(
                p.check_message("usr_1", s),
                Err(ContentFilterError::Filtered("blocked_term")),
                "{s}"
            );
        }
        // Still must not match inside an ASCII identifier/word.
        assert!(p.check_message("usr_1", "mybadwordhere").is_ok());
        // Format characters (WORD JOINER U+2060, SOFT HYPHEN U+00AD) stripped before matching.
        assert_eq!(
            p.check_message("usr_1", "c\u{2060}sam"),
            Err(ContentFilterError::Filtered("blocked_term"))
        );
        assert_eq!(
            p.check_message("usr_1", "c\u{00AD}sam"),
            Err(ContentFilterError::Filtered("blocked_term"))
        );
        // Unicode combining enclosing mark outside U+0300..=U+036F (U+0489).
        assert_eq!(
            p.check_message("usr_1", &format!("a{}", "\u{0489}".repeat(9))),
            Err(ContentFilterError::Filtered("combining_spam"))
        );
        // ARABIC LETTER MARK U+061C (Unicode Bidi_Control).
        assert_eq!(
            p.check_message("usr_1", "abc\u{061C}123"),
            Err(ContentFilterError::Filtered("disallowed_char"))
        );
        // Accented Latin word boundaries (avoid false positives like French "conçu" / "cafés").
        let latin = ModerationPolicy::new(ModerationConfig {
            webhook_url: None,
            blocked_terms: vec!["con".into(), "café".into()],
            burst_limit: 20,
        });
        assert!(latin.check_message("usr_1", "conçu").is_ok());
        assert!(latin.check_message("usr_1", "myconhere").is_ok());
        assert!(latin.check_message("usr_1", "cafés").is_ok());
        for bad in ["con", "このconめ", "c'est con!", "このcaféめ", "un café!"] {
            assert_eq!(
                latin.check_message("usr_1", bad),
                Err(ContentFilterError::Filtered("blocked_term")),
                "{bad}"
            );
        }
        // Variation selectors / CGJ stripped before matching.
        for evaded in ["死\u{FE0F}ね", "csam\u{FE0F}", "c\u{034F}sam"] {
            assert_eq!(
                p.check_message("usr_1", evaded),
                Err(ContentFilterError::Filtered("blocked_term")),
                "{evaded:?}"
            );
        }
        // Common Japanese verb inflections of 死ぬ must not trigger false positives.
        for ok in ["プロセスが死ねば再起動する", "まだ死ねない", "まだ死ねる"]
        {
            assert!(p.check_message("usr_1", ok).is_ok(), "{ok}");
        }
    }
}
