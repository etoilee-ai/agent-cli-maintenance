//! Homebrew replaces the staged release during upgrade. A usable moving entry
//! must reach the managed launcher without traversing that release, even before `..`.
use std::{
    fs,
    os::unix::fs::MetadataExt,
    path::{Component, Path, PathBuf},
};

pub(super) fn follows(selected: &Path, launcher: &Path, release: &Path) -> Option<()> {
    // The standard entry under the already-resolved Homebrew prefix.
    if selected == launcher {
        return Some(());
    }
    let managed = fs::symlink_metadata(launcher).ok()?;
    let staged = fs::metadata(release).ok()?;
    let mut pending = selected.to_owned();
    'resolve: for _ in 0..=40 {
        let mut path = PathBuf::new();
        let mut parts = pending.components();
        while let Some(part) = parts.next() {
            if part == Component::ParentDir {
                path.pop();
                continue;
            }
            path.push(part);
            let entry = fs::symlink_metadata(&path).ok()?;
            if entry.dev() == staged.dev() && entry.ino() == staged.ino() {
                return None;
            }
            if parts.as_path().as_os_str().is_empty()
                && (path == launcher
                    || (managed.nlink() == 1
                        && entry.dev() == managed.dev()
                        && entry.ino() == managed.ino()))
            {
                return Some(());
            }
            if entry.is_symlink() {
                let target = fs::read_link(&path).ok()?;
                // Revisit the target one directory entry at a time. Canonicalizing its parent
                // would discard a dependency on a staged directory appearing before `..`.
                pending = path.parent()?.join(target).join(parts.as_path());
                continue 'resolve;
            }
        }
        return None;
    }
    None
}
