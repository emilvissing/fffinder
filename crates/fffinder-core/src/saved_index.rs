//! Indexes saved on disk, so a search right after launch has the last
//! session's index to look through while fff-search walks the folders again.

use crate::index_rules::IndexRules;
use fff_search::file_picker::FilePicker;
use fff_search::{
    Error, FilePickerOptions, LayerSnapshot, SESSION_LAYER, SharedFilePicker, SharedFrecency,
};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

/// Extension of a saved scan.
const SCAN: &str = "scan";
/// Extension of the files a watcher added after that scan.
const ADDED: &str = "added";

/// Hash `bytes` with FNV-1a, which stays the same from one build of fffinder
/// to the next, unlike std's hasher, which may change with Rust.
///
/// # Arguments
///
/// * `bytes` - What to hash
///
/// # Returns
///
/// The hash as 16 hexadecimal digits, for naming a file
pub fn stable_name<'a>(bytes: impl IntoIterator<Item = &'a u8>) -> String {
    let hash = bytes
        .into_iter()
        .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
            (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
        });
    format!("{hash:016x}")
}

/// Names a root's saved index. It covers what decides which files the index
/// holds, so an index saved for other options or other rules is never read
/// back.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct Key(String);

impl Key {
    pub(crate) fn new(root: &Path, follow_symlinks: bool, rules: &IndexRules) -> Key {
        let mut named = root.as_os_str().as_encoded_bytes().to_vec();
        named.push(u8::from(follow_symlinks));
        // A root without rules keeps the name it had before there were any,
        // so the index an earlier fffinder saved for it is still its own.
        if *rules != IndexRules::default() {
            let switches = u8::from(rules.index_hidden_and_ignored)
                | u8::from(!rules.follow_ignore_files) << 1;
            // Neither a path nor a rule an index is started with holds a
            // NUL, so one ends each part, and the byte after the first is
            // never one.
            named.extend([0, 1 + switches]);
            for rule in &rules.rules {
                named.extend(rule.as_bytes());
                named.push(0);
            }
        }
        Key(stable_name(&named))
    }
}

/// The folder of saved indexes, one per root.
#[derive(Debug)]
pub(crate) struct SavedIndexes {
    dir: PathBuf,
    /// The roots to save. Held while files are written or removed, so an
    /// index can't be written back after its root was dropped.
    wanted: Mutex<HashSet<Key>>,
}

impl SavedIndexes {
    pub(crate) fn new(dir: PathBuf) -> SavedIndexes {
        SavedIndexes {
            dir,
            wanted: Mutex::default(),
        }
    }

    fn wanted(&self) -> MutexGuard<'_, HashSet<Key>> {
        self.wanted.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn file(&self, key: &Key, extension: &str) -> PathBuf {
        self.dir.join(&key.0).with_extension(extension)
    }

    /// Save only `keys` from now on, and remove everything else in the folder:
    /// other saved indexes, and what a save cut short left behind.
    pub(crate) fn keep(&self, keys: HashSet<Key>) {
        let mut wanted = self.wanted();
        *wanted = keys;
        // No folder yet means nothing was ever saved.
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return;
        };
        for path in entries.flatten().map(|entry| entry.path()) {
            let kept = path
                .file_stem()
                .is_some_and(|stem| wanted.iter().any(|key| stem == key.0.as_str()));
            if !kept {
                remove(&path);
            }
        }
    }

    /// Write `picker`'s index, unless its root isn't saved or it hasn't
    /// finished a scan.
    pub(crate) fn save(&self, key: &Key, picker: &SharedFilePicker) {
        let wanted = self.wanted();
        if !wanted.contains(key) {
            return;
        }
        // Copied under the read lock and written after it, so the watcher
        // doesn't wait for the disk.
        let layers = picker.read().ok().and_then(|guard| {
            let picker = guard.as_ref()?;
            Some((picker.export_layer(0)?, picker.export_layer(SESSION_LAYER)))
        });
        let Some((scan, added)) = layers else {
            return;
        };
        if let Err(err) = self.write(key, &scan, added.as_ref()) {
            log::warn!("saving an index: {err}");
        }
    }

    fn write(
        &self,
        key: &Key,
        scan: &LayerSnapshot,
        added: Option<&LayerSnapshot>,
    ) -> Result<(), Error> {
        std::fs::create_dir_all(&self.dir).map_err(|source| Error::LayerFile {
            path: self.dir.clone(),
            source,
        })?;
        scan.save(self.file(key, SCAN))?;
        let added_file = self.file(key, ADDED);
        match added.filter(|added| added.file_count() > 0) {
            Some(added) => added.save(added_file).map(|_| ()),
            None => {
                remove(&added_file);
                Ok(())
            }
        }
    }

    /// Open the index saved for `key` in `picker`: searchable, but as old as
    /// the save, and not watched.
    pub(crate) fn open(
        &self,
        key: &Key,
        picker: &SharedFilePicker,
        frecency: &SharedFrecency,
        options: FilePickerOptions,
    ) {
        let Some(scan) = load(&self.file(key, SCAN)) else {
            return;
        };
        // The scan that replaces this index reads the git status.
        picker.pause_git_status();
        if let Err(err) = FilePicker::new_from_snapshot(picker.clone(), frecency, options, scan) {
            log::warn!("opening a saved index: {err}");
            return;
        }
        if let Some(added) = load(&self.file(key, ADDED))
            && let Ok(mut guard) = picker.write()
            && let Some(picker) = guard.as_mut()
            && let Err(err) = picker.import_layer(added)
        {
            log::warn!("opening a saved index: {err}");
        }
    }
}

/// The snapshot at `path`. One that's damaged, or from an fff-search with
/// another format, is left for the next save to replace.
fn load(path: &Path) -> Option<LayerSnapshot> {
    match LayerSnapshot::load(path) {
        Ok(snapshot) => Some(snapshot),
        Err(Error::LayerFile { source, .. }) if source.kind() == std::io::ErrorKind::NotFound => {
            None
        }
        Err(err) => {
            log::warn!("reading {}: {err}", path.display());
            None
        }
    }
}

fn remove(path: &Path) {
    if let Err(err) = std::fs::remove_file(path)
        && err.kind() != std::io::ErrorKind::NotFound
    {
        log::warn!("removing {}: {err}", path.display());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_covers_the_root_and_its_options() {
        let none = IndexRules::default();
        let key = Key::new(Path::new("/a"), false, &none);
        assert_eq!(key, Key::new(Path::new("/a"), false, &none));
        assert_ne!(key, Key::new(Path::new("/b"), false, &none));
        assert_ne!(key, Key::new(Path::new("/a"), true, &none));
    }

    #[test]
    fn a_key_covers_the_rules_and_without_any_is_the_one_it_was() {
        let key = |follow, rules: &IndexRules| Key::new(Path::new("/a"), follow, rules);
        let none = IndexRules::default();
        // What fffinder 0.6.0 named the index of `/a`.
        assert_eq!(key(false, &none), Key(stable_name(b"/a\0")));
        assert_eq!(key(true, &none), Key(stable_name(b"/a\x01")));

        let lines = |lines: &[&str]| IndexRules {
            rules: lines.iter().map(|line| line.to_string()).collect(),
            ..Default::default()
        };
        let all = [
            none.clone(),
            lines(&["!node_modules"]),
            lines(&["!node_modules", "build"]),
            // A later line wins, so the order is part of the rules.
            lines(&["build", "!node_modules"]),
            lines(&["!node_modulesbuild"]),
            lines(&[""]),
            IndexRules {
                index_hidden_and_ignored: true,
                ..Default::default()
            },
            IndexRules {
                follow_ignore_files: false,
                ..Default::default()
            },
            IndexRules {
                index_hidden_and_ignored: true,
                follow_ignore_files: false,
                ..Default::default()
            },
        ];
        for (ix, rules) in all.iter().enumerate() {
            assert_eq!(key(false, rules), key(false, &rules.clone()));
            assert_ne!(key(false, rules), key(true, rules), "{rules:?}");
            for other in &all[ix + 1..] {
                assert_ne!(key(false, rules), key(false, other), "{rules:?} {other:?}");
            }
        }
    }

    #[test]
    fn stable_names_never_change() {
        assert_eq!(stable_name(b""), "cbf29ce484222325");
        assert_eq!(stable_name(b"a"), "af63dc4c8601ec8c");
    }
}
