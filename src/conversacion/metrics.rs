//! Quiet end-of-turn metrics under a completed answer: elapsed time, output speed, tokens and cache.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use gpui_kit::component::StyledExt as _;
use gpui_kit::*;
use rust_i18n::t;

use super::Conversacion;
use crate::tema::{ConTintes as _, FIJA};

/// What one completed turn reported about itself.
#[derive(Debug, Clone, Copy)]
pub(super) struct TurnMetrics {
    pub duration: Duration,
    /// How long it was writing: from the first streamed chunk to the last. Falls back to the whole turn.
    pub generation: Option<Duration>,
    pub output_tokens: Option<u64>,
    pub cache: Option<crate::motor::cache::Read>,
}

/// Output tokens heard during the turn going on, and the finished turns by answer piece index.
#[derive(Default)]
pub(super) struct Metrics {
    /// Exact output tokens reported by Claude and Codex usage events.
    output_tokens: Option<u64>,
    /// Characters streamed by engines that do not report output tokens, such as OpenCode / Vercel AI Gateway.
    streamed_chars: u64,
    generation_from: Option<Instant>,
    generation_to: Option<Instant>,
    by_piece: HashMap<usize, TurnMetrics>,
}

impl Metrics {
    /// Adds what the latest request wrote out, when the AI reports it.
    pub fn hears_output(&mut self, tokens: u64) {
        self.output_tokens = Some(self.output_tokens.unwrap_or(0).saturating_add(tokens));
    }

    /// Counts streamed text and thinking so OpenCode and Vercel AI Gateway turns still get output tokens and speed.
    pub fn hears_text(&mut self, text: &str, now: Instant) {
        if text.is_empty() {
            return;
        }
        self.streamed_chars = self.streamed_chars.saturating_add(text.chars().count() as u64);
        self.generation_from.get_or_insert(now);
        self.generation_to = Some(now);
    }

    /// Stores the finished turn on its closing answer and clears what was heard for the next one.
    pub fn finish(&mut self, ix: usize, duration: Duration, cache: Option<crate::motor::cache::Read>) {
        // Exact usage wins; otherwise estimate tokens from streamed characters (~4 chars per token).
        let output_tokens = self.output_tokens.take().or_else(|| {
            (self.streamed_chars > 0).then(|| self.streamed_chars.div_ceil(4))
        });
        let generation = self
            .generation_from
            .zip(self.generation_to)
            .map(|(from, to)| to.duration_since(from))
            .filter(|span| span.as_secs_f64() >= 0.05);
        self.streamed_chars = 0;
        self.generation_from = None;
        self.generation_to = None;
        self.by_piece.insert(ix, TurnMetrics { duration, generation, output_tokens, cache });
    }

    pub fn forget_output(&mut self) {
        self.output_tokens = None;
        self.streamed_chars = 0;
        self.generation_from = None;
        self.generation_to = None;
    }

    pub fn of(&self, ix: usize) -> Option<TurnMetrics> {
        self.by_piece.get(&ix).copied()
    }
}

/// Compact token count for the footer: "850", "1.2k", "14k".
fn compact_tokens(tokens: u64) -> String {
    if tokens < 1_000 {
        return tokens.to_string();
    }
    let short = |value: f64, unit: &str| {
        let fitted = if value >= 100. { format!("{value:.0}") } else { format!("{value:.1}") };
        let fitted = fitted.trim_end_matches(".0");
        format!("{fitted}{unit}")
    };
    if tokens < 1_000_000 {
        short(tokens as f64 / 1_000.0, "k")
    } else {
        short(tokens as f64 / 1_000_000.0, "M")
    }
}

/// Elapsed task time: "12.4s" or "1m 18s".
fn duration_text(duration: Duration) -> String {
    let secs = duration.as_secs_f64();
    if secs < 60.0 {
        t!("metrics.seconds", value = format!("{secs:.1}")).into_owned()
    } else {
        let total = duration.as_secs();
        t!("metrics.minutes", minutes = total / 60, seconds = total % 60).into_owned()
    }
}

impl Conversacion {
    /// The subtle line after a completed turn, or nothing when it has no metrics.
    pub(super) fn turn_metrics_footer(&self, ix: usize, cx: &App) -> Option<impl IntoElement + use<>> {
        let metrics = self.turn_metrics.of(ix)?;
        let t = cx.t();
        let mut parts: Vec<(String, Hsla)> = vec![(duration_text(metrics.duration), t.ink_soft())];
        if let Some(tokens) = metrics.output_tokens.filter(|tokens| *tokens > 0) {
            let secs = metrics.generation.unwrap_or(metrics.duration).as_secs_f64();
            if secs > 0.0 {
                let rate = (tokens as f64 / secs).round() as u64;
                if rate > 0 {
                    parts.push((t!("metrics.tokens_per_second", value = rate).into_owned(), t.ink_soft()));
                }
            }
            parts.push((t!("metrics.output_tokens", tokens = compact_tokens(tokens)).into_owned(), t.ink_soft()));
        }
        if let Some(read) = metrics.cache.filter(|read| read.total() > 0) {
            parts.push((t!("metrics.cache_percent", percent = read.percent()).into_owned(), t.good()));
        }
        let mut row = div().h_flex().items_center().gap(px(6.)).whitespace_nowrap().text_xs().font_family(FIJA);
        for (index, (text, color)) in parts.into_iter().enumerate() {
            if index > 0 {
                row = row.child(div().text_color(t.faint()).child("·"));
            }
            row = row.child(div().text_color(color).child(text));
        }
        Some(row)
    }
}

#[cfg(test)]
mod tests {
    use super::{Metrics, compact_tokens, duration_text};
    use std::time::Duration;

    #[test]
    fn compact_tokens_reads_like_the_footer() {
        assert_eq!(compact_tokens(850), "850");
        assert_eq!(compact_tokens(1_200), "1.2k");
        assert_eq!(compact_tokens(1_000), "1k");
        assert_eq!(compact_tokens(14_300), "14.3k");
        assert_eq!(compact_tokens(120_000), "120k");
        assert_eq!(compact_tokens(1_200_000), "1.2M");
    }

    #[test]
    fn duration_reads_short_and_long() {
        rust_i18n::set_locale("en");
        assert_eq!(duration_text(Duration::from_millis(12_400)), "12.4s");
        assert_eq!(duration_text(Duration::from_secs(78)), "1m 18s");
    }

    #[test]
    fn output_tokens_add_up_and_clear_when_the_turn_finishes() {
        let mut metrics = Metrics::default();
        metrics.hears_output(40);
        metrics.hears_output(28);
        metrics.finish(2, Duration::from_secs(1), None);
        assert_eq!(metrics.of(2).unwrap().output_tokens, Some(68));
        metrics.finish(3, Duration::from_secs(1), None);
        assert_eq!(metrics.of(3).unwrap().output_tokens, None);
    }

    #[test]
    fn streamed_text_gives_output_tokens_and_speed_when_the_engine_does_not_report_usage() {
        use std::time::Instant;
        let mut metrics = Metrics::default();
        let start = Instant::now();
        // 400 characters = ~100 estimated output tokens over one second.
        metrics.hears_text(&"a".repeat(200), start);
        metrics.hears_text(&"b".repeat(200), start + Duration::from_secs(1));
        metrics.finish(4, Duration::from_secs(3), None);
        let turn = metrics.of(4).unwrap();
        assert_eq!(turn.output_tokens, Some(100));
        assert_eq!(turn.generation, Some(Duration::from_secs(1)));
    }
}
