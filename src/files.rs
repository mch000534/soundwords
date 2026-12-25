use std::fs::{File, OpenOptions, Permissions};
use std::io;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use objc2::MainThreadMarker;
use objc2_app_kit::{NSModalResponseOK, NSOpenPanel};
use objc2_foundation::{NSString, NSURL};

use crate::language::t;

/// Creates or empties a file that other users of this Mac cannot read.
pub fn create_private(path: &Path) -> io::Result<File> {
    let file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)?;
    // The mode above only applies to new files. Some external disks have no permissions at all.
    let _ = file.set_permissions(Permissions::from_mode(0o600));
    Ok(file)
}

/// Like `create_private`, but fails if the file exists.
pub fn create_new_private(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
}

/// Asks where to save something, beginning at `start`. Only on the main thread.
pub fn choose_folder(start: Option<&Path>) -> Option<PathBuf> {
    let mtm = MainThreadMarker::new().expect("panels are only shown on the main thread");
    let panel = NSOpenPanel::openPanel(mtm);
    panel.setCanChooseFiles(false);
    panel.setCanChooseDirectories(true);
    panel.setCanCreateDirectories(true);
    panel.setPrompt(Some(&NSString::from_str(t("儲存到這裡", "Save Here"))));
    if let Some(folder) = start {
        let folder = NSString::from_str(&folder.to_string_lossy());
        panel.setDirectoryURL(Some(&NSURL::fileURLWithPath(&folder)));
    }
    if panel.runModal() != NSModalResponseOK {
        return None;
    }
    panel.URL().and_then(|url| url.to_file_path())
}
