//! Decides what a link in a document is allowed to do.

use std::path::{Path, PathBuf};

use percent_encoding::percent_decode_str;

#[derive(Debug, PartialEq)]
pub enum Target {
    /// Hand over to the default browser or mail client.
    External(String),
    /// Show in this window.
    Markdown(PathBuf, Option<String>),
    /// Any other local file. Never launched, since a document could point at an
    /// executable; it is only shown in the file manager.
    Reveal(PathBuf),
    Missing(PathBuf),
    Blocked,
}

/// The URL scheme, if any. Single letters are Windows drives, not schemes.
pub fn scheme(url: &str) -> Option<&str> {
    let (scheme, _) = url.split_once(':')?;
    let valid = scheme.len() > 1
        && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c));
    valid.then_some(scheme)
}

/// Resolves a relative or absolute path reference, dropping query and fragment.
/// Network (UNC) paths are refused: merely reading one can leak credentials.
pub fn local_path(reference: &str, base: &Path) -> Option<PathBuf> {
    let end = reference.find(['?', '#']).unwrap_or(reference.len());
    let decoded = percent_decode_str(&reference[..end]).decode_utf8().ok()?;
    if decoded.is_empty() || decoded.contains('\0') || decoded.replace('\\', "/").starts_with("//")
    {
        return None;
    }
    Some(base.join(decoded.as_ref()))
}

pub fn is_markdown(path: &Path) -> bool {
    path.extension().is_some_and(|extension| {
        ["md", "markdown", "mdown", "mkd", "mkdn", "mdx"]
            .iter()
            .any(|known| extension.eq_ignore_ascii_case(known))
    })
}

pub fn resolve(href: &str, base: &Path) -> Target {
    let href = href.trim();
    if href.starts_with("//") {
        return Target::External(format!("https:{href}"));
    }
    if let Some(scheme) = scheme(href) {
        let allowed = ["http", "https", "mailto"]
            .iter()
            .any(|known| scheme.eq_ignore_ascii_case(known));
        return if allowed {
            Target::External(href.to_owned())
        } else {
            Target::Blocked
        };
    }
    let Some(path) = local_path(href, base) else {
        return Target::Blocked;
    };
    let fragment = href.split_once('#').map(|(_, f)| f.to_owned());

    if path.is_dir() {
        let readme = path.join("README.md");
        return if readme.is_file() {
            Target::Markdown(readme, fragment)
        } else {
            Target::Reveal(path)
        };
    }
    if path.is_file() {
        return if is_markdown(&path) {
            Target::Markdown(path, fragment)
        } else {
            Target::Reveal(path)
        };
    }
    // Wikis commonly link to pages without the extension.
    let mut with_extension = path.clone().into_os_string();
    with_extension.push(".md");
    let with_extension = PathBuf::from(with_extension);
    if with_extension.is_file() {
        Target::Markdown(with_extension, fragment)
    } else {
        Target::Missing(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_urls() {
        let base = Path::new("/nowhere");
        assert_eq!(
            resolve("https://example.com", base),
            Target::External("https://example.com".into())
        );
        for blocked in [
            "javascript:alert(1)",
            "file:///etc/passwd",
            "ssh://host",
            r"\\host\share",
        ] {
            assert_eq!(resolve(blocked, base), Target::Blocked, "{blocked}");
        }
    }

    #[test]
    fn resolves_files_in_this_repository() {
        let base = Path::new(env!("CARGO_MANIFEST_DIR"));
        assert_eq!(
            resolve("README.md#usage", base),
            Target::Markdown(base.join("README.md"), Some("usage".into()))
        );
        assert_eq!(
            resolve("README", base),
            Target::Markdown(base.join("README.md"), None)
        );
        assert_eq!(
            resolve("Cargo.toml", base),
            Target::Reveal(base.join("Cargo.toml"))
        );
        assert!(matches!(resolve("nope.md", base), Target::Missing(_)));
    }

    #[test]
    fn drive_letters_are_not_schemes() {
        assert_eq!(scheme("C:/docs/a.md"), None);
        assert_eq!(scheme("notes/a:b.md"), None);
        assert_eq!(scheme("https://a"), Some("https"));
    }
}
