//! Folder access for the Mac App Store build. The App Sandbox only lets the
//! app read the files the user picked, so a folder is granted once, and its
//! permission is kept as a security-scoped bookmark for later launches.
//! Elsewhere every folder is readable and this module does nothing.

#[cfg(target_os = "macos")]
mod imp {
    use std::{
        cell::RefCell,
        fs,
        path::{Path, PathBuf},
    };

    use objc2::rc::Retained;
    use objc2_foundation::{
        NSData, NSString, NSURL, NSURLBookmarkCreationOptions, NSURLBookmarkResolutionOptions,
    };

    thread_local! {
        /// Folders whose access has been started, with the URLs kept alive.
        static GRANTED: RefCell<Vec<(PathBuf, Retained<NSURL>)>> =
            const { RefCell::new(Vec::new()) };
    }

    /// The sandbox sets this variable in every app it confines.
    fn sandboxed() -> bool {
        std::env::var_os("APP_SANDBOX_CONTAINER_ID").is_some()
    }

    fn store() -> Option<PathBuf> {
        let home = std::env::var_os("HOME")?;
        Some(PathBuf::from(home).join("Library/Application Support/peekmd/folders.txt"))
    }

    /// Starts access to a folder. Returns false if the system refuses.
    fn start(folder: &Path, url: Retained<NSURL>) -> bool {
        // SAFETY: the URL is kept in GRANTED, so access lasts for the run.
        if !unsafe { url.startAccessingSecurityScopedResource() } {
            return false;
        }
        GRANTED.with(|granted| granted.borrow_mut().push((folder.to_owned(), url)));
        true
    }

    /// Starts access to every folder granted in an earlier run.
    pub fn restore() {
        let Some(saved) = store().and_then(|path| fs::read_to_string(path).ok()) else {
            return;
        };
        for line in saved.lines() {
            let Some((folder, hex)) = line.split_once('\t') else {
                continue;
            };
            let Some(data) = from_hex(hex) else {
                continue;
            };
            let data = NSData::with_bytes(&data);
            // SAFETY: no relative URL, and staleness is not requested.
            let resolved = unsafe {
                NSURL::URLByResolvingBookmarkData_options_relativeToURL_bookmarkDataIsStale_error(
                    &data,
                    NSURLBookmarkResolutionOptions::WithSecurityScope,
                    None,
                    std::ptr::null_mut(),
                )
            };
            // A folder that was moved or removed is simply asked for again.
            if let Ok(url) = resolved {
                start(Path::new(folder), url);
            }
        }
    }

    /// Records a folder the user chose, and starts access to it now.
    pub fn grant(folder: &Path) -> bool {
        let url = NSURL::fileURLWithPath(&NSString::from_str(&folder.to_string_lossy()));
        let data = url.bookmarkDataWithOptions_includingResourceValuesForKeys_relativeToURL_error(
            NSURLBookmarkCreationOptions::WithSecurityScope
                | NSURLBookmarkCreationOptions::SecurityScopeAllowOnlyReadAccess,
            None,
            None,
        );
        // Without a bookmark the folder is still readable until the app quits.
        if let (Ok(data), Some(path)) = (data, store()) {
            if let Some(parent) = path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let previous = fs::read_to_string(&path).unwrap_or_default();
            let line = format!("{}\t{}\n", folder.display(), to_hex(&data.to_vec()));
            let _ = fs::write(&path, previous + &line);
        }
        // The folder dialog has already given access for this run.
        if !start(folder, url.clone()) {
            GRANTED.with(|granted| granted.borrow_mut().push((folder.to_owned(), url)));
        }
        true
    }

    /// Whether the app can already read this path.
    pub fn covers(path: &Path) -> bool {
        !sandboxed()
            || GRANTED.with(|granted| {
                granted
                    .borrow()
                    .iter()
                    .any(|(folder, _)| path.starts_with(folder))
            })
    }

    fn to_hex(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    fn from_hex(text: &str) -> Option<Vec<u8>> {
        (0..text.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(text.get(i..i + 2)?, 16).ok())
            .collect()
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn hex_round_trips() {
            let bytes = [0, 1, 127, 255];
            assert_eq!(from_hex(&to_hex(&bytes)).unwrap(), bytes);
            assert_eq!(from_hex("abc"), None);
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    use std::path::Path;

    pub fn restore() {}

    pub fn grant(_folder: &Path) -> bool {
        true
    }

    pub fn covers(_path: &Path) -> bool {
        true
    }
}

pub use imp::{covers, grant, restore};
