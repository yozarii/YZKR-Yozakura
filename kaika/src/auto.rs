//! Which decider kaika uses: Gemini when a key is configured, else the local model if it is installed.

use crate::decision::{Cand, Decider, Pick, Task};
use crate::gemini::GeminiDecider;
use crate::model::LlamaDecider;
use crate::outcome::Outcome;

/// The decider for this run. With a Gemini key the local model is never started, so nothing waits on it.
pub enum Auto<'a> {
    Gemini(GeminiDecider<'a>),
    Local(LlamaDecider<'a>),
}

impl Auto<'_> {
    /// Stop anything that was started (the local model; Gemini has nothing running).
    pub fn shutdown(&self) {
        if let Auto::Local(l) = self {
            l.shutdown();
        }
    }
}

impl Decider for Auto<'_> {
    fn preload(&self) {
        match self {
            Auto::Gemini(g) => g.preload(),
            Auto::Local(l) => l.preload(),
        }
    }
    fn group_is_slow(&self) -> bool {
        match self {
            Auto::Gemini(g) => g.group_is_slow(),
            Auto::Local(l) => l.group_is_slow(),
        }
    }
    fn group(&self, items: &[String], groups: &[&str]) -> Result<Vec<(String, String)>, String> {
        match self {
            Auto::Gemini(g) => g.group(items, groups),
            Auto::Local(l) => l.group(items, groups),
        }
    }
    fn choose(&self, task: Task, query: &str, cands: &[Cand]) -> Outcome<Pick> {
        match self {
            Auto::Gemini(g) => g.choose(task, query, cands),
            Auto::Local(l) => l.choose(task, query, cands),
        }
    }
}
