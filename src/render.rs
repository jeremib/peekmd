//! Markdown to sanitised HTML.
//!
//! Documents are untrusted: raw HTML is allowed, as on GitHub, but everything
//! goes through `ammonia`, and the page's CSP blocks scripts as a second layer.

use std::{
    borrow::Cow,
    collections::BTreeMap,
    fmt,
    hash::{DefaultHasher, Hash, Hasher},
    path::Path,
    sync::Mutex,
};

use comrak::{
    Options,
    adapters::{SyntaxHighlightMeta, SyntaxHighlighterAdapter},
    html::write_opening_tag,
    options::Plugins,
};
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};

use crate::links;

/// URL prefix under which the custom protocol serves local images.
pub const LOCAL_PREFIX: &str = "/local/";

/// A fenced code block that names a language. The key is a hash of its content,
/// so an unchanged block keeps its key (and its highlighting) across reloads.
#[derive(Clone, Debug)]
pub struct CodeBlock {
    pub key: String,
    pub lang: String,
    pub code: String,
}

#[derive(Default)]
pub struct Rendered {
    pub html: String,
    pub blocks: Vec<CodeBlock>,
}

/// Emits plain code tagged with its key; colours are patched in afterwards.
#[derive(Default)]
struct Collector(Mutex<Vec<CodeBlock>>);

impl SyntaxHighlighterAdapter for Collector {
    fn write_highlighted(
        &self,
        out: &mut dyn fmt::Write,
        block: &SyntaxHighlightMeta<'_>,
    ) -> fmt::Result {
        comrak::html::escape(out, block.code)
    }

    fn write_pre_tag(
        &self,
        out: &mut dyn fmt::Write,
        _: &SyntaxHighlightMeta<'_>,
        attributes: BTreeMap<&str, Cow<'_, str>>,
    ) -> fmt::Result {
        write_opening_tag(out, "pre", attributes)
    }

    fn write_code_tag(
        &self,
        out: &mut dyn fmt::Write,
        block: &SyntaxHighlightMeta<'_>,
        mut attributes: BTreeMap<&str, Cow<'_, str>>,
    ) -> fmt::Result {
        if !block.lang.is_empty() {
            let mut hasher = DefaultHasher::new();
            (block.lang, block.code).hash(&mut hasher);
            let key = format!("{:016x}", hasher.finish());
            attributes.insert("data-hl", key.clone().into());
            self.0.lock().unwrap().push(CodeBlock {
                key,
                lang: block.lang.to_owned(),
                code: block.code.to_owned(),
            });
        }
        write_opening_tag(out, "code", attributes)
    }
}

/// Renders `source`; relative image paths are resolved against `base`.
pub fn render(source: &str, base: &Path) -> Rendered {
    let mut options = Options::default();
    options.extension.strikethrough = true;
    options.extension.table = true;
    options.extension.autolink = true;
    options.extension.tasklist = true;
    options.extension.footnotes = true;
    options.extension.alerts = true;
    options.extension.shortcodes = true;
    options.extension.header_id_prefix = Some(String::new());
    options.extension.front_matter_delimiter = Some("---".into());
    options.render.r#unsafe = true;

    let collector = Collector::default();
    let mut plugins = Plugins::default();
    plugins.render.codefence_syntax_highlighter = Some(&collector);

    let source = source.strip_prefix('\u{feff}').unwrap_or(source);
    let raw = comrak::markdown_to_html_with_plugins(source, &options, &plugins);
    let html = sanitise(&raw, base);
    Rendered {
        html,
        blocks: collector.0.into_inner().unwrap(),
    }
}

fn sanitise(html: &str, base: &Path) -> String {
    let base = base.to_owned();
    let mut builder = ammonia::Builder::default();
    builder
        .add_tags(["input", "section", "picture", "source"])
        .add_generic_attributes(["id", "class", "align", "aria-label", "aria-hidden"])
        .add_tag_attributes("a", ["name"])
        .add_tag_attributes("code", ["data-hl"])
        .add_tag_attributes("details", ["open"])
        .add_tag_attributes("input", ["checked", "disabled"])
        .add_tag_attributes("source", ["srcset", "media", "type"])
        .add_tag_attribute_values("input", "type", ["checkbox"])
        .set_tag_attribute_value("input", "disabled", "")
        .add_url_schemes(["data"])
        .attribute_filter(move |tag, attribute, value| match (tag, attribute) {
            ("img", "src") => image_url(value, &base).map(Cow::Owned),
            ("source", "srcset") => Some(Cow::Owned(rewrite_srcset(value, &base))),
            _ => Some(Cow::Borrowed(value)),
        });
    builder.clean(html).to_string()
}

/// Web and data URLs pass through; paths are pointed at the custom protocol.
fn image_url(value: &str, base: &Path) -> Option<String> {
    let value = value.trim();
    if let Some(rest) = value.strip_prefix("//") {
        return Some(format!("https://{rest}"));
    }
    match links::scheme(value) {
        Some("http" | "https" | "data") => Some(value.to_owned()),
        Some(_) => None,
        None => {
            let path = links::local_path(value, base)?;
            let path = path.to_string_lossy();
            let encoded = utf8_percent_encode(&path, NON_ALPHANUMERIC);
            Some(format!("{LOCAL_PREFIX}{encoded}"))
        }
    }
}

fn rewrite_srcset(value: &str, base: &Path) -> String {
    if value.trim_start().starts_with("data:") {
        return value.to_owned(); // data URLs contain commas
    }
    value
        .split(',')
        .filter_map(|candidate| {
            let mut parts = candidate.split_whitespace();
            let url = image_url(parts.next()?, base)?;
            let descriptor = parts.next().map(|d| format!(" {d}")).unwrap_or_default();
            Some(format!("{url}{descriptor}"))
        })
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn html(source: &str) -> String {
        render(source, Path::new("/docs")).html
    }

    #[test]
    fn renders_github_extensions() {
        let out = html(
            "# Hello World\n\n| a | b |\n|:-:|---|\n| 1 | 2 |\n\n- [x] done\n\n~~old~~ https://example.com :rocket:\n\n> [!NOTE]\n> hi\n\nx[^1]\n\n[^1]: foot",
        );
        for expected in [
            r#"id="hello-world""#,
            "<table>",
            r#"align="center""#,
            r#"type="checkbox""#,
            "<del>old</del>",
            r#"href="https://example.com""#,
            "🚀",
            "markdown-alert-note",
            r#"class="footnotes""#,
        ] {
            assert!(out.contains(expected), "missing {expected} in {out}");
        }
    }

    #[test]
    fn strips_active_content() {
        let out = html(
            "<script>alert(1)</script>\n\n<img src=x onerror=alert(1)>\n\n[a](javascript:alert(1))\n\n<iframe src=\"https://example.com\"></iframe>\n\n<p style=\"position:fixed\">p</p>\n\n<input type=\"password\">",
        );
        for banned in [
            "<script",
            "alert(1)</",
            "onerror",
            "javascript:",
            "<iframe",
            "style=",
            "password",
        ] {
            assert!(!out.contains(banned), "found {banned} in {out}");
        }
    }

    #[test]
    fn hides_front_matter_and_bom() {
        let out = html("\u{feff}---\ntitle: secret\n---\n\nbody");
        assert!(!out.contains("secret"));
        assert!(out.contains("body"));
    }

    #[test]
    #[cfg(unix)]
    fn rewrites_images() {
        let out = html("![a](img/a%20b.png?raw=true) ![b](https://example.com/b.png)");
        assert!(out.contains("/local/%2Fdocs%2Fimg%2Fa%20b%2Epng"), "{out}");
        assert!(out.contains(r#"src="https://example.com/b.png""#));
        assert!(!html("<img src=\"file:///etc/x.png\">").contains("src="));
        assert!(!html(r#"<img src="\\host\share\x.png">"#).contains("src="));
    }

    #[test]
    fn code_block_keys_follow_content() {
        let first = render("```rust\nfn a() {}\n```\n\n```\nplain\n```", Path::new("/"));
        let second = render("intro\n\n```rust\nfn a() {}\n```", Path::new("/"));
        assert_eq!(first.blocks.len(), 1);
        assert_eq!(first.blocks[0].key, second.blocks[0].key);
        assert!(first.html.contains(&first.blocks[0].key));
    }
}
