//! Opens links and reveals files through the Finder, without starting a
//! helper process. The App Sandbox forbids helper processes such as `open`.

#[cfg(target_os = "macos")]
mod imp {
    use std::path::Path;

    use objc2_app_kit::NSWorkspace;
    use objc2_foundation::{NSArray, NSString, NSURL};

    /// Opens a web address in the default browser.
    pub fn open_url(url: &str) -> Result<(), String> {
        let url = NSURL::URLWithString(&NSString::from_str(url))
            .ok_or_else(|| "not a valid address".to_owned())?;
        if NSWorkspace::sharedWorkspace().openURL(&url) {
            Ok(())
        } else {
            Err("no application can open this address".to_owned())
        }
    }

    /// Selects the file in a Finder window.
    pub fn reveal(path: &Path) {
        if let Some(url) = NSURL::from_file_path(path) {
            NSWorkspace::sharedWorkspace()
                .activateFileViewerSelectingURLs(&NSArray::from_slice(&[&*url]));
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    use std::path::Path;

    pub fn open_url(url: &str) -> Result<(), String> {
        open::that_detached(url).map_err(|error| error.to_string())
    }

    pub fn reveal(path: &Path) {
        let _ = open::that_detached(if path.is_dir() {
            path
        } else {
            path.parent().unwrap_or(path)
        });
    }
}

pub use imp::{open_url, reveal};
