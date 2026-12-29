//! How much of what an AI read came out of the provider's cache: what each one says about a request, and the sums of a
//! turn. Only figures an AI has told: one that says nothing of the cache gets no readout at all.

use serde_json::Value;

/// Under half from the cache is only worth pointing out when the turn read at least this much.
pub const A_LOT: u64 = 20_000;

/// What one request read, or a whole turn's requests added up.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Read {
    pub cached: u64,
    /// Written to the cache for next time, when the AI tells. It was not read from there.
    pub written: u64,
    /// Neither read from the cache nor written to it.
    pub fresh: u64,
}

impl Read {
    pub fn total(self) -> u64 {
        self.cached + self.written + self.fresh
    }

    /// Rounded down, so it never says more than there was.
    pub fn percent(self) -> u64 {
        self.cached * 100 / self.total().max(1)
    }

    pub fn is_low(self) -> bool {
        self.percent() < 50 && self.total() >= A_LOT
    }

    fn some(self) -> Option<Self> {
        (self.total() > 0).then_some(self)
    }
}

/// From Claude's `usage`, or a router's in its place. In Anthropic's, `input_tokens` leaves out the cached ones; in
/// OpenAI's way of saying it, they are inside.
pub fn from_claude(usage: &Value) -> Option<Read> {
    let figure = |name: &str| usage[name].as_u64();
    let input = figure("input_tokens").unwrap_or(0);
    let (cached, written) = (figure("cache_read_input_tokens"), figure("cache_creation_input_tokens"));
    if cached.is_some() || written.is_some() {
        return Read { cached: cached.unwrap_or(0), written: written.unwrap_or(0), fresh: input }.some();
    }
    if let Some(cached) = figure("prompt_cache_hit_tokens") {
        let fresh = figure("prompt_cache_miss_tokens").unwrap_or(0);
        return Read { cached, written: 0, fresh }.some();
    }
    let cached = usage["prompt_tokens_details"]["cached_tokens"].as_u64()?;
    let all = figure("prompt_tokens").unwrap_or(input);
    Read { cached, written: 0, fresh: all.saturating_sub(cached) }.some()
}

/// From the last request of Codex's token usage. There the cached ones are part of `inputTokens`.
pub fn from_codex(last: &Value) -> Option<Read> {
    let (all, cached) = (last["inputTokens"].as_u64()?, last["cachedInputTokens"].as_u64()?);
    let written = last["cacheWriteInputTokens"].as_u64().unwrap_or(0);
    Read { cached, written, fresh: all.saturating_sub(cached + written) }.some()
}

/// A turn as it ended.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Turn {
    pub read: Read,
    /// Whether the list of tools was the one of the turn before. Nothing, if the AI does not tell it.
    pub same_tools: Option<bool>,
}

/// What is followed of one session.
#[derive(Debug, Default)]
pub struct Readout {
    session: Option<String>,
    model: Option<String>,
    /// The requests of the turn going on.
    reading: Read,
    /// How many turns of this session have told of the cache.
    told: u32,
    /// The list of tools of this turn, and of the one before.
    tools: Option<Vec<String>>,
    before: Option<Vec<String>>,
    pub shown: Option<Turn>,
}

impl Readout {
    /// Another session starts counting again.
    pub fn session(&mut self, id: &str) {
        if self.session.as_deref() != Some(id) {
            let model = self.model.take();
            *self = Self { session: Some(id.into()), model, ..Self::default() };
        }
    }

    /// And so does another model.
    pub fn model(&mut self, model: &str) {
        let other = self.model.as_deref().is_some_and(|before| before != model);
        self.model = Some(model.into());
        if other {
            self.forget();
        }
    }

    pub fn forget(&mut self) {
        *self = Self { session: self.session.take(), model: self.model.take(), ..Self::default() };
    }

    pub fn request(&mut self, read: Read) {
        let sum = &mut self.reading;
        (sum.cached, sum.written, sum.fresh) = (sum.cached + read.cached, sum.written + read.written, sum.fresh + read.fresh);
    }

    pub fn tools(&mut self, tools: &[String]) {
        self.tools = Some(tools.into());
    }

    /// The first turn of a session had nothing to find in the cache: it is not shown.
    pub fn turn_ends(&mut self) {
        let read = std::mem::take(&mut self.reading);
        let tools = self.tools.take();
        let same_tools = tools.as_ref().zip(self.before.as_ref()).map(|(now, before)| now == before);
        self.before = tools.or(self.before.take());
        if read.total() > 0 {
            self.told += 1;
            self.shown = (self.told > 1).then_some(Turn { read, same_tools });
        } else {
            self.shown = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn read(cached: u64, written: u64, fresh: u64) -> Option<Read> {
        Some(Read { cached, written, fresh })
    }

    #[test]
    fn each_one_counts_the_cached_ones_its_own_way() {
        // Claude: what was cached is not in `input_tokens`.
        let claude = json!({"input_tokens":3,"cache_creation_input_tokens":2528,"cache_read_input_tokens":77567,"output_tokens":1});
        assert_eq!(from_claude(&claude), read(77567, 2528, 3));
        // DeepSeek, in its two shapes.
        let deepseek = json!({"prompt_tokens":2000,"prompt_cache_hit_tokens":1536,"prompt_cache_miss_tokens":464,"completion_tokens":9});
        assert_eq!(from_claude(&deepseek), read(1536, 0, 464));
        let deepseek = json!({"prompt_tokens":2000,"prompt_tokens_details":{"cached_tokens":1536}});
        assert_eq!(from_claude(&deepseek), read(1536, 0, 464));
        // Codex: what was cached is part of `inputTokens`.
        let codex = json!({"totalTokens":64600,"inputTokens":64500,"cachedInputTokens":60000,"cacheWriteInputTokens":0,"outputTokens":100});
        assert_eq!(from_codex(&codex), read(60000, 0, 4500));
        // Nothing said of the cache, or nothing read at all.
        assert_eq!(from_claude(&json!({"input_tokens":10,"output_tokens":1})), None);
        assert_eq!(from_claude(&json!({"input_tokens":0,"cache_read_input_tokens":0})), None);
        assert_eq!(from_codex(&json!({"inputTokens":10})), None);
    }

    #[test]
    fn a_turn_adds_up_its_requests_and_the_first_one_is_not_shown() {
        let mut readout = Readout::default();
        readout.session("s1");
        let tools = ["Bash".to_string(), "Read".to_string()];
        let turn = |readout: &mut Readout, tools: &[String], reads: &[Read]| {
            readout.tools(tools);
            reads.iter().for_each(|read| readout.request(*read));
            readout.turn_ends();
            readout.shown
        };
        let one = Read { cached: 93, written: 2, fresh: 5 };
        assert_eq!(turn(&mut readout, &tools, &[one]), None);
        let shown = turn(&mut readout, &tools, &[one, one]).unwrap();
        assert_eq!((shown.read.cached, shown.read.total(), shown.read.percent(), shown.same_tools), (186, 200, 93, Some(true)));
        let turned = [tools[1].clone(), tools[0].clone()];
        assert_eq!(turn(&mut readout, &turned, &[one]).unwrap().same_tools, Some(false), "the order counts");
        // A turn that says nothing shows nothing.
        assert_eq!(turn(&mut readout, &tools, &[]), None);
        // The same session and model again change nothing; another one starts over.
        readout.model("opus");
        assert!(turn(&mut readout, &tools, &[one]).is_some());
        readout.session("s1");
        readout.model("opus");
        assert!(readout.shown.is_some());
        readout.model("haiku");
        assert_eq!(turn(&mut readout, &tools, &[one]), None);
        assert!(turn(&mut readout, &tools, &[one]).is_some());
        readout.session("s2");
        assert_eq!(turn(&mut readout, &tools, &[one]), None);
    }

    #[test]
    fn only_a_big_turn_with_little_from_the_cache_is_pointed_out() {
        let low = |cached, fresh| Read { cached, written: 0, fresh }.is_low();
        assert!(low(9_000, 11_000));
        assert!(!low(9_000, 10_999), "not a lot");
        assert!(!low(10_000, 10_000), "half is not under half");
    }
}
