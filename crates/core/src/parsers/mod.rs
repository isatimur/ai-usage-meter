mod claude;
mod codex;
mod opencode;

pub use claude::{dedupe, discover_claude_files, parse_claude_file};
pub use codex::{codex_thread_fallback, discover_codex_files, parse_codex_file};
pub use opencode::read_opencode;

use crate::event::{Tool, UsageEvent};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq)]
pub struct Fork {
    pub session: String,
    pub parent: String,
}

#[derive(Default)]
pub struct ParseOutput {
    pub events: Vec<UsageEvent>,
    pub next_offset: u64,
    pub fork: Option<Fork>,
}

pub trait FileSource: Sync {
    fn tool(&self) -> Tool;
    fn discover(&self, folder: &Path) -> Vec<PathBuf>;
    fn parse(&self, path: &Path, from_offset: u64) -> std::io::Result<ParseOutput>;
}

pub fn file_sources() -> &'static [&'static dyn FileSource] {
    &[&claude::ClaudeSource, &codex::CodexSource]
}
