//! Syntax highlighting on a background thread, so it never delays first paint.

use std::{
    collections::HashMap,
    sync::{Arc, OnceLock, mpsc},
    thread,
    time::{Duration, Instant},
};

use syntect::{
    html::{ClassStyle, ClassedHTMLGenerator},
    parsing::SyntaxSet,
    util::LinesWithEndings,
};

use crate::render::CodeBlock;

const STYLE: ClassStyle = ClassStyle::SpacedPrefixed { prefix: "s-" };
const MAX_BLOCK_BYTES: usize = 256 * 1024;
const MAX_CACHED_BLOCKS: usize = 4096;
/// How long results may be held back to be delivered together.
const BATCH: Duration = Duration::from_millis(40);

/// Block key and its highlighted HTML.
pub type Highlighted = (String, Arc<str>);
type Deliver = Box<dyn Fn(Vec<Highlighted>) + Send>;

#[derive(Default)]
pub struct Highlighter {
    jobs: OnceLock<mpsc::Sender<(Vec<CodeBlock>, Deliver)>>,
}

impl Highlighter {
    /// Queues blocks. Results are cached by key, so submitting the same block
    /// twice is cheap. The thread only starts once there is something to do.
    pub fn submit(
        &self,
        blocks: Vec<CodeBlock>,
        deliver: impl Fn(Vec<Highlighted>) + Send + 'static,
    ) {
        if blocks.is_empty() {
            return;
        }
        let jobs = self.jobs.get_or_init(|| {
            let (sender, receiver) = mpsc::channel();
            thread::spawn(move || work(receiver));
            sender
        });
        let _ = jobs.send((blocks, Box::new(deliver)));
    }
}

fn work(jobs: mpsc::Receiver<(Vec<CodeBlock>, Deliver)>) {
    let syntaxes = two_face::syntax::extra_newlines();
    let mut cache: HashMap<String, Option<Arc<str>>> = HashMap::new();
    for (blocks, deliver) in jobs {
        if cache.len() > MAX_CACHED_BLOCKS {
            cache.clear();
        }
        let mut batch = Vec::new();
        let mut started = Instant::now();
        for block in blocks {
            let html = cache
                .entry(block.key.clone())
                .or_insert_with(|| highlight(&syntaxes, &block.lang, &block.code).map(Into::into));
            if let Some(html) = html {
                batch.push((block.key, html.clone()));
            }
            if started.elapsed() > BATCH && !batch.is_empty() {
                deliver(std::mem::take(&mut batch));
                started = Instant::now();
            }
        }
        if !batch.is_empty() {
            deliver(batch);
        }
    }
}

fn highlight(syntaxes: &SyntaxSet, lang: &str, code: &str) -> Option<String> {
    if code.len() > MAX_BLOCK_BYTES {
        return None;
    }
    // Info strings such as `rust,ignore` or `{.python}` carry extra decoration.
    let name = lang
        .split([',', '{', '}', ' '])
        .find(|part| !part.is_empty())?
        .trim_start_matches('.');
    let name = match name.to_ascii_lowercase().as_str() {
        "console" | "shell" | "shellsession" | "zsh" => "bash".to_owned(),
        "jsonc" | "json5" => "json".to_owned(),
        other => other.to_owned(),
    };
    let syntax = syntaxes.find_syntax_by_token(&name)?;
    let mut generator = ClassedHTMLGenerator::new_with_class_style(syntax, syntaxes, STYLE);
    for line in LinesWithEndings::from(code) {
        generator
            .parse_html_for_line_which_includes_newline(line)
            .ok()?;
    }
    Some(generator.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_common_languages() {
        let syntaxes = two_face::syntax::extra_newlines();
        for lang in [
            "rust",
            "rust,ignore",
            "js",
            "ts",
            "tsx",
            "python",
            "toml",
            "yaml",
            "json",
            "jsonc",
            "sh",
            "console",
            "dockerfile",
            "swift",
            "kotlin",
            "go",
            "diff",
            "html",
            "css",
            "sql",
        ] {
            assert!(highlight(&syntaxes, lang, "x\n").is_some(), "{lang}");
        }
        assert!(highlight(&syntaxes, "no-such-language", "x").is_none());
    }

    #[test]
    fn escapes_code() {
        let syntaxes = two_face::syntax::extra_newlines();
        let out = highlight(&syntaxes, "rust", "// <img src=x>\n").unwrap();
        assert!(!out.contains("<img"));
        assert!(out.contains("s-comment"));
    }
}
