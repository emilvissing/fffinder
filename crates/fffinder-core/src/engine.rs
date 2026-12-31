//! Search engine: one `fff-search` index per search root, searched in
//! parallel and merged by score. Folders outside every root get a temporary
//! index on demand, so "search this folder" works anywhere. Apps come from
//! an [`AppList`] instead of an index. Each root's index is saved on disk and
//! answers after the next launch until the root has been scanned again.

use crate::app_list::AppList;
use crate::config::{SearchCase, SearchSettings};
use crate::entry::{FileEntry, display_name};
use crate::index_rules::{IndexRules, LocationRules};
use crate::kind::{self, KindFilter};
use crate::listing::{self, SortKey, SortOrder};
use crate::saved_index::{Key, SavedIndexes};
use fff_search::file_picker::FilePicker;
use fff_search::{
    Casing, Constraint, DirItem, DirSearchConfig, FFFMode, FilePickerIgnoreOptions,
    FilePickerOptions, FrecencyTracker, FuzzyQuery, FuzzySearchOptions, GitRecencyConfig,
    GrepConfig, GrepMode, GrepSearchOptions, MixedItemRef, PaginationArgs, ParserConfig,
    QueryParser, QueryTracker, Score, SearchResult, SharedFilePicker, SharedFrecency,
    SharedQueryTracker, WatchEvent, WatchEventKind, WatchId, WatchOptions,
};
use icu_normalizer::properties::{
    CanonicalCombiningClassMapBorrowed, CanonicalCompositionBorrowed,
    CanonicalDecompositionBorrowed, Decomposed,
};
use icu_normalizer::{ComposingNormalizerBorrowed, DecomposingNormalizerBorrowed};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet, VecDeque};
use std::ops::{Deref, DerefMut, Range};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant, SystemTime};

/// Temporary (outside-of-roots) indexes kept alive, most recent first.
const MAX_ADHOC: usize = 3;

/// The most files that came or went which [`Changes`] keeps by path. Past
/// that many between two looks, a search is told only that things changed.
const CHANGES_KEPT: usize = 512;

/// The most folders that [`Changes`] keeps the index's name for, of those
/// searched by another name than they were given by. Only a search that a
/// window still shows is asked after, so a few are plenty.
const RESPELLED_KEPT: usize = 16;

#[derive(Debug, Clone)]
pub struct EngineOptions {
    pub roots: Vec<PathBuf>,
    /// Folders whose apps "This Computer" searches find by name without
    /// indexing them (see [`AppList`]); empty for none.
    pub app_dirs: Vec<PathBuf>,
    /// Directory for frecency/query-history databases and saved indexes;
    /// `None` disables them.
    pub db_dir: Option<PathBuf>,
    /// Keep indexes live with filesystem watchers (when `search.watch` is on).
    pub watch: bool,
    /// fff-search's options from Settings.
    pub search: SearchSettings,
}

#[derive(Clone)]
struct RootIndex {
    path: PathBuf,
    /// `path` with symlinks resolved, to recognize folders spelled another
    /// way (`/private/var/…` for `/var/…` on macOS).
    canonical: PathBuf,
    picker: SharedFilePicker,
    /// The index saved by an earlier run, open only until `picker`'s first
    /// scan ends.
    saved: SharedFilePicker,
    /// Live [`Watch`] subscriptions on this root, shared by its clones.
    watches: Arc<AtomicUsize>,
    /// Its watcher reports to the engine's [`Changes`]. Shared by the
    /// copies of this index, which are all the one picker.
    followed: Arc<Mutex<bool>>,
    /// The root's own rules for what its index holds, which the index was
    /// started with.
    rules: IndexRules,
}

impl RootIndex {
    fn start(
        path: &Path,
        rules: IndexRules,
        frecency: &SharedFrecency,
        watch: bool,
        settings: &SearchSettings,
    ) -> anyhow::Result<RootIndex> {
        let picker = SharedFilePicker::default();
        Self::index(&picker, path, &rules, frecency, watch, settings)?;
        Ok(RootIndex {
            path: path.to_path_buf(),
            canonical: std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf()),
            picker,
            saved: SharedFilePicker::default(),
            watches: Arc::default(),
            followed: Arc::default(),
            rules,
        })
    }

    /// This root with an index made from nothing by `rules`. fff-search has
    /// no way to give an index other rules, so the picker gets a new index in
    /// place of the one it has, which keeps the root's watch subscriptions.
    /// The index saved for the root was made by the rules it had, so the new
    /// one has none to answer from.
    fn restart(
        &self,
        rules: IndexRules,
        frecency: &SharedFrecency,
        watch: bool,
        settings: &SearchSettings,
    ) -> anyhow::Result<RootIndex> {
        Self::index(&self.picker, &self.path, &rules, frecency, watch, settings)?;
        Ok(RootIndex {
            saved: SharedFilePicker::default(),
            rules,
            ..self.clone()
        })
    }

    /// Have `picker` index `path` from nothing, by `rules` and by where
    /// `path` is now ([`ignore_options`]). A picker that has an index gets
    /// the new one in its place and keeps its watch subscriptions.
    fn index(
        picker: &SharedFilePicker,
        path: &Path,
        rules: &IndexRules,
        frecency: &SharedFrecency,
        watch: bool,
        settings: &SearchSettings,
    ) -> anyhow::Result<()> {
        FilePicker::new_with_shared_state_and_ignore_options(
            picker.clone(),
            frecency.clone(),
            picker_options(path, watch, settings),
            ignore_options(path, rules),
        )
        .map_err(|e| anyhow::anyhow!("cannot index {}: {e}", path.display()))
    }

    /// The name of this root's saved index.
    fn key(&self, settings: &SearchSettings) -> Key {
        Key::new(&self.path, settings.follow_symlinks, &self.rules)
    }

    /// Whether the index was started with the rules for where its root is
    /// now. They differ once the root has come into a git repository, or out
    /// of one, since then.
    fn rules_fit(&self) -> bool {
        let guard = self.picker.read().ok();
        let started_with = guard
            .as_ref()
            .and_then(|g| g.as_ref())
            .map(|picker| picker.ignore_options().extra_ignore.clone());
        drop(guard);
        let now = ignore_options(&self.path, &self.rules).extra_ignore;
        started_with.is_none_or(|rules| rules == now)
    }

    /// In the background, open the index `files` holds for this root until
    /// the scan just started ends, then save what the scan found.
    fn restore_and_save(
        &self,
        files: Arc<SavedIndexes>,
        frecency: SharedFrecency,
        settings: &SearchSettings,
    ) {
        let root = self.clone();
        let key = root.key(settings);
        let options = picker_options(&root.path, false, settings);
        let spawned = std::thread::Builder::new()
            .name("saved-index".into())
            .spawn(move || {
                files.open(&key, &root.saved, &frecency, options);
                root.picker.wait_for_scan(Duration::MAX);
                if let Ok(mut saved) = root.saved.write() {
                    *saved = None;
                }
                files.save(&key, &root.picker);
            });
        if let Err(err) = spawned {
            log::warn!("restoring an index: {err}");
        }
    }

    /// The index to search: the saved one while the first scan runs, if
    /// there is one, else the live one.
    fn read(&self) -> Result<impl Deref<Target = Option<FilePicker>> + '_, fff_search::Error> {
        if self.scanning() {
            let saved = self.saved.read()?;
            if saved.is_some() {
                return Ok(saved);
            }
        }
        self.picker.read()
    }

    /// [`Self::read`], to change that index.
    fn write(&self) -> Result<impl DerefMut<Target = Option<FilePicker>> + '_, fff_search::Error> {
        if self.scanning() {
            let saved = self.saved.write()?;
            if saved.is_some() {
                return Ok(saved);
            }
        }
        self.picker.write()
    }

    /// Whether a search has an index to look through, live or saved.
    fn searchable(&self) -> bool {
        !self.scanning() || self.saved.read().is_ok_and(|saved| saved.is_some())
    }

    /// How many better indexes are still to come: the saved one and the
    /// scan's, the scan's alone, or none.
    fn pending(&self) -> usize {
        usize::from(self.scanning()) + usize::from(!self.searchable())
    }

    /// Where this root's index can hold `item`, an item that left the disk
    /// or came back, spelled the way fff spells `base`. A folder holding the
    /// whole root gives `base`. Usually one spelling; two when the item was
    /// reached through a link and fff found it under both.
    ///
    /// # Arguments
    ///
    /// * `item` - The item, as the caller spelled it and with links resolved
    /// * `base` - The index's base path
    ///
    /// # Returns
    ///
    /// The spellings inside `base`; empty when the root holds none of them
    fn spellings(&self, item: &Noted, base: &Path) -> Vec<PathBuf> {
        let (path, real) = (item.path.as_path(), item.real.as_deref());
        let holds_root = item.is_dir
            && (self.path.starts_with(path)
                || base.starts_with(path)
                || real.is_some_and(|real| self.canonical.starts_with(real)));
        if holds_root {
            return vec![base.to_path_buf()];
        }
        let mut spellings = Vec::with_capacity(2);
        let as_given = self.in_base(path, base);
        if as_given.starts_with(base) {
            spellings.push(as_given);
        }
        if let Some(rest) = real.and_then(|real| real.strip_prefix(&self.canonical).ok()) {
            let resolved = base.join(rest);
            if !spellings.contains(&resolved) {
                spellings.push(resolved);
            }
        }
        spellings
    }

    /// Whether a [`Watch`] subscription is live on this root. The engine's
    /// own subscription ([`Self::follow`]) isn't one: it only counts
    /// changes, and a folder that [`Engine::forget`] takes out before the
    /// watcher sees it go is counted there.
    fn is_watched(&self) -> bool {
        self.watches.load(Ordering::Relaxed) > 0
    }

    /// Whether the index's watcher reports to the engine's [`Changes`].
    fn follows(&self) -> bool {
        *self.followed.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Have the index's watcher report what it sees to `changes`, if it
    /// doesn't yet. False while there is no watcher to ask: fff-search starts
    /// it once the index is finished.
    fn follow(&self, changes: &Arc<Changes>) -> bool {
        let mut followed = self.followed.lock().unwrap_or_else(|e| e.into_inner());
        if *followed {
            return true;
        }
        let guard = self.picker.read().ok();
        let base = guard
            .as_ref()
            .and_then(|g| g.as_ref())
            .map(|picker| picker.base_path().to_path_buf());
        drop(guard);
        let Some(base) = base else {
            return false;
        };
        // The index keeps the callback and the callback only the counts, so
        // it goes when the index does, and nothing has to end it.
        let report = Arc::clone(changes);
        let index = base.clone();
        *followed = self
            .picker
            .watch("", WatchOptions::default(), move |_, events| {
                report.note(&index, events)
            })
            .is_ok();
        if *followed {
            changes.reports(base);
        }
        *followed
    }

    /// `scope`, a folder in this root, spelled the way fff spells the root's
    /// base path, which starts every path fff returns. On Windows fff
    /// canonicalizes the base (long names, no `\\?\`), so it can differ from
    /// the root as given, as `C:\Users\RUNNER~1` does from `C:\Users\runneradmin`.
    fn in_base(&self, scope: &Path, base: &Path) -> PathBuf {
        match scope.strip_prefix(&self.path) {
            Ok(rest) if rest.as_os_str().is_empty() => base.to_path_buf(),
            Ok(rest) => base.join(rest),
            Err(_) => scope.to_path_buf(),
        }
    }

    /// Whether its index is still being built; cheaper than [`Self::status`],
    /// which counts folders.
    fn scanning(&self) -> bool {
        let guard = self.picker.read().ok();
        guard
            .as_ref()
            .and_then(|g| g.as_ref())
            .is_none_or(|p| p.get_scan_progress().is_scanning)
    }

    fn status(&self) -> RootStatus {
        let guard = self.picker.read().ok();
        let picker = guard.as_ref().and_then(|g| g.as_ref());
        match picker {
            Some(p) => {
                let progress = p.get_scan_progress();
                RootStatus {
                    path: self.path.clone(),
                    scanning: progress.is_scanning,
                    finishing: !progress.is_scanning && p.is_post_scan_active(),
                    indexed_files: if progress.is_scanning {
                        progress.scanned_files_count
                    } else {
                        p.live_file_count()
                    },
                    indexed_dirs: p.get_dirs().iter().filter(|d| !d.is_deleted()).count(),
                    git_repo: p.has_git_repo(),
                }
            }
            None => RootStatus {
                path: self.path.clone(),
                scanning: true,
                finishing: false,
                indexed_files: 0,
                indexed_dirs: 0,
                git_repo: false,
            },
        }
    }
}

/// How fff-search indexes `path` under `settings`.
fn picker_options(path: &Path, watch: bool, settings: &SearchSettings) -> FilePickerOptions {
    FilePickerOptions {
        base_path: path.to_string_lossy().into_owned(),
        mode: FFFMode::Neovim,
        watch: watch && settings.watch,
        follow_symlinks: settings.follow_symlinks,
        enable_content_indexing: settings.content_index,
        enable_mmap_cache: settings.preload_files,
        git_recency: GitRecencyConfig {
            enabled: settings.git_recency,
            ..Default::default()
        },
        // Roots are chosen by the user, so home and `/` are allowed.
        enable_fs_root_scanning: true,
        enable_home_dir_scanning: true,
        ..Default::default()
    }
}

/// The folders fff-search leaves out of an index that is in no git
/// repository, as it names them: a copy made by hand of its private list
/// (`IGNORED_DIRS` in its `src/ignore.rs`), which differs by system. Two
/// tests watch the copy, `an_index_outside_git_skips_every_listed_folder_at_any_depth`
/// and `fff_search_alone_skips_every_listed_folder_at_the_top_of_an_index_only`,
/// and `docs/manual.md` prints it under "What the index skips".
const SKIPPED_FOLDERS: &[&str] = &[
    "node_modules",
    "__pycache__",
    "venv",
    ".venv",
    "target/debug",
    "target/release",
    "target/rust-analyzer",
    "target/criterion",
    "go/pkg/mod",
    ".cargo/registry",
    ".rustup/toolchains",
    ".gradle/caches",
    ".m2/repository",
    ".npm/_cacache",
    ".pub-cache",
    #[cfg(not(target_os = "windows"))]
    ".local/state",
    #[cfg(target_os = "macos")]
    "Library/Application Support",
    #[cfg(target_os = "macos")]
    "Library/Caches",
    #[cfg(target_os = "macos")]
    "Library/Containers",
    #[cfg(target_os = "macos")]
    "Library/Group Containers",
    #[cfg(target_os = "macos")]
    "Library/pnpm",
    #[cfg(target_os = "macos")]
    "Library/Metadata",
    #[cfg(target_os = "macos")]
    "Library/Developer/CoreSimulator",
    #[cfg(target_os = "macos")]
    "Library/Android",
    #[cfg(target_os = "macos")]
    "Library/Logs",
    #[cfg(target_os = "macos")]
    "Library/Daemon Containers",
    #[cfg(target_os = "macos")]
    "Library/Trial",
    #[cfg(target_os = "macos")]
    "Library/Preferences",
    #[cfg(target_os = "macos")]
    "Library/Messages",
    #[cfg(target_os = "macos")]
    "Library/IdentityServices",
    #[cfg(target_os = "windows")]
    "bin/Debug",
    #[cfg(target_os = "windows")]
    "bin/Release",
    #[cfg(target_os = "windows")]
    "Program Files",
    #[cfg(target_os = "windows")]
    "Program Files (x86)",
    #[cfg(target_os = "windows")]
    "AppData/Local",
    #[cfg(target_os = "windows")]
    "AppData/Roaming",
];

/// What fff-search is told about the index of `path`, a folder with the
/// rules `own`: what to leave out on top of what it leaves out itself, what
/// to bring back, and which of its own skipping to drop.
///
/// Its walker reads a listed folder whose name has a slash (`target/debug`)
/// as a path from the top of the index and skips it there only, so each of
/// those gets a rule that skips it wherever it is. The rule ends as
/// fff-search's own does, without a slash: one that asked for a folder would
/// pass over a link to one, which an index that follows links goes into.
/// One under a dot name needs none: outside git, hidden folders are skipped
/// before any rule is asked.
/// Inside a git repository fff-search skips no folder by name, and a rule
/// would, so an index there gets none. With any rule set, fff-search's
/// watcher also walks a folder that arrives from the top of the index, which
/// is what makes it take in what a scan of the folder would.
///
/// The folder's own lines come after those, so where both speak of a folder
/// its own line wins. A folder that is to hold hidden and ignored files has
/// fff-search take no notice of git, which also drops its list, so there the
/// rules for the listed folders are left out as well.
fn ignore_options(path: &Path, own: &IndexRules) -> FilePickerIgnoreOptions {
    let mut rules: Vec<String> = Vec::new();
    if !own.index_hidden_and_ignored && !in_repository(path) {
        let listed = SKIPPED_FOLDERS
            .iter()
            .filter(|folder| folder.contains('/') && !folder.starts_with('.'));
        rules.extend(listed.map(|folder| format!("**/{folder}")));
    }
    rules.extend(own.rules.iter().cloned());
    FilePickerIgnoreOptions {
        extra_ignore: Arc::from(rules),
        disable_git: own.index_hidden_and_ignored,
        disable_ignore_files: !own.follow_ignore_files,
    }
}

/// Whether fff-search refuses to start an index by `rules`. A NUL character
/// in a line is all it refuses.
fn refuses(rules: &IndexRules) -> bool {
    rules.rules.iter().any(|line| line.contains('\0'))
}

/// The rules the index of `root` is started with: its own of `rules`, or
/// none when fff-search would refuse those, so that the root is still
/// indexed, as a root without rules is.
fn rules_for(rules: &LocationRules, root: &Path) -> IndexRules {
    Some(rules.of(root))
        .filter(|own| !refuses(own))
        .unwrap_or_default()
}

/// Log each root whose rules fff-search would refuse, once, when the rules
/// arrive. Nothing else tells of it: the root is indexed without them.
fn warn_of_refused(rules: &LocationRules) {
    for (root, _) in rules.locations().filter(|(_, own)| refuses(own)) {
        log::warn!(
            "{} is indexed without its index rules: one of them holds a NUL character",
            root.display()
        );
    }
}

/// Whether fff-search takes `path` to be in a git repository: at its top or
/// in a folder of its working tree. This asks what each of its scans asks,
/// so the two agree until a repository is made or removed there. From then
/// on they differ until the index is started again, which a launch does and
/// [`Engine::rescan`].
fn in_repository(path: &Path) -> bool {
    fff_search::git::backend_info(path).1.is_some()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RootStatus {
    pub path: PathBuf,
    /// Its first scan or a rescan is running. Searches use the index saved by
    /// an earlier run meanwhile, when there is one.
    pub scanning: bool,
    /// Scanned and searchable, while fff-search still reads each file once
    /// to flag binaries, which takes minutes for a large folder.
    #[serde(default)]
    pub finishing: bool,
    /// Files scanned so far while scanning, or live files once ready.
    pub indexed_files: usize,
    #[serde(default)]
    pub indexed_dirs: usize,
    pub git_repo: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SearchRequest {
    pub query: String,
    /// Only return results under this folder.
    pub scope: Option<PathBuf>,
    pub kind: KindFilter,
    pub limit: usize,
    pub show_hidden: bool,
    /// With [`KindFilter::Any`], leave folders out.
    pub files_only: bool,
    /// What the hits are going to be sorted by. When more match than
    /// `limit`, the list is then the first of every match in this order,
    /// the largest of them all, say, and not the best `limit`. That is only
    /// done where weak matches can't take the place of strong ones by it; a
    /// search where they could lists its best matches whatever this says,
    /// and [`SearchResponse::sort_chooses`] says which it was. The hits come
    /// back best first either way, for the caller to put in order. `None`
    /// and [`SortKey::Relevance`] ask for the best.
    pub sort: Option<SortOrder>,
    /// Read from the disk when each file was made and its permissions,
    /// which the index doesn't hold. A sort by creation date reads them too.
    pub full_metadata: bool,
    /// Read when each hit was last opened, which takes another read. A sort
    /// by that date reads it too.
    pub last_opened: bool,
}

/// What the index knows about one folder's items: see [`Engine::folder_stats`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FolderStats {
    /// Bytes under each subfolder.
    pub sizes: std::collections::HashMap<PathBuf, u64>,
    /// Git status of each file that isn't clean: `modified`, `untracked`, …
    pub git: std::collections::HashMap<PathBuf, String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SearchHit {
    pub entry: FileEntry,
    pub score: i32,
    /// Byte ranges in `entry.name` to highlight.
    pub highlights: Vec<(usize, usize)>,
    pub git_status: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SearchResponse {
    pub hits: Vec<SearchHit>,
    pub total_matched: usize,
    pub total_indexed: usize,
    pub elapsed: Duration,
    /// True when some searched index was still scanning (results incomplete,
    /// or from a saved index).
    pub indexing: bool,
    /// More items matched than the limit let into `hits`.
    pub truncated: bool,
    /// Whether a sort (see [`SearchRequest::sort`]) says which items `hits`
    /// holds. In the answer to a search made with one, it did: they are the
    /// first of the matches in its order. In the answer to a search made
    /// without, one may: the limit cut the list, and nothing in it is a
    /// match a sort would set aside.
    pub sort_chooses: bool,
}

/// How `GrepRequest::patterns` match.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GrepModeKind {
    #[default]
    Plain,
    Regex,
    /// Tolerates typos and gaps.
    Fuzzy,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct GrepRequest {
    /// One or more patterns; a line matching any of them is a hit.
    pub patterns: Vec<String>,
    pub mode: GrepModeKind,
    pub scope: Option<PathBuf>,
    /// The most matching lines to return, however few files they are in;
    /// 0 for 200.
    pub limit: usize,
    /// Context lines to include around each match.
    pub before: usize,
    pub after: usize,
    /// Matches kept per file; 0 keeps up to `limit`.
    pub per_file: usize,
    /// Strip leading whitespace from lines (for display).
    pub trim: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GrepHit {
    pub path: PathBuf,
    pub line: u64,
    pub column: usize,
    /// Offset of the line from the start of the file.
    pub byte_offset: u64,
    pub text: String,
    /// Byte ranges within `text`.
    pub ranges: Vec<(usize, usize)>,
    pub context_before: Vec<String>,
    pub context_after: Vec<String>,
}

/// An indexed file or folder, for listing the whole index.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IndexedItem {
    pub path: PathBuf,
    /// The search location it belongs to.
    pub root: PathBuf,
    pub is_dir: bool,
    pub size: u64,
    pub modified: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct GrepResponse {
    pub hits: Vec<GrepHit>,
    pub files_with_matches: usize,
    pub files_searched: usize,
    pub elapsed: Duration,
    pub indexing: bool,
    /// The time limit (Settings › Search engine) ended the search before
    /// every file was searched.
    pub stopped: bool,
    /// More may match than `hits` holds: the search ended at its `limit`, or
    /// was told to stop, with matches left out or files left unsearched.
    pub more: bool,
}

/// Items about to leave the disk, each noted as a folder or not while it can
/// still be read. A folder is forgotten with a pass over its root's files,
/// a file with one lookup.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Leaving {
    /// Each path, and whether it's a folder.
    items: Vec<(PathBuf, bool)>,
}

impl Leaving {
    /// Note `paths` before they're trashed or deleted.
    ///
    /// # Arguments
    ///
    /// * `paths` - Items the caller is about to remove; ones that don't exist
    ///   are noted as files
    ///
    /// # Returns
    ///
    /// The items, for [`Leaving::gone`] once the removal is done
    pub fn note<P: AsRef<Path>>(paths: impl IntoIterator<Item = P>) -> Leaving {
        Leaving {
            items: paths
                .into_iter()
                .map(|path| {
                    let path = path.as_ref();
                    (path.to_path_buf(), path.is_dir())
                })
                .collect(),
        }
    }

    /// The items that left the disk, once the removal is done. One that's
    /// still there, as after a removal that stopped part way, is dropped.
    ///
    /// # Returns
    ///
    /// What [`Engine::forget`] takes out of the index
    pub fn gone(self) -> Gone {
        Gone {
            items: self
                .items
                .into_iter()
                .filter(|(path, _)| is_gone(path))
                .map(|(path, is_dir)| Noted::new(path, is_dir))
                .collect(),
        }
    }
}

/// Whether nothing is at `path`, not even a broken link. Any other error,
/// as from a network volume that stopped answering, counts as still there,
/// so nothing that may exist leaves the list or the index.
fn is_gone(path: &Path) -> bool {
    matches!(
        path.symlink_metadata(),
        Err(err) if matches!(err.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory)
    )
}

/// `path` with the links in its folder resolved, to find it in an index
/// that reached it another way, as `/private/tmp/x` for `/tmp/x`. The item's
/// own name is kept, so an item that is itself a link isn't followed.
/// `None` when its folder can't be read.
fn real_spelling(path: &Path) -> Option<PathBuf> {
    let folder = std::fs::canonicalize(path.parent()?).ok()?;
    Some(folder.join(path.file_name()?))
}

/// An item noted leaving the disk or coming back.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Noted {
    /// Spelled as the caller spelled it.
    path: PathBuf,
    /// From [`real_spelling`], read while the item's folder exists.
    real: Option<PathBuf>,
    is_dir: bool,
}

impl Noted {
    fn new(path: PathBuf, is_dir: bool) -> Noted {
        Noted {
            real: real_spelling(&path),
            path,
            is_dir,
        }
    }
}

/// Items that left the disk, from [`Leaving::gone`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Gone {
    items: Vec<Noted>,
}

impl Gone {
    /// The paths that left.
    ///
    /// # Returns
    ///
    /// Each path, spelled as it was noted
    pub fn paths(&self) -> impl Iterator<Item = &Path> {
        self.items.iter().map(|item| item.path.as_path())
    }

    /// Whether nothing left, as when the removal failed at the first item.
    ///
    /// # Returns
    ///
    /// `true` when there's nothing for [`Engine::forget`] to do
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

/// A change subscription from [`Engine::watch`]; dropping it unsubscribes.
pub struct Watch {
    pub events: std::sync::mpsc::Receiver<Vec<WatchEvent>>,
    subscriptions: Vec<Subscription>,
}

/// One root's part of a [`Watch`].
struct Subscription {
    picker: SharedFilePicker,
    id: WatchId,
    /// The root's [`RootIndex::watches`].
    watches: Arc<AtomicUsize>,
}

impl Drop for Watch {
    fn drop(&mut self) {
        for subscription in &self.subscriptions {
            subscription.picker.unwatch(subscription.id);
            subscription.watches.fetch_sub(1, Ordering::Relaxed);
        }
    }
}

/// What the indexes' watchers have reported since the engine started, and
/// what the engine was told has left the disk or come back to it where no
/// watcher says so ([`Engine::forget`], [`Engine::remember`]). The counts
/// let a window see, for the price of reading two numbers, that a list it
/// shows may be out of date. The files that came or went of late are kept by
/// path as well, so a search can tell whether any of them is its business
/// before it runs again.
#[derive(Default)]
struct Changes {
    /// Files added, removed and renamed so far. A rescan is one more, and so
    /// is a folder that left an index, or came back to one, with the files
    /// in it.
    listed: AtomicU64,
    /// Those and each report of a file written to, as far as Recents shows
    /// files where they are.
    recent: AtomicU64,
    /// The first count as of the last change the engine counted for what it
    /// was told itself without knowing the files: see [`Engine::own_since`].
    own: AtomicU64,
    log: Mutex<ChangeLog>,
}

#[derive(Default)]
struct ChangeLog {
    /// The last files that came or went, oldest first. Each has its number:
    /// how many changes were counted before it.
    files: VecDeque<(u64, FileChange)>,
    /// The count as of the last rescan. A change from before it can't be
    /// told from the rest any more: by then anything may have changed.
    rescanned: u64,
    /// The file that the changes last counted for Recents were all writes
    /// to, and that count as of the first of them. Empty once anything else
    /// is counted.
    written: PathBuf,
    written_since: u64,
    /// The folders of the indexes that report, as fff-search spells them,
    /// which is how the paths of their files begin.
    bases: Vec<PathBuf>,
    /// The folders that the last searches found in an index under other
    /// names than they were given by, each as given and then as searched,
    /// the last one first. The paths of the files in such a folder begin
    /// with the name it was searched by.
    respelled: VecDeque<(PathBuf, PathBuf)>,
}

/// A file an index took in, let go of, or both, when it was renamed.
struct FileChange {
    /// Where it is now, and its path inside the index's folder in lowercase
    /// and spelled one way ([`as_compared`]), which is where a search's words
    /// are looked for.
    now: Option<(PathBuf, String)>,
    /// Where it was.
    was: Option<PathBuf>,
}

impl Changes {
    /// Take in what the watcher of the index of `base` reports.
    fn note(&self, base: &Path, events: &[WatchEvent]) {
        let mut log = self.log.lock().unwrap_or_else(|e| e.into_inner());
        for event in events {
            let (now, was) = match event.kind {
                WatchEventKind::Rescan => {
                    self.count_rescan(&mut log);
                    continue;
                }
                WatchEventKind::Modified => {
                    // Each report counts, as none says what it is of: a file
                    // written to, or one only opened, which macOS notes with
                    // the file. What that does to Recents depends on where
                    // the file is in it, which a window knows, so the file
                    // is kept for the window to ask after.
                    if recents_shows(base, &event.path) {
                        let number = self.recent.fetch_add(1, Ordering::Relaxed);
                        if log.written != event.path {
                            log.written.clone_from(&event.path);
                            log.written_since = number;
                        }
                    }
                    continue;
                }
                WatchEventKind::Created => (Some(&event.path), None),
                WatchEventKind::Removed => (None, Some(&event.path)),
                WatchEventKind::Renamed => (Some(&event.path), event.from.as_ref()),
            };
            if [now, was]
                .into_iter()
                .flatten()
                .any(|path| recents_shows(base, path))
            {
                log.written.clear();
                self.recent.fetch_add(1, Ordering::Relaxed);
            }
            let number = self.listed.load(Ordering::Relaxed);
            let change = FileChange {
                now: now.map(|path| {
                    // A search finds no letters above the folder it
                    // searches, so those of the index's own path are left
                    // out.
                    let inside = path.strip_prefix(base).unwrap_or(path);
                    (path.clone(), as_compared(&inside.to_string_lossy()))
                }),
                was: was.cloned(),
            };
            log.files.push_back((number, change));
            if log.files.len() > CHANGES_KEPT {
                log.files.pop_front();
            }
            self.listed.store(number + 1, Ordering::Relaxed);
        }
    }

    /// Count a rescan: any file may have come or gone by the time it ends.
    fn rescan(&self) {
        let mut log = self.log.lock().unwrap_or_else(|e| e.into_inner());
        self.count_rescan(&mut log);
    }

    /// Count, as a rescan is counted, what the engine was told has left the
    /// disk or come back when nothing says which files it was: a folder with
    /// the files in it, or more files than are kept by path.
    fn rescan_own(&self) {
        let mut log = self.log.lock().unwrap_or_else(|e| e.into_inner());
        self.count_rescan(&mut log);
        self.own.store(log.rescanned, Ordering::Relaxed);
    }

    fn count_rescan(&self, log: &mut ChangeLog) {
        // No search is told of a file from before a rescan, so none is kept.
        log.files.clear();
        log.written.clear();
        log.rescanned = self.listed.fetch_add(1, Ordering::Relaxed) + 1;
        self.recent.fetch_add(1, Ordering::Relaxed);
    }

    /// The index of `base` reports from now on.
    fn reports(&self, base: PathBuf) {
        let mut log = self.log.lock().unwrap_or_else(|e| e.into_inner());
        if !log.bases.contains(&base) {
            log.bases.push(base);
        }
    }

    /// Take in files that the engine was told have left the index of `base`
    /// (`Removed`) or come back to it (`Created`), the way that index's
    /// watcher reports a file that goes or comes. More of them than are kept
    /// by path are one change that may be any search's business, as a rescan
    /// is.
    fn note_own(&self, base: &Path, kind: WatchEventKind, files: &[impl AsRef<Path>]) {
        if files.len() > CHANGES_KEPT {
            return self.rescan_own();
        }
        if files.is_empty() {
            return;
        }
        let events: Vec<WatchEvent> = files
            .iter()
            .map(|path| WatchEvent {
                path: path.as_ref().to_path_buf(),
                kind,
                from: None,
            })
            .collect();
        self.reports(base.to_path_buf());
        self.note(base, &events);
    }

    /// Keep the name that a search of the folder `given` searched it by, or
    /// with `None` that it searched it as given.
    fn searched_as(&self, given: &Path, searched: Option<&Path>) {
        let mut log = self.log.lock().unwrap_or_else(|e| e.into_inner());
        log.respelled.retain(|(folder, _)| folder != given);
        if let Some(searched) = searched {
            log.respelled
                .push_front((given.to_path_buf(), searched.to_path_buf()));
            log.respelled.truncate(RESPELLED_KEPT);
        }
    }
}

#[derive(Default)]
struct Indexes {
    roots: Vec<RootIndex>,
    adhoc: Vec<RootIndex>,
}

/// The folders apps are read from, and what was read.
#[derive(Default)]
struct Apps {
    dirs: Vec<PathBuf>,
    /// Read by the first search that wants it, and again once a folder in it
    /// changes.
    list: Option<Arc<AppList>>,
}

pub struct Engine {
    indexes: RwLock<Indexes>,
    apps: RwLock<Apps>,
    /// Sizes of app bundles outside the roots, by path, with the bundle's
    /// modification time when it was added up.
    bundle_sizes: RwLock<HashMap<PathBuf, (Option<SystemTime>, u64)>>,
    frecency: SharedFrecency,
    queries: SharedQueryTracker,
    watch: bool,
    search: RwLock<SearchSettings>,
    /// Where the roots' indexes are saved; `None` keeps them in memory only.
    saved: Option<Arc<SavedIndexes>>,
    /// The roots' own rules for what their indexes hold. They are changed,
    /// and read to index by, only while `indexes` is held for writing, so
    /// the indexes are always those of the rules here.
    rules: RwLock<LocationRules>,
    generation: AtomicU64,
    changes: Arc<Changes>,
}

impl Engine {
    pub fn new(options: EngineOptions) -> Arc<Engine> {
        Self::with_index_rules(options, LocationRules::default())
    }

    /// [`Self::new`], with each root's own rules for what its index holds.
    /// They come with the roots because a root's saved index goes by its
    /// rules: roots indexed first and given their rules afterwards would
    /// have their saved indexes removed at every launch.
    ///
    /// # Arguments
    ///
    /// * `options` - The roots and how they are indexed
    /// * `rules` - The rules of each root that has any
    ///
    /// # Returns
    ///
    /// The engine, indexing its roots in the background
    pub fn with_index_rules(options: EngineOptions, rules: LocationRules) -> Arc<Engine> {
        warn_of_refused(&rules);
        let (frecency, queries) = open_dbs(options.db_dir.as_deref());
        let engine = Arc::new(Engine {
            indexes: RwLock::new(Indexes::default()),
            apps: RwLock::new(Apps {
                dirs: options.app_dirs,
                list: None,
            }),
            bundle_sizes: RwLock::default(),
            frecency,
            queries,
            watch: options.watch,
            search: RwLock::new(options.search),
            saved: options
                .db_dir
                .map(|dir| Arc::new(SavedIndexes::new(dir.join("indexes")))),
            rules: RwLock::new(rules),
            generation: AtomicU64::new(0),
            changes: Arc::default(),
        });
        // An app that holds its roots back at first still wants their saved
        // indexes, which setting no roots would remove.
        if !options.roots.is_empty() {
            engine.set_roots(&options.roots);
        }
        engine
    }

    /// Replace the indexed roots. A root that is unchanged keeps its index.
    pub fn set_roots(&self, roots: &[PathBuf]) {
        let roots = normalize_roots(roots);
        let restarted = {
            let mut indexes = self.indexes.write().unwrap_or_else(|e| e.into_inner());
            self.index_roots(&mut indexes, &roots)
        };
        if restarted {
            self.changes.rescan();
        }
    }

    /// Each root's own rules for what its index holds.
    pub fn index_rules(&self) -> LocationRules {
        self.rules.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// The rules the index of a root goes by.
    ///
    /// # Arguments
    ///
    /// * `root` - The root's path
    ///
    /// # Returns
    ///
    /// The root's own rules as its index was started with them; those of a
    /// root without rules when it has none, when fff-search refuses the ones
    /// it has, and when `root` isn't indexed
    pub fn index_rules_of(&self, root: &Path) -> IndexRules {
        let indexes = self.read_indexes();
        let index = indexes.roots.iter().find(|r| r.path == root);
        index.map(|r| r.rules.clone()).unwrap_or_default()
    }

    /// Use new rules for what the roots' indexes hold. A root whose rules
    /// changed is indexed again from nothing, by its new ones, and searches
    /// are told as they are of a rescan; every other root keeps its index.
    /// Rules for a folder that is no root wait until it is one.
    ///
    /// # Arguments
    ///
    /// * `rules` - The rules of each root that has any
    pub fn set_index_rules(&self, rules: LocationRules) {
        let restarted = {
            let mut indexes = self.indexes.write().unwrap_or_else(|e| e.into_inner());
            {
                let mut current = self.rules.write().unwrap_or_else(|e| e.into_inner());
                if *current == rules {
                    return;
                }
                warn_of_refused(&rules);
                *current = rules;
            }
            let roots: Vec<PathBuf> = indexes.roots.iter().map(|r| r.path.clone()).collect();
            // An app that still holds its roots back has none here, and
            // indexing none would remove the saved indexes they wait for.
            !roots.is_empty() && self.index_roots(&mut indexes, &roots)
        };
        if restarted {
            self.changes.rescan();
        }
    }

    /// Make `indexes` those of `roots`, which are normalized, by the rules
    /// each has now. A root keeps its index while its path and its rules are
    /// what they were. One with other rules is indexed again in the picker
    /// it has. Returns whether any was, for the caller to count as a rescan
    /// once it has let go of `indexes`: a search on a window found in the
    /// old index what the new one may not hold.
    fn index_roots(&self, indexes: &mut Indexes, roots: &[PathBuf]) -> bool {
        let settings = self.search_settings();
        let rules = self.index_rules();
        let wanted: Vec<(&PathBuf, IndexRules)> = roots
            .iter()
            .map(|root| (root, rules_for(&rules, root)))
            .collect();
        let keys = wanted
            .iter()
            .map(|(root, rules)| Key::new(root, settings.follow_symlinks, rules));
        self.keep_saved(keys.collect(), &settings);
        let mut keep: Vec<RootIndex> = Vec::new();
        let mut restarted = false;
        for (root, rules) in wanted {
            let existing = indexes.roots.iter().find(|r| &r.path == root);
            let started = match existing {
                Some(existing) if existing.rules == rules => {
                    keep.push(existing.clone());
                    continue;
                }
                Some(existing) => {
                    restarted = true;
                    existing.restart(rules, &self.frecency, self.watch, &settings)
                }
                None => RootIndex::start(root, rules, &self.frecency, self.watch, &settings),
            };
            match started {
                Ok(index) => {
                    if let Some(files) = self.saved.as_ref().filter(|_| settings.save_index) {
                        index.restore_and_save(Arc::clone(files), self.frecency.clone(), &settings);
                    }
                    keep.push(index);
                }
                Err(err) => log::warn!("{err}"),
            }
        }
        indexes.roots = keep;
        self.generation.fetch_add(1, Ordering::Relaxed);
        restarted
    }

    /// Keep the saved indexes named by `keys` and remove the others, or all
    /// of them when `settings` turns saving off.
    fn keep_saved(&self, keys: HashSet<Key>, settings: &SearchSettings) {
        let Some(files) = &self.saved else {
            return;
        };
        files.keep(match settings.save_index {
            true => keys,
            false => HashSet::new(),
        });
    }

    /// Save every root's index as it is now, with what changed since its
    /// scan, for the next launch to search until it has scanned again. A root
    /// still on its first scan keeps the index saved before. Saving 260,000
    /// files takes about 60 ms.
    pub fn save_indexes(&self) {
        let Some(files) = &self.saved else {
            return;
        };
        let settings = self.search_settings();
        let roots = self.read_indexes().roots.clone();
        for root in &roots {
            files.save(&root.key(&settings), &root.picker);
        }
    }

    /// Read apps from `dirs` from now on; empty stops finding apps.
    pub fn set_app_dirs(&self, dirs: &[PathBuf]) {
        *self.apps.write().unwrap_or_else(|e| e.into_inner()) = Apps {
            dirs: dirs.to_vec(),
            list: None,
        };
    }

    /// The app list, read again first if a folder in it changed.
    fn app_list(&self) -> Arc<AppList> {
        {
            let apps = self.apps.read().unwrap_or_else(|e| e.into_inner());
            if let Some(list) = apps.list.as_ref().filter(|l| l.is_current()) {
                return Arc::clone(list);
            }
        }
        let mut apps = self.apps.write().unwrap_or_else(|e| e.into_inner());
        let list = Arc::new(AppList::scan(&apps.dirs));
        apps.list = Some(Arc::clone(&list));
        list
    }

    pub fn search_settings(&self) -> SearchSettings {
        self.search
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Use new fff-search options. Changing how folders are indexed (symlinks,
    /// watching, git recency, content index, preloading) rebuilds every index.
    /// Turning saving on saves them now, and turning it off removes the files.
    pub fn set_search_settings(&self, settings: SearchSettings) {
        let (reindex, saving) = {
            let mut current = self.search.write().unwrap_or_else(|e| e.into_inner());
            let reindex = current.index_options() != settings.index_options();
            let saving = current.save_index != settings.save_index;
            *current = settings.clone();
            (reindex, saving)
        };
        if reindex {
            let roots = self.roots();
            *self.indexes.write().unwrap_or_else(|e| e.into_inner()) = Indexes::default();
            self.set_roots(&roots);
        } else if saving {
            let roots = self.read_indexes().roots.clone();
            self.keep_saved(roots.iter().map(|r| r.key(&settings)).collect(), &settings);
            self.save_indexes();
        }
        self.generation.fetch_add(1, Ordering::Relaxed);
    }

    pub fn roots(&self) -> Vec<PathBuf> {
        self.read_indexes()
            .roots
            .iter()
            .map(|r| r.path.clone())
            .collect()
    }

    /// Bumped whenever the set of roots changes.
    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Relaxed)
    }

    pub fn status(&self) -> Vec<RootStatus> {
        self.read_indexes()
            .roots
            .iter()
            .map(RootIndex::status)
            .collect()
    }

    pub fn is_scanning(&self) -> bool {
        self.read_indexes().roots.iter().any(RootIndex::scanning)
    }

    /// How many indexes a search in `scope` still waits for. Each time a
    /// saved index opens or a scan ends this drops, and the same search can
    /// find more; until then it would find the same again. Like a search of
    /// the folder, it asks the disk where the folder is and takes the
    /// indexes' locks, so it isn't for a window's thread.
    ///
    /// # Arguments
    ///
    /// * `scope` - The folder searched; `None` for every root
    ///
    /// # Returns
    ///
    /// 0 once every index covering `scope` is scanned
    pub fn pending(&self, scope: Option<&Path>) -> usize {
        let spelled = scope.and_then(|s| self.root_spelling(s));
        self.indexes_for(spelled.as_deref().or(scope))
            .iter()
            .map(RootIndex::pending)
            .sum()
    }

    /// Block until every root can be searched, from its saved index or its
    /// finished first scan, or `timeout` passes.
    pub fn wait_ready(&self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        let roots = self.read_indexes().roots.clone();
        while !roots.iter().all(RootIndex::searchable) {
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        true
    }

    /// Create the index covering `scope` if needed and wait up to `timeout`
    /// for its scan. Returns whether it is ready.
    pub fn prepare(&self, scope: Option<&Path>, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        // The index a search of the folder goes to, which is the one that
        // covers the folder as the search spells it.
        let as_indexed = scope.and_then(|s| self.root_spelling(s));
        let scope = as_indexed.as_deref().or(scope);
        self.indexes_for(scope).iter().all(|r| {
            let left = deadline.saturating_duration_since(Instant::now());
            r.picker.wait_for_scan(left)
        })
    }

    /// Whether `folder` is in a git repository, at its top or in a folder of
    /// its working tree, as fff-search sees it. An index there holds hidden
    /// files and skips no folder by name; one outside does neither. An index
    /// that holds hidden and ignored files takes no notice of git, so its
    /// [`RootStatus::git_repo`] is false wherever its folder is, and this
    /// still tells. It asks the disk, so it isn't for a window's thread.
    ///
    /// # Arguments
    ///
    /// * `folder` - The folder, such as a search location
    ///
    /// # Returns
    ///
    /// `true` when a repository's working tree holds the folder
    pub fn in_repository(folder: &Path) -> bool {
        in_repository(folder)
    }

    /// Rescan every root (for example after permissions changed). A root
    /// that has come into a git repository, or out of one, since its index
    /// was started is indexed from nothing: fff-search finds that out in a
    /// rescan, but keeps the rules the index was started with, which are
    /// those of the other case.
    pub fn rescan(&self) {
        let settings = self.search_settings();
        for root in &self.read_indexes().roots {
            let (index, path) = (&root.picker, &root.path);
            let rescanned = match root.rules_fit() {
                true => index
                    .trigger_full_rescan_async(&self.frecency)
                    .map_err(|e| anyhow::anyhow!("rescan {}: {e}", path.display())),
                false => {
                    let rules = &root.rules;
                    RootIndex::index(index, path, rules, &self.frecency, self.watch, &settings)
                }
            };
            if let Err(err) = rescanned {
                log::warn!("{err}");
            }
        }
        // Counted once the scans are under way, so a search made on seeing
        // the count finds them running and waits for what they bring.
        self.changes.rescan();
    }

    /// Have every index report its changes from now on, for [`Self::changes`]
    /// to count. An index can do that only once fff-search watches its
    /// folders, which starts when the index is finished, so this is asked
    /// again until it says that all of them do. With watching off there is
    /// nothing to wait for. It takes the indexes' locks, so it isn't for a
    /// window's thread.
    pub fn follow_changes(&self) -> bool {
        if !self.watch || !self.search_settings().watch {
            return true;
        }
        let indexes: Vec<RootIndex> = {
            let indexes = self.read_indexes();
            indexes
                .roots
                .iter()
                .chain(&indexes.adhoc)
                .cloned()
                .collect()
        };
        let mut all = true;
        for index in &indexes {
            // Each is asked, also after one that isn't ready.
            all &= index.follow(&self.changes);
        }
        all
    }

    /// How many changes the indexes have reported so far: the files added,
    /// removed or renamed, and those together with each report of a file
    /// written to, as far as Recents would show the files. A rescan counts
    /// in both, and so does what [`Self::forget`] and [`Self::remember`]
    /// are told has left the disk or come back, where no watcher says so to
    /// a search. They only grow, and reading them takes no lock, so a window
    /// compares them with what it last saw as often as it likes.
    pub fn changes(&self) -> (u64, u64) {
        (
            self.changes.listed.load(Ordering::Relaxed),
            self.changes.recent.load(Ordering::Relaxed),
        )
    }

    /// The file reported, when reports of that one file being written to are
    /// all the changes counted for Recents since `seen`, the second count of
    /// [`Self::changes`] as it was then. Writing to a file puts it first in
    /// Recents and leaves the rest as it is, so a window that has the file
    /// first already has nothing to read again, however long the writing
    /// goes on, as a download's does. Any other window has one change to
    /// catch up with, and needn't wait for the reports to stop.
    pub fn only_written_since(&self, seen: u64) -> Option<PathBuf> {
        let log = self.changes.log.lock().unwrap_or_else(|e| e.into_inner());
        let alone = !log.written.as_os_str().is_empty() && log.written_since <= seen;
        alone.then(|| log.written.clone())
    }

    /// Whether a change counted since `seen`, the first count of
    /// [`Self::changes`] as it was then, is one that [`Self::forget`] or
    /// [`Self::remember`] counted as any search's business: a folder that
    /// left an index or came back to one with the files in it, or more files
    /// than are kept by path. Every search on screen runs again for such a
    /// change, as for a rescan. It is the app's own doing, though, and no
    /// sign of files that keep coming and going, so a search that comes out
    /// as it was needn't be followed less closely for it.
    pub fn own_since(&self, seen: u64) -> bool {
        seen < self.changes.own.load(Ordering::Relaxed)
    }

    /// Which of the files that came or went may have changed what a search
    /// lists. A file that went matters when the search lists it, or a folder
    /// it was in, which may have gone with it. A renamed file is still in
    /// the folders that both its paths are in, so those have not. A file
    /// that came matters when the search could list it, or a folder it
    /// brought along: when it is in the folder searched, is of the kind, and
    /// has the search's words, their letters in order, in its path inside
    /// the search location. That leaves a new near miss with a typo out. One
    /// the search lists already brings nothing: the window that renamed a
    /// result has it under its new name by the time the index reports it.
    /// The search has to run again to know more, and need not when this is
    /// empty.
    ///
    /// # Arguments
    ///
    /// * `req` - The search
    /// * `numbers` - The changes to go through, by their place in the first
    ///   count of [`Self::changes`]: from the count last gone through to the
    ///   count now
    /// * `lists` - Whether the search lists a path, as its results stand
    ///
    /// # Returns
    ///
    /// The paths, or `None` when anything may have changed: the index was
    /// rescanned, a folder left it or came back with the files in it, or
    /// more files came and went than are kept
    pub fn changes_for(
        &self,
        req: &SearchRequest,
        numbers: Range<u64>,
        lists: impl Fn(&Path) -> bool,
    ) -> Option<Vec<PathBuf>> {
        let words = strict_words(req);
        let log = self.changes.log.lock().unwrap_or_else(|e| e.into_inner());
        let dropped = log
            .files
            .front()
            .is_some_and(|(oldest, _)| numbers.start < *oldest);
        if numbers.start < log.rescanned || dropped {
            return None;
        }
        // The search's folder by the name it was searched by, which is the
        // one the files in it are reported under.
        let searched = req.scope.as_deref().and_then(|given| {
            let (_, searched) = log.respelled.iter().find(|(folder, _)| folder == given)?;
            Some(SearchRequest {
                scope: Some(searched.clone()),
                ..req.clone()
            })
        });
        let req = searched.as_ref().unwrap_or(req);
        // A folder spelled another way than the paths here begin could hold
        // any of them, so only one spelled the same narrows them down.
        let scope = req
            .scope
            .as_deref()
            .filter(|scope| log.bases.iter().any(|base| scope.starts_with(base)));
        let may_list = |path: &Path, lower: &str| {
            let bare = plain(lower);
            let has = |word: &String| is_subsequence(word, looked_in(word, lower, bare.as_deref()));
            scope.is_none_or(|scope| path.starts_with(scope) && path != scope)
                && (req.kind == KindFilter::Folder || req.kind.accepts(path))
                && words.iter().all(has)
        };
        let mut matter = Vec::new();
        for (_, change) in log
            .files
            .iter()
            .filter(|(number, _)| numbers.contains(number))
        {
            let now = change.now.as_ref();
            if let Some(was) = &change.was {
                let left = |folder: &Path| now.is_none_or(|(now, _)| !now.starts_with(folder));
                let mut folders = was.ancestors().skip(1);
                if lists(was) || folders.any(|folder| left(folder) && lists(folder)) {
                    matter.push(was.clone());
                }
            }
            if let Some((now, lower)) = now
                && may_list(now, lower)
                && !lists(now)
            {
                matter.push(now.clone());
            }
        }
        Some(matter)
    }

    /// Count a file as its index's watcher reports one that is gone from
    /// `was`, new at `now`, or renamed from the one to the other, and one
    /// that is where it was as written to (tests).
    #[doc(hidden)]
    pub fn report_change_for_test(&self, was: Option<&Path>, now: Option<&Path>) {
        let path = now.or(was).expect("a path");
        let indexes = self.read_indexes();
        // A watcher's paths begin the way fff-search spells the folder, and
        // the file may be given that way or the way the location is.
        let (root, base) = indexes
            .roots
            .iter()
            .find_map(|root| {
                let guard = root.picker.read().ok()?;
                let base = guard.as_ref()?.base_path().to_path_buf();
                let here = path.starts_with(&root.path) || path.starts_with(&base);
                here.then_some((root, base))
            })
            .expect("a file in a search location");
        let spelled = |path: &Path| root.in_base(path, &base);
        let event = WatchEvent {
            path: spelled(path),
            kind: match (was, now) {
                (Some(was), Some(now)) if was == now => WatchEventKind::Modified,
                (Some(_), Some(_)) => WatchEventKind::Renamed,
                (None, _) => WatchEventKind::Created,
                (Some(_), None) => WatchEventKind::Removed,
            },
            from: was
                .filter(|was| now.is_some_and(|now| now != *was))
                .map(spelled),
        };
        self.changes.reports(base.clone());
        self.changes.note(&base, &[event]);
    }

    /// `scope` as the indexes have the folder, when that isn't how it is
    /// spelled (see [`index_spelling`]); `None` when it needs no change.
    /// The answer is kept for [`Self::changes_for`], which is asked about
    /// the search afterwards, by a window that can't wait for a disk.
    fn root_spelling(&self, scope: &Path) -> Option<PathBuf> {
        // Asked before the indexes are locked: a disk can be slow to answer.
        let real = std::fs::canonicalize(scope).ok();
        let follows_links = self.search_settings().follow_symlinks;
        let spelled = real.and_then(|real| {
            index_spelling(scope, real, &self.read_indexes().roots, follows_links)
        });
        self.changes.searched_as(scope, spelled.as_deref());
        spelled
    }

    /// Indexes covering `scope`: the roots containing it, or a temporary
    /// index of the folder itself when no root does.
    fn indexes_for(&self, scope: Option<&Path>) -> Vec<RootIndex> {
        let Some(scope) = scope else {
            return self.read_indexes().roots.clone();
        };
        {
            let indexes = self.read_indexes();
            let covering: Vec<RootIndex> = indexes
                .roots
                .iter()
                .filter(|r| scope.starts_with(&r.path))
                .cloned()
                .collect();
            if !covering.is_empty() {
                return covering;
            }
            if let Some(index) = indexes.adhoc.iter().find(|r| r.path == scope) {
                return vec![index.clone()];
            }
        }
        // A folder outside every root is nobody's search location, so it has
        // no rules of its own.
        let none = IndexRules::default();
        match RootIndex::start(
            scope,
            none,
            &self.frecency,
            self.watch,
            &self.search_settings(),
        ) {
            Ok(index) => {
                let mut indexes = self.indexes.write().unwrap_or_else(|e| e.into_inner());
                indexes.adhoc.retain(|r| r.path != scope);
                indexes.adhoc.insert(0, index.clone());
                indexes.adhoc.truncate(MAX_ADHOC);
                vec![index]
            }
            Err(err) => {
                log::warn!("{err}");
                Vec::new()
            }
        }
    }

    pub fn search(&self, req: &SearchRequest) -> SearchResponse {
        let as_indexed = req.scope.as_deref().and_then(|s| self.root_spelling(s));
        let as_indexed = as_indexed.map(|scope| SearchRequest {
            scope: Some(scope),
            ..req.clone()
        });
        let req = as_indexed.as_ref().unwrap_or(req);
        let started = Instant::now();
        let limit = if req.limit == 0 { 500 } else { req.limit };
        // A sort starts from the list the search makes without it. That is
        // the answer unless a sort would choose its items: a list the limit
        // didn't cut holds every match in any order, and one that holds a
        // match the sort would set aside stays the best matches.
        let sort = req.sort.filter(|order| order.key != SortKey::Relevance);
        let unsorted = sort.map(|_| {
            self.search(&SearchRequest {
                sort: None,
                full_metadata: false,
                last_opened: false,
                ..req.clone()
            })
        });
        let unsorted = match unsorted {
            Some(found) if !found.sort_chooses => return finish(found, req, started),
            cut => cut,
        };
        let indexes = self.indexes_for(req.scope.as_deref());
        let indexing = indexes.iter().any(|r| r.scanning());
        let settings = self.search_settings();
        let case = settings.case;
        // fff-search reads a quoted phrase as plain fuzzy words, which find
        // every name that has it; the names are checked for it below.
        let (query, exact) = split_quoted(&req.query);
        // The searches `search_root` makes with folders in the results. In
        // them a folder token that is the whole search is a word too.
        let folders =
            req.kind == KindFilter::Folder || (req.kind == KindFilter::Any && !req.files_only);
        // What fff-search is given of the search in one spelling.
        let given = |spelling: &str| {
            let typed = fold_glob_case(spelling, case);
            // Words reach fff-search in lowercase, so a capital in one
            // doesn't narrow the search.
            let lowered = fold_word_case(&typed, folders && !folder_tokens_filter(&typed));
            // A capital is a preference instead, and only fff-search can
            // rank by it: given `TEC` as typed, it scores
            // `TaxExemptionController.java` for its three capitals, and
            // given `tec` it sees a t, an e and a c like any other. So a
            // search with such a word is made as typed as well, and each
            // result keeps the higher of its two scores.
            let as_typed = words_as_typed(&lowered, &typed);
            let as_typed = (as_typed != lowered).then_some(as_typed);
            (lowered, as_typed)
        };
        let spelled = spellings(&query);
        let (lowered, as_typed) = given(&spelled[0]);
        let req = &SearchRequest {
            query: lowered,
            ..req.clone()
        };
        let as_typed = as_typed.map(|query| SearchRequest {
            query,
            ..req.clone()
        });
        let as_typed = as_typed.as_ref();
        // fff-search compares a search with the names byte for byte, and a
        // letter with an accent is one character in some names and two in
        // others. So a search that has such a letter is made in each of its
        // spellings too, and the results are merged in the same way. A
        // search for one letter isn't: `search_root` looks through the names
        // for it, in any spelling.
        let respelled: Vec<SearchRequest> = spelled[1..]
            .iter()
            .filter(|spelling| !one_letter(spelling))
            .flat_map(|spelling| {
                let (lowered, as_typed) = given(spelling);
                [Some(lowered), as_typed]
            })
            .flatten()
            .map(|query| SearchRequest {
                query,
                ..req.clone()
            })
            .collect();
        let respelled = &respelled;
        let wide = !exact.is_empty();
        // A sort that chooses a cut list's items chooses among every match,
        // so it is given as many as the phrases are checked in.
        let many = wide || sort.is_some();

        let parts: Vec<RootPart> = std::thread::scope(|s| {
            let handles: Vec<_> = indexes
                .iter()
                .map(|root| {
                    s.spawn(move || {
                        let mut part = self.search_root(root, req, limit, many);
                        for other in as_typed.into_iter().chain(respelled) {
                            let ranked = self.search_root(root, other, limit, many);
                            keep_higher(&mut part.hits, ranked.hits);
                        }
                        part
                    })
                })
                .collect();
            handles.into_iter().filter_map(|h| h.join().ok()).collect()
        });

        let mut total_matched = 0;
        let mut total_indexed = 0;
        let mut loose = false;
        let mut raw = Vec::new();
        for part in parts {
            total_matched += part.total_matched;
            total_indexed += part.total_indexed;
            loose |= part.loose;
            raw.extend(part.hits);
        }
        let words: Vec<String> = fuzzy_text(&req.query)
            .split_whitespace()
            .map(as_compared)
            .collect();
        let checked = checked_words(&words);
        if wants_apps(req, &words) {
            let mut apps = app_hits(self.app_list().entries(), &checked);
            // fff-search isn't asked about apps, so they get here what the
            // search as typed gives a name that fits its capitals. Without
            // it, `Safari` lists a file named `Safari.txt` ahead of the app.
            if let Some(as_typed) = as_typed {
                for app in &mut apps {
                    app.score += case_fit(&display_name(&app.path), &as_typed.query);
                }
            }
            total_matched += apps.len();
            raw.extend(apps);
        }
        if wide {
            raw.retain(|hit| {
                let name = display_name(&hit.path);
                exact
                    .iter()
                    .all(|phrase| contains_phrase(&name, phrase, case))
            });
            total_matched = raw.len();
        }
        // Typo-tolerant matches are a fallback, word by word: a result has
        // to have each word's letters in order (fzf-style), and only for a
        // word that may be misspelled will a near miss of it do instead.
        // With typos turned off, no word may be. fff-search lets a word go
        // without two of its letters or more and have the rest anywhere
        // along the path, so to it `debug-test.log` matches `bduget` as well
        // as `budget.txt` does.
        let misspelled = if settings.typos {
            may_be_misspelled(&checked, &raw)
        } else {
            Vec::new()
        };
        if !words.is_empty() {
            raw.retain(|hit| {
                checked.iter().all(|w| {
                    let text = hit.looked_in(w);
                    is_subsequence(w, text)
                        || misspelled.contains(&w) && near_miss(w, text, typo_budget(w))
                })
            });
        }
        for hit in &mut raw {
            hit.score = rerank(hit, &words, &misspelled);
        }
        raw.sort_by(by_rank);
        let mut seen = HashSet::new();
        raw.retain(|h| seen.insert(h.path.clone()));

        let needle = fuzzy_text(&req.query);
        let (hits, truncated) = match sort.zip(unsorted) {
            Some((order, unsorted)) => {
                match cut_in_order(raw, order, limit, &words, &needle, req.show_hidden) {
                    Some(chosen) => chosen,
                    // Among every match, the sort had nothing to choose.
                    None => {
                        let found = SearchResponse {
                            sort_chooses: false,
                            ..unsorted
                        };
                        return finish(found, req, started);
                    }
                }
            }
            None => cut_to_limit(raw, limit, &needle, req.show_hidden),
        };
        let found = SearchResponse {
            sort_chooses: truncated && sort_can_choose(&hits, &words, loose),
            hits,
            total_matched,
            total_indexed,
            elapsed: started.elapsed(),
            indexing,
            truncated,
        };
        finish(found, req, started)
    }

    /// Search one root. `wide` fetches as many candidates as a one-letter
    /// search does, for a filter or a sort the results go through afterwards.
    fn search_root(
        &self,
        root: &RootIndex,
        req: &SearchRequest,
        limit: usize,
        wide: bool,
    ) -> RootPart {
        let mut part = RootPart::default();
        let Ok(guard) = root.read() else {
            return part;
        };
        let Some(picker) = guard.as_ref() else {
            return part;
        };
        let base = picker.base_path().to_path_buf();
        part.total_indexed = picker.live_file_count();
        let scope = req.scope.as_deref().map(|s| root.in_base(s, &base));

        // A glob narrows the search inside fff; the prefix check below is exact.
        let scope_glob = scope
            .as_deref()
            .filter(|s| *s != base.as_path())
            .and_then(|s| s.strip_prefix(&base).ok())
            .map(folder_glob);
        // It goes beside the filters fff reads out of the search, not into
        // the search's text: there a space in the folder's name would end
        // it, and a `!` at its start would make it an exclusion.
        let scope_filter = scope_glob.as_deref().map(Constraint::Glob);

        let user = req.query.trim();
        let single_char = one_letter(user);
        let mut query = if single_char {
            String::new()
        } else {
            user.to_string()
        };
        query.push_str(&kind_tokens(req.kind, user));
        let mut query = query.trim().to_string();
        // In mixed search a query ending in `/` means "folders only"; keep that
        // for a lone folder token but not for "main src/"-style path filters,
        // which go before the tokens that don't end in `/`.
        if req.kind == KindFilter::Any && query.ends_with('/') {
            let mut tokens: Vec<&str> = query.split_whitespace().collect();
            tokens.sort_by_key(|token| !token.ends_with('/'));
            query = tokens.join(" ");
        }

        // fff ignores one-character words, so over-fetch and filter by name.
        // Over-fetch so the re-rank and package filter have candidates to work with.
        let fetch = if wide || single_char {
            limit.max(20_000)
        } else {
            (limit * 4).max(2_000)
        };
        // The hits that score the same as the last one fetched are kept with
        // it, so fff-search is asked for more, to show where they end.
        let asked = fetch.saturating_add(TIES_AHEAD);
        let qt_guard = self.queries.read().ok();
        let qt = qt_guard.as_ref().and_then(|g| g.as_ref());
        let options = FuzzySearchOptions {
            max_threads: self.search_settings().threads,
            project_path: Some(&base),
            pagination: PaginationArgs {
                offset: 0,
                limit: asked,
            },
            ..Default::default()
        };

        let in_scope = |path: &Path| {
            let scoped = match &scope {
                Some(scope) => path.starts_with(scope) && path != scope,
                None => true,
            };
            scoped && !inside_package(path, scope.as_deref())
        };
        let letter = as_compared(&fuzzy_text(user));
        let name_ok = |name: &str| {
            if !single_char {
                return true;
            }
            let lower = name.to_lowercase();
            // Most names that have the letter have it as it was typed.
            if lower.contains(&letter) {
                return true;
            }
            let name = composed(&lower);
            let bare = plain(&name);
            looked_in(&letter, &name, bare.as_deref()).contains(&letter)
        };

        let folder_filters = folder_tokens_filter(user);
        let scale;
        if req.kind == KindFilter::Folder {
            let config = WithFolders {
                only: true,
                folder_filters,
            };
            let mut parsed = QueryParser::new(config).parse(&query);
            part.loose = loose_text(&parsed.fuzzy_query, user);
            scale = score_scale(&parsed.fuzzy_query);
            parsed.constraints.extend(scope_filter);
            let result = picker.fuzzy_search_directories(&parsed, options);
            part.total_matched = result.total_matched;
            let kept = through_ties(&result.scores, fetch, result.total_matched);
            for (item, score) in result.items.iter().zip(&result.scores).take(kept) {
                let rel = item.relative_path(picker);
                if rel.is_empty() {
                    continue;
                }
                let path = join_rel(&base, &rel);
                let name = display_name(&path);
                if in_scope(&path) && name_ok(&name) {
                    part.hits.push(RawHit::dir(path, score.total));
                }
            }
        } else if req.kind == KindFilter::Any && !req.files_only {
            let config = WithFolders {
                only: false,
                folder_filters,
            };
            let mut parsed = QueryParser::new(config).parse(&query);
            part.loose = loose_text(&parsed.fuzzy_query, user);
            scale = score_scale(&parsed.fuzzy_query);
            parsed.constraints.extend(scope_filter);
            let folders = picker.fuzzy_search_directories(&parsed, options);
            // As in fff-search's own search of both, one that ends in a
            // slash is for folders alone.
            let files = if parsed.raw_query.ends_with(['/', std::path::MAIN_SEPARATOR]) {
                SearchResult::default()
            } else {
                picker.fuzzy_search(&parsed, qt, options)
            };
            part.total_matched = files.total_matched + folders.total_matched;
            let (items, scores) = best_of_both(
                files
                    .items
                    .into_iter()
                    .map(MixedItemRef::File)
                    .zip(files.scores),
                folders
                    .items
                    .into_iter()
                    .map(MixedItemRef::Dir)
                    .zip(folders.scores),
                asked,
            );
            let kept = through_ties(&scores, fetch, part.total_matched);
            for (item, score) in items.iter().zip(&scores).take(kept) {
                let hit = match item {
                    MixedItemRef::File(f) => {
                        let path = join_rel(&base, &f.relative_path(picker));
                        RawHit::file(
                            path,
                            f.size,
                            f.modified,
                            fff_search::git::format_git_status_opt(f.git_status),
                            score.total,
                        )
                    }
                    MixedItemRef::Dir(d) => {
                        let rel = d.relative_path(picker);
                        if rel.is_empty() {
                            continue;
                        }
                        RawHit::dir(join_rel(&base, &rel), score.total)
                    }
                };
                if in_scope(&hit.path) && name_ok(&display_name(&hit.path)) {
                    part.hits.push(hit);
                }
            }
        } else {
            let mut parsed = QueryParser::default().parse(&query);
            part.loose = loose_text(&parsed.fuzzy_query, user);
            scale = score_scale(&parsed.fuzzy_query);
            parsed.constraints.extend(scope_filter);
            let result = picker.fuzzy_search(&parsed, qt, options);
            part.total_matched = result.total_matched;
            let kept = through_ties(&result.scores, fetch, result.total_matched);
            for (item, score) in result.items.iter().zip(&result.scores).take(kept) {
                let path = join_rel(&base, &item.relative_path(picker));
                if in_scope(&path) && req.kind.accepts(&path) && name_ok(&display_name(&path)) {
                    part.hits.push(RawHit::file(
                        path,
                        item.size,
                        item.modified,
                        fff_search::git::format_git_status_opt(item.git_status),
                        score.total,
                    ));
                }
            }
        }
        // Each hit's path from the searched folder down, which is where
        // `search` looks for the words, and its score as the search scores
        // in the one spelling ([`score_scale`]), so that `search` can set it
        // beside the scores of the same search spelled another way.
        let searched = scope.as_deref().unwrap_or(&base);
        for hit in &mut part.hits {
            let inside = hit.path.strip_prefix(searched).unwrap_or(&hit.path);
            hit.rel = as_compared(&inside.to_string_lossy());
            hit.bare = plain(&hit.rel);
            if let Some((whole, spelled)) = scale {
                hit.score = (i64::from(hit.score) * whole / spelled) as i32;
            }
        }
        part
    }

    /// Absolute paths of indexed files matching `pattern` (a glob over the
    /// path inside each root, like `**/*.app/Contents/Info.plist`), across
    /// every root. Nothing is re-ranked or hidden, package contents included.
    pub fn glob(&self, pattern: &str, limit: usize) -> Vec<PathBuf> {
        let mut found = Vec::new();
        for root in &self.read_indexes().roots {
            let Ok(guard) = root.read() else {
                continue;
            };
            let Some(picker) = guard.as_ref() else {
                continue;
            };
            let base = picker.base_path().to_path_buf();
            let result = picker.glob(
                pattern,
                FuzzySearchOptions {
                    project_path: Some(&base),
                    pagination: PaginationArgs { offset: 0, limit },
                    ..Default::default()
                },
            );
            found.extend(
                result
                    .items
                    .iter()
                    .map(|item| join_rel(&base, &item.relative_path(picker))),
            );
        }
        found.sort();
        found.dedup();
        found.truncate(limit);
        found
    }

    /// Files modified in the last 30 days across the roots, newest first,
    /// skipping hidden paths, `Library` folders, and package contents.
    pub fn recents(&self, limit: usize) -> Vec<FileEntry> {
        const WINDOW: Duration = Duration::from_secs(30 * 24 * 60 * 60);
        let cutoff = SystemTime::now()
            .checked_sub(WINDOW)
            .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs());
        let mut found: Vec<(u64, PathBuf, u64)> = Vec::new();
        for root in &self.read_indexes().roots {
            let Ok(guard) = root.read() else {
                continue;
            };
            let Some(picker) = guard.as_ref() else {
                continue;
            };
            let base = picker.base_path().to_path_buf();
            let query = QueryParser::default().parse("");
            // An empty query ranks by frecency, then by newest modification.
            let result = picker.fuzzy_search(
                &query,
                None,
                FuzzySearchOptions {
                    pagination: PaginationArgs {
                        offset: 0,
                        limit: (limit * 4).max(4_000),
                    },
                    ..Default::default()
                },
            );
            for item in result.items {
                if item.modified < cutoff {
                    continue;
                }
                let rel = item.relative_path(picker);
                if rel.split('/').any(recents_skips) {
                    continue;
                }
                let path = join_rel(&base, &rel);
                if !inside_package(&path, None) {
                    found.push((item.modified, path, item.size));
                }
            }
        }
        found.sort_by_key(|f| std::cmp::Reverse(f.0));
        found.truncate(limit);
        found
            .into_iter()
            .filter_map(|(modified, path, size)| {
                RawHit::file(path, size, modified, None, 0)
                    .into_hit("", false)
                    .map(|hit| hit.entry)
            })
            .collect()
    }

    /// Content search across the indexes covering `scope`.
    pub fn grep(&self, req: &GrepRequest) -> GrepResponse {
        self.grep_cancellable(req, None)
    }

    /// [`Self::grep`] for a caller that may stop waiting for the answer.
    /// Once `abort` is set, fff-search notices within a few files and stops
    /// reading, the roots not yet reached are left out, and what was found
    /// so far comes back.
    pub fn grep_cancellable(
        &self,
        req: &GrepRequest,
        abort: Option<&Arc<AtomicBool>>,
    ) -> GrepResponse {
        let as_indexed = req.scope.as_deref().and_then(|s| self.root_spelling(s));
        let as_indexed = as_indexed.map(|scope| GrepRequest {
            scope: Some(scope),
            ..req.clone()
        });
        let req = as_indexed.as_ref().unwrap_or(req);
        let settings = self.search_settings();
        let started = Instant::now();
        let limit = if req.limit == 0 { 200 } else { req.limit };
        let indexes = self.indexes_for(req.scope.as_deref());
        let mut response = GrepResponse {
            indexing: indexes.iter().any(|r| r.scanning()),
            ..Default::default()
        };
        let mut patterns: Vec<String> = req
            .patterns
            .iter()
            .filter(|p| !p.trim().is_empty())
            .cloned()
            .collect();
        if patterns.is_empty() {
            return response;
        }
        // fff matches several patterns as literal text; several regexes
        // mean "any of these", so join them into one.
        if req.mode == GrepModeKind::Regex && patterns.len() > 1 {
            let joined = patterns
                .iter()
                .map(|p| format!("(?:{p})"))
                .collect::<Vec<_>>()
                .join("|");
            patterns = vec![joined];
        }
        let patterns: Vec<&str> = patterns.iter().map(String::as_str).collect();
        for (ix, root) in indexes.iter().enumerate() {
            let Ok(guard) = root.read() else {
                continue;
            };
            let Some(picker) = guard.as_ref() else {
                continue;
            };
            // The time limit is for the whole search. fff-search counts from
            // zero each time it is called, so a root gets what the roots
            // before it left, and none is searched once the time is up.
            let Some(mut budget_ms) = root_budget_ms(settings.time_limit_secs, started.elapsed())
            else {
                response.stopped = true;
                break;
            };
            let mut root_started = Instant::now();
            let base = picker.base_path().to_path_buf();
            let scope = req.scope.as_deref().map(|s| root.in_base(s, &base));
            // A scope inside this root narrows the search with a glob.
            let scope_glob = scope
                .as_deref()
                .filter(|s| *s != base.as_path())
                .and_then(|s| s.strip_prefix(&base).ok())
                .map(folder_glob);
            let mut options = GrepSearchOptions {
                mode: match req.mode {
                    GrepModeKind::Plain => GrepMode::PlainText,
                    GrepModeKind::Regex => GrepMode::Regex,
                    GrepModeKind::Fuzzy => GrepMode::Fuzzy,
                },
                page_limit: limit,
                max_matches_per_file: if req.per_file == 0 {
                    limit
                } else {
                    req.per_file
                },
                max_file_size: settings.max_file_size_mb.max(1) * 1024 * 1024,
                casing: Some(match settings.case {
                    SearchCase::Smart => Casing::Smart,
                    SearchCase::Sensitive => Casing::Sensitive,
                    SearchCase::Insensitive => Casing::Insensitive,
                }),
                time_budget_ms: budget_ms,
                // fff-search otherwise waits for a first match before
                // counting, so a search that finds nothing ran to the end.
                enforce_time_budget: true,
                trim_whitespace: req.trim,
                before_context: req.before,
                after_context: req.after,
                abort_signal: abort.cloned(),
                ..Default::default()
            };
            let parser = QueryParser::new(GrepConfig);
            let result = match (patterns.as_slice(), scope_glob.as_deref()) {
                ([only], None) => picker.grep(&parser.parse(only), &options),
                ([only], Some(glob)) => {
                    let mut query = parser.parse(only);
                    let filtered = !query.constraints.is_empty();
                    // The glob goes beside the filters read out of the
                    // pattern, not into its text: there a space in the
                    // folder's name would end it, and a `!` at its start
                    // would make it an exclusion.
                    query.constraints.push(Constraint::Glob(glob));
                    // fff-search reads two things from `raw_query`, and
                    // here it is left with neither. One is the text to look
                    // for when the pattern is filters and nothing else,
                    // which is given as that text instead. The other is
                    // what it looks for when a search with a filter in it
                    // has found nothing, taking the filter for text after
                    // all: it then looks in every file of the root, outside
                    // the folder too, with a time limit of its own. That
                    // second search is made below, in the folder and in the
                    // time that is left.
                    let text = only.trim();
                    if query.fuzzy_query == FuzzyQuery::Empty {
                        query.fuzzy_query = FuzzyQuery::Text(text);
                    }
                    query.raw_query = "";
                    let found = picker.grep(&query, &options);
                    let nothing = found.matches.is_empty() && found.next_file_offset == 0;
                    let told_to_stop = abort.is_some_and(|flag| flag.load(Ordering::Relaxed));
                    if !filtered || !nothing || told_to_stop {
                        found
                    } else if let Some(left) =
                        root_budget_ms(settings.time_limit_secs, started.elapsed())
                    {
                        // The time limit is judged below by the search
                        // whose answer is kept.
                        budget_ms = left;
                        root_started = Instant::now();
                        options.time_budget_ms = left;
                        query.constraints = vec![Constraint::Glob(glob)];
                        query.fuzzy_query = FuzzyQuery::Text(text);
                        picker.grep(&query, &options)
                    } else {
                        // The time was up before it could be made.
                        response.stopped = true;
                        found
                    }
                }
                (several, glob) => {
                    // Each pattern may carry file constraints; the rest is text.
                    let mut constraints = Vec::new();
                    let mut texts: Vec<String> = Vec::new();
                    for pattern in several {
                        let query = parser.parse(pattern);
                        let text = query.grep_text();
                        constraints.extend(query.constraints);
                        if !text.is_empty() {
                            texts.push(text);
                        }
                    }
                    constraints.extend(glob.map(Constraint::Glob));
                    let refs: Vec<&str> = texts.iter().map(String::as_str).collect();
                    picker.multi_grep(&refs, &constraints, &options)
                }
            };
            // An abort has cut this root short, which isn't the time limit's
            // doing, and the roots after it aren't searched.
            let aborted = abort.is_some_and(|flag| flag.load(Ordering::Relaxed));
            let out_of_time = !aborted
                && budget_ms > 0
                && root_started.elapsed() >= Duration::from_millis(budget_ms);
            match page_end(
                result.matches.len(),
                limit,
                result.next_file_offset,
                out_of_time,
            ) {
                PageEnd::Complete => {}
                PageEnd::Full => response.more = true,
                PageEnd::Stopped => response.stopped = true,
            }
            response.files_with_matches += result.files_with_matches;
            response.files_searched += result.total_files_searched;
            for (n, m) in result.matches.iter().enumerate() {
                let Some(file) = result.files.get(m.file_index) else {
                    continue;
                };
                let path = join_rel(&base, &file.relative_path(picker));
                if let Some(scope) = &scope
                    && !path.starts_with(scope)
                {
                    continue;
                }
                response.hits.push(GrepHit {
                    path,
                    line: m.line_number,
                    column: m.col,
                    byte_offset: m.byte_offset,
                    text: m.line_content.clone(),
                    ranges: m
                        .match_byte_offsets
                        .iter()
                        .map(|&(a, b)| (a as usize, b as usize))
                        .collect(),
                    context_before: m.context_before.clone(),
                    context_after: m.context_after.clone(),
                });
                if response.hits.len() >= limit {
                    // The rest of this root's matches are left out.
                    response.more |= n + 1 < result.matches.len();
                    break;
                }
            }
            if response.hits.len() >= limit || aborted {
                // So is whatever the roots after it hold.
                response.more |= ix + 1 < indexes.len();
                break;
            }
        }
        response.elapsed = started.elapsed();
        response
    }

    /// Every indexed file, or folder, across the roots; with a query, the
    /// fuzzy matches in fff's own order. At most `limit` (0 for no limit).
    pub fn list(&self, dirs: bool, query: Option<&str>, limit: usize) -> Vec<IndexedItem> {
        let limit = if limit == 0 { usize::MAX } else { limit };
        let threads = self.search_settings().threads;
        // Words ignore letter case here as they do in `search`.
        let folded = query.map(|q| fold_word_case(q, dirs));
        let mut items = Vec::new();
        for root in &self.read_indexes().roots {
            if items.len() >= limit {
                break;
            }
            let Ok(guard) = root.read() else {
                continue;
            };
            let Some(picker) = guard.as_ref() else {
                continue;
            };
            let base = picker.base_path().to_path_buf();
            let left = limit - items.len();
            let item = |rel: String, is_dir: bool, size: u64, modified: u64| IndexedItem {
                path: join_rel(&base, &rel),
                root: base.clone(),
                is_dir,
                size,
                modified,
            };
            match (dirs, folded.as_deref().filter(|q| !q.is_empty())) {
                // The overflow files (added since the scan) are the end of
                // `get_files`, so they're already in it.
                (false, None) => items.extend(
                    picker
                        .get_files()
                        .iter()
                        .filter(|f| !f.is_deleted())
                        .take(left)
                        .map(|f| item(f.relative_path(picker), false, f.size, f.modified)),
                ),
                (true, None) => items.extend(
                    picker
                        .get_dirs()
                        .iter()
                        .filter(|d| !d.is_deleted())
                        .map(|d| d.relative_path(picker))
                        .filter(|rel| !rel.is_empty())
                        .take(left)
                        .map(|rel| item(rel, true, 0, 0)),
                ),
                (false, Some(q)) => {
                    let parsed = QueryParser::default().parse(q);
                    let options = FuzzySearchOptions {
                        max_threads: threads,
                        project_path: Some(&base),
                        pagination: PaginationArgs {
                            offset: 0,
                            limit: left.min(100_000),
                        },
                        ..Default::default()
                    };
                    let result = picker.fuzzy_search(&parsed, None, options);
                    items.extend(
                        result
                            .items
                            .iter()
                            .map(|f| item(f.relative_path(picker), false, f.size, f.modified)),
                    );
                }
                (true, Some(q)) => {
                    let parsed = QueryParser::new(DirSearchConfig).parse(q);
                    let options = FuzzySearchOptions {
                        max_threads: threads,
                        project_path: Some(&base),
                        pagination: PaginationArgs {
                            offset: 0,
                            limit: left.min(100_000),
                        },
                        ..Default::default()
                    };
                    let result = picker.fuzzy_search_directories(&parsed, options);
                    items.extend(
                        result
                            .items
                            .iter()
                            .map(|d| d.relative_path(picker))
                            .filter(|rel| !rel.is_empty())
                            .map(|rel| item(rel, true, 0, 0)),
                    );
                }
            }
        }
        if dirs && items.len() < limit {
            let words: Vec<String> = query
                .unwrap_or_default()
                .split_whitespace()
                .map(as_compared)
                .collect();
            let roots = self.roots();
            let list = self.app_list();
            let apps = list
                .entries()
                .iter()
                .filter(|p| !roots.iter().any(|r| p.starts_with(r)))
                .filter(|p| name_holds(p, &words))
                .map(|p| IndexedItem {
                    path: p.clone(),
                    root: list.dir_of(p).unwrap_or(p).to_path_buf(),
                    is_dir: true,
                    size: 0,
                    modified: 0,
                });
            items.extend(apps.take(limit - items.len()));
        }
        items.truncate(limit);
        items
    }

    /// Sizes of the app bundles directly in `dir`, an app folder no root
    /// covers, which the index can't add up, so the app folders show app
    /// sizes as Finder does. The bundles come from the app list, so no other
    /// folder is read. Each is walked once, bundles in parallel, and added up
    /// again only when its modification time changes.
    ///
    /// # Returns
    ///
    /// Bytes in each bundle, by path; empty for any other folder
    pub fn bundle_sizes(&self, dir: &Path) -> HashMap<PathBuf, u64> {
        if self.roots().iter().any(|r| dir.starts_with(r)) {
            return HashMap::new();
        }
        let list = self.app_list();
        let bundles: Vec<(PathBuf, Option<SystemTime>)> = list
            .apps()
            .filter(|p| p.parent() == Some(dir))
            .map(|p| {
                let time = std::fs::metadata(p).and_then(|m| m.modified()).ok();
                (p.clone(), time)
            })
            .collect();
        let mut sizes = HashMap::with_capacity(bundles.len());
        let mut todo = Vec::new();
        {
            let known = self.bundle_sizes.read().unwrap_or_else(|e| e.into_inner());
            for (path, time) in bundles {
                match known.get(&path) {
                    Some((then, bytes)) if *then == time => {
                        sizes.insert(path, *bytes);
                    }
                    _ => todo.push((path, time)),
                }
            }
        }
        let never = AtomicBool::new(false);
        let added: Vec<(PathBuf, Option<SystemTime>, u64)> = todo
            .into_par_iter()
            .map(|(path, time)| {
                let bytes = crate::info::folder_size(&path, &never).bytes;
                (path, time, bytes)
            })
            .collect();
        let mut known = self.bundle_sizes.write().unwrap_or_else(|e| e.into_inner());
        for (path, time, bytes) in added {
            sizes.insert(path.clone(), bytes);
            known.insert(path, (time, bytes));
        }
        sizes
    }

    /// Folder sizes and git statuses for the items directly in `dir`, read
    /// from the index without touching the disk: each subfolder's total is
    /// every indexed file under it, and each file's git status is what the
    /// index last saw. Folders and files the index skips aren't included.
    pub fn folder_stats(&self, dir: &Path) -> FolderStats {
        self.folder_stats_for(&[dir.to_path_buf()])
            .pop()
            .unwrap_or_default()
    }

    /// [`Self::folder_stats`] for several folders at once, in the order
    /// given, with one pass over each root's files for all of them.
    pub fn folder_stats_for(&self, dirs: &[PathBuf]) -> Vec<FolderStats> {
        let mut all = vec![FolderStats::default(); dirs.len()];
        let indexes = self.read_indexes();
        // `set_roots` leaves out roots inside others, so no file counts twice.
        for root in &indexes.roots {
            let Ok(guard) = root.read() else {
                continue;
            };
            let Some(picker) = guard.as_ref() else {
                continue;
            };
            // The overflow files (added since the scan) are the end of
            // `get_files`, so they're already in it.
            let files = || picker.get_files().iter().filter(|f| !f.is_deleted());
            let base = picker.base_path();
            let mut root_total: Option<u64> = None;
            // Each folder in this root, as the start of fff-search's relative
            // paths: `/` between names on every system, and one at the end.
            let mut wanted: Vec<(usize, String)> = Vec::new();
            for (ix, dir) in dirs.iter().enumerate() {
                // A root inside `dir` adds up as one of its subfolders.
                if let Ok(below) = root.path.strip_prefix(dir)
                    && let Some(first) = below.components().next()
                {
                    let total = *root_total.get_or_insert_with(|| files().map(|f| f.size).sum());
                    *all[ix].sizes.entry(dir.join(first)).or_default() += total;
                    continue;
                }
                if let Ok(rel) = root.in_base(dir, base).strip_prefix(base) {
                    let mut prefix = rel
                        .components()
                        .map(|c| c.as_os_str().to_string_lossy())
                        .collect::<Vec<_>>()
                        .join("/");
                    if !prefix.is_empty() {
                        prefix.push('/');
                    }
                    wanted.push((ix, prefix));
                }
            }
            if wanted.is_empty() {
                continue;
            }
            // A file can only be under a folder whose path is no longer than
            // its own folder's, which is known without reading the path.
            let shortest = wanted.iter().map(|(_, p)| p.len()).min().unwrap_or(0);
            for file in files() {
                if file.filename_offset_in_relative_path() < shortest {
                    continue;
                }
                let path = file.relative_path(picker);
                for (ix, prefix) in &wanted {
                    let Some(rest) = path.strip_prefix(prefix.as_str()) else {
                        continue;
                    };
                    let (dir, stats) = (&dirs[*ix], &mut all[*ix]);
                    match rest.split_once('/') {
                        Some((child, _)) => {
                            *stats.sizes.entry(dir.join(child)).or_default() += file.size;
                        }
                        None => {
                            if let Some(status) =
                                fff_search::git::format_git_status_opt(file.git_status)
                                    .filter(|s| *s != "clean" && *s != "unknown")
                            {
                                stats.git.insert(dir.join(rest), status.to_string());
                            }
                        }
                    }
                }
            }
        }
        all
    }

    /// Subscribe to changes under the roots. `pattern` is a glob relative to
    /// each root, an absolute path, or empty for everything. Events arrive in
    /// debounced batches until the returned [`Watch`] is dropped.
    pub fn watch(&self, pattern: &str, ignore: &[String]) -> anyhow::Result<Watch> {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut subscriptions = Vec::new();
        let mut last_error = None;
        let pattern = pattern.trim();
        for root in &self.read_indexes().roots {
            // An absolute pattern only applies to the root that holds it.
            if Path::new(pattern).is_absolute() && !Path::new(pattern).starts_with(&root.path) {
                continue;
            }
            let tx = tx.clone();
            let options = WatchOptions {
                ignore: ignore.to_vec(),
            };
            match root.picker.watch(pattern, options, move |_, events| {
                let _ = tx.send(events.to_vec());
            }) {
                Ok(id) => {
                    root.watches.fetch_add(1, Ordering::Relaxed);
                    subscriptions.push(Subscription {
                        picker: root.picker.clone(),
                        id,
                        watches: Arc::clone(&root.watches),
                    });
                }
                Err(err) => last_error = Some(err),
            }
        }
        if subscriptions.is_empty() {
            return Err(match last_error {
                Some(err) => anyhow::anyhow!("cannot watch {pattern:?}: {err}"),
                None => anyhow::anyhow!("{pattern:?} is outside every search location"),
            });
        }
        Ok(Watch {
            events: rx,
            subscriptions,
        })
    }

    /// Record that the user opened `path`, boosting it in later searches.
    pub fn track_open(&self, path: &Path, query: Option<&str>) {
        let Ok(frecency) = self.frecency.read() else {
            return;
        };
        let Some(tracker) = frecency.as_ref() else {
            return;
        };
        if let Err(err) = tracker.track_access(path) {
            log::debug!("track_access {}: {err}", path.display());
            return;
        }
        // fff-search looks a search up under the text it is given, so a
        // search is remembered under the lowercase text `search` gives it,
        // in the form that takes when folders can be in the results, as they
        // can in the window. That is a text for each spelling the search is
        // made in, and the file is found by the one that spells it as its
        // name does.
        let case = self.search_settings().case;
        let queries: Vec<String> = query.map_or_else(Vec::new, |q| {
            let (query, _) = split_quoted(q);
            let lowered = |spelling: &String| {
                let typed = fold_glob_case(spelling, case);
                fold_word_case(&typed, !folder_tokens_filter(&typed))
            };
            spellings(&query).iter().map(lowered).collect()
        });
        let roots = self.read_indexes().roots.clone();
        for root in roots.iter().filter(|r| path.starts_with(&r.path)) {
            if let Ok(mut guard) = root.write()
                && let Some(picker) = guard.as_mut()
            {
                let _ = picker.update_single_file_frecency(path, tracker);
            }
            if let Ok(mut qt) = self.queries.write()
                && let Some(qt) = qt.as_mut()
            {
                for query in queries.iter().filter(|q| !q.is_empty()) {
                    let _ = qt.track_query_completion(query, &root.path, path);
                }
            }
        }
    }

    /// Take items that left the disk out of every index now, so searches,
    /// Recents, and folder sizes stop showing them before a watcher reports
    /// the removal, or when nothing watches. An item that's back on disk by
    /// the time it gets to it, as after a quick Undo, is kept.
    ///
    /// Each folder the index holds costs a pass over its root's files (about
    /// 120 ms for 3 million files) under the index's write lock, taken once
    /// per folder so searches can run between passes; a folder it never
    /// indexed, as one in the Trash usually is, costs a lookup. While a
    /// [`Watch`] is live on a root, its folders are left to the watcher, so
    /// subscribers get `removed` for each file inside. Run it off the UI
    /// thread.
    ///
    /// What leaves an index here is counted in [`Self::changes`], so that
    /// the lists made from that index are made again in every window. A file
    /// counts as its watcher would report it, and where the index's watcher
    /// reports to the engine already, the count is left to it. A folder that
    /// went with files in it counts as a change that may be any search's
    /// business: no watcher reports files the index has let go of already,
    /// and nothing says which they were.
    ///
    /// # Arguments
    ///
    /// * `gone` - The items, spelled the way the root was given, the way
    ///   search results spell it, or through links
    ///
    /// # Returns
    ///
    /// How many files left an index
    pub fn forget(&self, gone: &Gone) -> usize {
        if gone.is_empty() {
            return 0;
        }
        let mut forgotten = 0;
        for index in &self.all_indexes() {
            // Asked before the index is locked: `follow` holds this flag's
            // lock while it waits for the index's.
            let follows = index.follows();
            let mut files = Vec::new();
            let mut folders = Vec::new();
            let base;
            {
                let Ok(mut guard) = index.write() else {
                    continue;
                };
                let Some(picker) = guard.as_mut() else {
                    continue;
                };
                base = picker.base_path().to_path_buf();
                let watcher_reports = picker.has_watcher() && index.is_watched();
                // Each item is looked at again under the lock, so one put
                // back since can't be lost, and the watcher can't add it
                // back between the look and the removal.
                for item in gone.items.iter().filter(|item| is_gone(&item.path)) {
                    for path in index.spellings(item, &base) {
                        // One lookup, which also catches a link to a folder
                        // that was indexed as a file.
                        if picker.remove_file_by_path(&path) {
                            files.push(path);
                        } else if item.is_dir
                            && !watcher_reports
                            && holds_folder(picker, &base, &path)
                        {
                            folders.push(path);
                        }
                    }
                }
            }
            let mut emptied = 0;
            for folder in &folders {
                if let Ok(mut guard) = index.write()
                    && let Some(picker) = guard.as_mut()
                    && is_gone(folder)
                {
                    emptied += picker.remove_all_files_in_dir(folder);
                }
            }
            forgotten += files.len() + emptied;
            if emptied > 0 {
                // Which files went with the folders isn't known, and any
                // search may have listed one of them.
                self.changes.rescan_own();
            } else if !follows {
                self.changes
                    .note_own(&base, WatchEventKind::Removed, &files);
            }
        }
        forgotten
    }

    /// Put items that came back on disk, as after Put Back or Undo, back into
    /// the indexes that took them out and have no watcher to see them
    /// return. Only files an index held before come back, so one it never
    /// indexed, as a hidden file, stays out. Run it off the UI thread.
    ///
    /// A folder costs a pass over its root's files, under the read lock;
    /// each file found is read again under the write lock, taken for a batch
    /// at a time so searches can run between batches. fff brings back only
    /// the folder that holds each file, so a folder holding nothing but
    /// folders, or nothing at all, stays out of folder searches until a
    /// Rescan, as it does when fff's own watcher sees it come back.
    ///
    /// What comes back is counted in [`Self::changes`], so that the lists
    /// made from the indexes are made again in every window. The files that
    /// come back into an index here count as a watcher would report them.
    /// In an index that is left to its watcher the items themselves count,
    /// as far as the watcher doesn't say so: it reports a file that returns
    /// to where the index had it as one written to, which no search is told
    /// of.
    ///
    /// # Arguments
    ///
    /// * `back` - Where the items are now, spelled any way [`Engine::forget`]
    ///   takes
    ///
    /// # Returns
    ///
    /// How many files came back into an index
    pub fn remember(&self, back: &[PathBuf]) -> usize {
        /// Files read again per hold of the write lock.
        const BATCH: usize = 256;
        if back.is_empty() {
            return 0;
        }
        let items: Vec<Noted> = back
            .iter()
            .map(|path| Noted::new(path.clone(), path.is_dir()))
            .collect();
        let mut remembered = 0;
        for index in &self.all_indexes() {
            let (base, found) = {
                let Ok(guard) = index.read() else {
                    continue;
                };
                let Some(picker) = guard.as_ref() else {
                    continue;
                };
                let found = (!picker.has_watcher()).then(|| forgotten_files(index, picker, &items));
                (picker.base_path().to_path_buf(), found)
            };
            let Some(found) = found else {
                self.count_returned(index, &base, &items);
                continue;
            };
            let mut returned = Vec::new();
            for batch in found.chunks(BATCH) {
                let Ok(mut guard) = index.write() else {
                    break;
                };
                let Some(picker) = guard.as_mut() else {
                    break;
                };
                returned.extend(
                    batch
                        .iter()
                        .filter(|path| picker.handle_create_or_modify(path).is_some()),
                );
            }
            remembered += returned.len();
            self.changes
                .note_own(&base, WatchEventKind::Created, &returned);
        }
        remembered
    }

    /// Count items that are back on disk for an index whose watcher takes
    /// them in. A file counts as one that came, whether or not the watcher
    /// reports to the engine, since it would report the file as written to.
    /// A watcher reports the files of a folder that came as new ones, so a
    /// folder is counted only where the watcher doesn't report to the
    /// engine, and then as a change that may be any search's business:
    /// nothing says which files it brings back.
    ///
    /// # Arguments
    ///
    /// * `index` - The index
    /// * `base` - Its base path
    /// * `items` - The items that came back, in this index or not
    fn count_returned(&self, index: &RootIndex, base: &Path, items: &[Noted]) {
        let mut files = Vec::new();
        let mut folder = false;
        for item in items.iter().filter(|item| !is_gone(&item.path)) {
            let here = index.spellings(item, base);
            match item.is_dir {
                true => folder |= !here.is_empty(),
                false => files.extend(here),
            }
        }
        if folder && !index.follows() {
            self.changes.rescan_own();
        } else {
            self.changes.note_own(base, WatchEventKind::Created, &files);
        }
    }

    /// Every index, roots and temporary ones, cloned so no picker lock is
    /// waited on while holding the list's.
    fn all_indexes(&self) -> Vec<RootIndex> {
        let indexes = self.read_indexes();
        indexes
            .roots
            .iter()
            .chain(&indexes.adhoc)
            .cloned()
            .collect()
    }

    fn read_indexes(&self) -> std::sync::RwLockReadGuard<'_, Indexes> {
        self.indexes.read().unwrap_or_else(|e| e.into_inner())
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        let indexes = self.indexes.get_mut().unwrap_or_else(|e| e.into_inner());
        for root in indexes.roots.iter().chain(indexes.adhoc.iter()) {
            root.picker.cancel();
        }
    }
}

#[derive(Default)]
struct RootPart {
    hits: Vec<RawHit>,
    total_matched: usize,
    total_indexed: usize,
    /// fff-search matched text loosely that isn't one of the search's
    /// words: see [`loose_text`].
    loose: bool,
}

struct RawHit {
    path: PathBuf,
    /// Its path inside the folder that was searched, or an app's name alone,
    /// in lowercase and spelled one way ([`as_compared`]), which is where a
    /// search's words are looked for. Nothing above the search location is in
    /// it, because fff-search matches nothing there: letters found in
    /// `/Users/alice` would pass a near miss off as a match. Empty when no
    /// search made the hit.
    rel: String,
    /// `rel` without its accents, when it has any ([`plain`]).
    bare: Option<String>,
    is_dir: bool,
    size: u64,
    modified: u64,
    git_status: Option<&'static str>,
    score: i32,
}

impl RawHit {
    fn file(
        path: PathBuf,
        size: u64,
        modified: u64,
        git_status: Option<&'static str>,
        score: i32,
    ) -> RawHit {
        RawHit {
            path,
            rel: String::new(),
            bare: None,
            is_dir: false,
            size,
            modified,
            git_status,
            score,
        }
    }

    fn dir(path: PathBuf, score: i32) -> RawHit {
        RawHit {
            path,
            rel: String::new(),
            bare: None,
            is_dir: true,
            size: 0,
            modified: 0,
            git_status: None,
            score,
        }
    }

    /// Where `word`, a word of the search, is looked for in the hit's path
    /// (see [`looked_in`]).
    fn looked_in(&self, word: &str) -> &str {
        looked_in(word, &self.rel, self.bare.as_deref())
    }

    /// The hit's name as a search compares it ([`as_compared`]). `rel` ends
    /// with it, spelled that way already, which saves spelling the name of
    /// every hit a search ranks a second time.
    fn name(&self) -> Cow<'_, str> {
        match Path::new(&self.rel)
            .file_name()
            .and_then(|name| name.to_str())
        {
            Some(name) => Cow::Borrowed(name),
            None => Cow::Owned(as_compared(&display_name(&self.path))),
        }
    }

    /// When the index says a file last changed.
    fn modified_time(&self) -> Option<SystemTime> {
        (self.modified > 0).then(|| SystemTime::UNIX_EPOCH + Duration::from_secs(self.modified))
    }

    fn into_hit(self, needle: &str, show_hidden: bool) -> Option<SearchHit> {
        let entry = if self.is_dir {
            // Directory rows carry no metadata in the index.
            FileEntry::from_path(&self.path)?
        } else {
            let name = display_name(&self.path);
            FileEntry {
                kind: kind::classify(&self.path, false),
                hidden: name.starts_with('.'),
                name,
                is_dir: false,
                size: Some(self.size),
                modified: self.modified_time(),
                is_symlink: false,
                created: None,
                mode: None,
                last_opened: None,
                readonly: false,
                path: self.path,
            }
        };
        if entry.hidden && !show_hidden {
            return None;
        }
        Some(SearchHit {
            highlights: highlight(&entry.name, needle),
            entry,
            score: self.score,
            git_status: self
                .git_status
                .filter(|s| *s != "clean" && *s != "unknown")
                .map(str::to_owned),
        })
    }
}

/// The first `limit` of a search's hits that can be shown, and whether that
/// left any out. A hit that can't be shown takes no place among them: a
/// hidden file while hidden files are off, or a folder that is gone. Were
/// the list cut before those are known, it would come out short of `limit`
/// with items left over that should have been in it.
///
/// # Arguments
///
/// * `raw` - The hits, in the order they're listed in
/// * `limit` - The most to return
/// * `needle` - The search's fuzzy words, for the highlights
/// * `show_hidden` - Whether hidden files are shown
///
/// # Returns
///
/// The hits to show, and whether more could have been
fn cut_to_limit(
    raw: Vec<RawHit>,
    limit: usize,
    needle: &str,
    show_hidden: bool,
) -> (Vec<SearchHit>, bool) {
    let mut shown = raw
        .into_iter()
        .filter_map(|hit| hit.into_hit(needle, show_hidden));
    let hits: Vec<SearchHit> = shown.by_ref().take(limit).collect();
    let truncated = shown.next().is_some();
    (hits, truncated)
}

/// Finish a search's answer, once its hits are no more than the limit: read
/// from the disk what the request asks to have of each, and time the search
/// to here.
///
/// # Arguments
///
/// * `found` - The answer, with the hits the search lists
/// * `req` - What was asked for
/// * `started` - When the search began
fn finish(mut found: SearchResponse, req: &SearchRequest, started: Instant) -> SearchResponse {
    let by = |key: SortKey| req.sort.is_some_and(|order| order.key == key);
    let metadata = req.full_metadata || by(SortKey::Created);
    let last_opened = req.last_opened || by(SortKey::LastOpened);
    for hit in &mut found.hits {
        // A folder's entry was read from the disk already.
        if metadata && !hit.entry.is_dir {
            hit.entry.read_metadata();
        }
        if last_opened {
            hit.entry.read_last_opened();
        }
    }
    found.elapsed = started.elapsed();
    found
}

/// The list a sort chooses for a search whose list the limit cut: the first
/// `limit` of the hits [`sort_before_cut`] puts in order that can be shown.
///
/// # Arguments
///
/// * `raw` - The hits, best first
/// * `order` - What to sort by, which isn't relevance
/// * `limit` - The most the search returns
/// * `words` - The search's fuzzy words, in lowercase
/// * `needle` - The search's fuzzy words, for the highlights
/// * `show_hidden` - Whether hidden files are shown
///
/// # Returns
///
/// The hits, best first like any answer, and whether the limit left any
/// out. `None` when the search lists what it lists without the sort
fn cut_in_order(
    mut raw: Vec<RawHit>,
    order: SortOrder,
    limit: usize,
    words: &[String],
    needle: &str,
    show_hidden: bool,
) -> Option<(Vec<SearchHit>, bool)> {
    let ranked = raw.len();
    if !sort_before_cut(&mut raw, order, limit, words) {
        return None;
    }
    // A sort sets matches aside: the ones without the words in their names,
    // and the ones past the most it reads from the disk.
    let set_aside = raw.len() < ranked;
    let (mut hits, truncated) = cut_to_limit(raw, limit, needle, show_hidden);
    // The hits it kept can all fit after all, as when hidden files are
    // among them. The list then has room for matches that were set aside.
    if set_aside && !truncated {
        return None;
    }
    // In the order of `by_rank`, like the hits of a search without a sort.
    // A folder's entry has the date that was read from the disk for it,
    // which the index doesn't hold and the ranking doesn't go by.
    let changed = |hit: &SearchHit| hit.entry.modified.filter(|_| !hit.entry.is_dir);
    hits.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| changed(b).cmp(&changed(a)))
            .then_with(|| by_path(&a.entry.path, &b.entry.path))
    });
    Some((hits, truncated))
}

/// Whether a sort may choose which of a search's matches its list holds,
/// going by the hits the search lists without one, where the limit has cut
/// them. [`sort_before_cut`] keeps to the names that have every word, and a
/// list with any other hit in it is left as the ranking made it. Either the
/// names with the words don't fill the list, and a sort has nothing to
/// choose, or the ranking puts something ahead of them that the sort would
/// drop: the file opened from this search before ranks first wherever the
/// words are in its path.
///
/// # Arguments
///
/// * `hits` - The hits the search lists, best first
/// * `words` - The search's fuzzy words, in lowercase
/// * `loose` - Whether fff-search matched text loosely that the words leave
///   out ([`loose_text`]). Nothing here tells its strong matches from its
///   weak ones
fn sort_can_choose(hits: &[SearchHit], words: &[String], loose: bool) -> bool {
    !loose && hits.iter().all(|hit| name_has(&hit.entry.path, words))
}

/// The most hits a sort reads from the disk to put them in order, for the
/// dates the index doesn't hold.
const SORT_READS: usize = 5_000;

/// Put a search's hits in the order of a sort before the limit cuts the
/// list, so that a sort by size lists the largest of every match and not the
/// largest of the best-ranked few.
///
/// Words match loosely: their letters can be anywhere along the path. Sorted
/// by size or date, the weakest of thousands of such matches would bury the
/// items that were meant. So a search with words is sorted among the hits
/// that have every word in their name, the ones [`rerank`] puts first, and
/// only when there are more of those than `limit`. Otherwise nothing is
/// done, and the search lists what it lists without the sort. Whether a
/// sort may choose at all is for [`sort_can_choose`] to say first, from the
/// list the search makes without it.
///
/// # Arguments
///
/// * `raw` - The hits, best first; when sorted, left with the ones the sort
///   chooses among, in its order
/// * `order` - What to sort by, which isn't relevance
/// * `limit` - The most the search returns
/// * `words` - The search's fuzzy words, in lowercase
///
/// # Returns
///
/// Whether the hits were sorted
fn sort_before_cut(
    raw: &mut Vec<RawHit>,
    order: SortOrder,
    limit: usize,
    words: &[String],
) -> bool {
    let named = |hit: &RawHit| name_has(&hit.path, words);
    if raw.iter().filter(|hit| named(hit)).count() <= limit {
        return false;
    }
    raw.retain(named);
    // A date the index doesn't hold takes a read of the hit, so only the
    // best of those hits are read, and the sort goes without the rest.
    let mut reads = limit.max(SORT_READS);
    raw.retain(|hit| {
        if !CutKey::reads_disk(hit, order.key) {
            return true;
        }
        let read = reads > 0;
        reads = reads.saturating_sub(1);
        read
    });
    let mut keyed: Vec<(CutKey, String, RawHit)> = raw
        .drain(..)
        .map(|hit| (CutKey::of(&hit, order.key), display_name(&hit.path), hit))
        .collect();
    // As `listing::compare` orders the entries the hits become. The sort is
    // stable, so hits it can't tell apart stay best first.
    keyed.sort_by(|(a, a_name, _), (b, b_name, _)| {
        let ord = a.cmp(b).then_with(|| listing::natural_cmp(a_name, b_name));
        if order.ascending { ord } else { ord.reverse() }
    });
    raw.extend(keyed.into_iter().map(|(_, _, hit)| hit));
    true
}

/// What [`sort_before_cut`] compares a hit by: what [`listing::compare`]
/// reads from the entry the hit becomes, made once for each hit.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum CutKey {
    /// Nothing but the name, which every sort ends with.
    Name,
    Date(Option<SystemTime>),
    /// A folder has no size and goes before an empty file.
    Size(u64, bool),
    Kind(String),
    Folder(Option<PathBuf>),
}

impl CutKey {
    /// Whether [`CutKey::of`] reads the disk for `hit`: for the two dates
    /// the index holds for nothing, and for when a folder last changed.
    fn reads_disk(hit: &RawHit, key: SortKey) -> bool {
        match key {
            SortKey::Created | SortKey::LastOpened => true,
            SortKey::Modified => hit.is_dir,
            SortKey::Relevance
            | SortKey::Name
            | SortKey::Size
            | SortKey::Kind
            | SortKey::Folder => false,
        }
    }

    fn of(hit: &RawHit, key: SortKey) -> CutKey {
        match key {
            SortKey::Relevance | SortKey::Name => CutKey::Name,
            // The index holds no date for a folder.
            SortKey::Modified if hit.is_dir => CutKey::Date(listing::dir_stamp(&hit.path)),
            SortKey::Modified => CutKey::Date(hit.modified_time()),
            SortKey::Size => CutKey::Size(hit.size, !hit.is_dir),
            SortKey::Kind => CutKey::Kind(kind::kind_label(&hit.path, hit.is_dir)),
            SortKey::Created => {
                let created = std::fs::metadata(&hit.path).and_then(|meta| meta.created());
                CutKey::Date(created.ok())
            }
            SortKey::LastOpened => CutKey::Date(crate::info::last_opened(&hit.path)),
            SortKey::Folder => CutKey::Folder(hit.path.parent().map(Path::to_path_buf)),
        }
    }
}

/// What is left of a content search's time limit for the root it searches
/// next, in milliseconds, the way fff-search takes it.
///
/// # Arguments
///
/// * `limit_secs` - The time limit from the settings; 0 for none
/// * `elapsed` - How long the search has run
///
/// # Returns
///
/// `Some(0)` when there is no limit, which is what 0 means to fff-search as
/// well; `None` once the limit has passed; otherwise at least 1
fn root_budget_ms(limit_secs: u64, elapsed: Duration) -> Option<u64> {
    if limit_secs == 0 {
        return Some(0);
    }
    let left = Duration::from_secs(limit_secs).saturating_sub(elapsed);
    (!left.is_zero()).then(|| u64::try_from(left.as_millis()).map_or(u64::MAX, |ms| ms.max(1)))
}

/// How fff-search's search of one root ended.
#[derive(Debug, PartialEq, Eq)]
enum PageEnd {
    /// Every file was searched.
    Complete,
    /// It had the matches it was asked for with files left to search, or it
    /// was told to stop.
    Full,
    /// The time ran out with files left to search.
    Stopped,
}

/// Tell why fff-search left files of a root unsearched. It only says that it
/// did, by naming the file the next page would start at, and it does that
/// for a full page, for the time limit and for an abort alike.
///
/// # Arguments
///
/// * `matches` - How many matches it returned
/// * `page_limit` - How many it was asked for
/// * `next_file_offset` - The file the next page starts at; 0 when every
///   file was searched
/// * `out_of_time` - Whether the root's time was up when it returned
fn page_end(
    matches: usize,
    page_limit: usize,
    next_file_offset: usize,
    out_of_time: bool,
) -> PageEnd {
    if next_file_offset == 0 {
        PageEnd::Complete
    } else if matches < page_limit && out_of_time {
        PageEnd::Stopped
    } else {
        // A full page. Or, short of one with time left, it was told to stop:
        // by the caller, or because the index is being dropped.
        PageEnd::Full
    }
}

/// Whether Recents leaves out the files with `part` in their path: a hidden
/// name, or a `Library` folder.
fn recents_skips(part: &str) -> bool {
    part.starts_with('.') || part == "Library"
}

/// Whether Recents would show `path`, a file in the index of `base`, going
/// by where the file is: nothing hidden, under a `Library`, or in a package.
fn recents_shows(base: &Path, path: &Path) -> bool {
    let rel = path.strip_prefix(base).unwrap_or(path);
    !rel.components()
        .any(|part| recents_skips(&part.as_os_str().to_string_lossy()))
        && !inside_package(path, None)
}

/// Finder treats bundles (`.app`, `.framework`, …) as single items, so their
/// contents are hidden unless the search is scoped inside one.
fn inside_package(path: &Path, scope: Option<&Path>) -> bool {
    const PACKAGES: [&str; 7] = [
        ".app",
        ".framework",
        ".bundle",
        ".xcodeproj",
        ".xcworkspace",
        ".photoslibrary",
        ".plugin",
    ];
    let Some(parent) = path.parent() else {
        return false;
    };
    parent.ancestors().any(|dir| {
        if scope.is_some_and(|s| s.starts_with(dir)) {
            return false;
        }
        dir.file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| PACKAGES.iter().any(|ext| n.ends_with(ext)))
    })
}

/// The apps and app folders in `entries` (from an [`AppList`]) whose names
/// hold every one of `words` in order: the words a search's results are
/// checked for ([`checked_words`]), so that a lone letter counts for an app
/// as it does for a file. They're scored about as fff-search scores a folder
/// by its name: 15 points a letter for a word found whole and 10 for one
/// spread out, and none for a one-letter query, which fff-search doesn't
/// score either. [`rerank`] adds the name bonuses.
/// An app is one item wherever its folder is, as in Finder, so it's spared
/// rerank's depth penalty; otherwise `/System/Applications/Utilities/
/// Terminal.app` would lose to a file in home with the same name.
fn app_hits(entries: &[PathBuf], words: &[String]) -> Vec<RawHit> {
    let one_letter = matches!(words, [word] if word.chars().count() == 1);
    entries
        .iter()
        .filter_map(|path| {
            let name = as_compared(&display_name(path));
            let bare = plain(&name);
            let has = |w: &String| is_subsequence(w, looked_in(w, &name, bare.as_deref()));
            if !words.iter().all(has) {
                return None;
            }
            let matched: i32 = if one_letter {
                0
            } else {
                words
                    .iter()
                    .map(|w| {
                        let per_letter = if name.contains(w.as_str()) { 15 } else { 10 };
                        w.chars().count() as i32 * per_letter
                    })
                    .sum()
            };
            let depth = path.components().count() as i32;
            // Only an app's name is searched, whatever folder it is in.
            Some(RawHit {
                rel: name,
                bare,
                ..RawHit::dir(path.clone(), matched + depth * DEPTH_PENALTY)
            })
        })
        .collect()
}

/// What [`case_fit`] gives a name for each letter.
const CASE_FIT: i32 = 5;

/// About what fff-search adds to a name for the words of a search made as
/// typed (see [`words_as_typed`]) that the name has in the same letter case:
/// 4 points a letter, and a sixth more when they are in the name. An app is
/// scored by [`app_hits`] as the words in lowercase score, so it is given
/// this to stay where it ranks among the names fff-search scored.
///
/// # Arguments
///
/// * `name` - An app's name
/// * `as_typed` - The search made as typed, which has only fuzzy words
fn case_fit(name: &str, as_typed: &str) -> i32 {
    let name = composed(name);
    as_typed
        .split_whitespace()
        .map(composed)
        .filter(|word| word.chars().nth(1).is_some() && is_subsequence(word, &name))
        .map(|word| word.chars().count() as i32 * CASE_FIT)
        .sum()
}

/// Whether a search can find apps: one of every location, for folders,
/// with `words` (its fuzzy words) and nothing else.
fn wants_apps(req: &SearchRequest, words: &[String]) -> bool {
    let kind = match req.kind {
        KindFilter::Any => !req.files_only,
        KindFilter::Folder => true,
        KindFilter::Document
        | KindFilter::Image
        | KindFilter::Movie
        | KindFilter::Audio
        | KindFilter::Code
        | KindFilter::Archive => false,
    };
    // Constraints such as `*.rs` or `!test` can't be checked on an app.
    let constrained = req.query.split_whitespace().count() != words.len();
    req.scope.is_none() && kind && !constrained && !words.is_empty()
}

/// Whether fff-search matches text loosely, as it does words, that isn't one
/// of the search's words ([`fuzzy_text`]), which names are checked for: a
/// word with a line suffix, as in `main.rs:42`, which it reads as `main.rs`,
/// and a folder name typed alone, as in `src/`. Filters such as `*.pdf`
/// aren't matched loosely: they hold for an item or they don't.
///
/// # Arguments
///
/// * `fuzzy` - What fff-search matches loosely of the search
/// * `user` - The search as typed
fn loose_text(fuzzy: &FuzzyQuery, user: &str) -> bool {
    let words = fuzzy_text(user);
    let left_out = |text: &str| !words.split_whitespace().any(|word| word == text);
    match fuzzy {
        FuzzyQuery::Empty => false,
        FuzzyQuery::Text(text) => left_out(text),
        FuzzyQuery::Parts(parts) => parts.iter().any(|part| left_out(part)),
    }
}

/// Whether `path`'s name holds each of `words` ([`as_compared`]) in order.
fn name_holds(path: &Path, words: &[String]) -> bool {
    let name = as_compared(&display_name(path));
    let bare = plain(&name);
    words
        .iter()
        .all(|w| is_subsequence(w, looked_in(w, &name, bare.as_deref())))
}

/// Whether `path`'s name has each of `words` ([`as_compared`]) in it, letters
/// in a row, which is what [`rerank`] ranks first. Without words, every name
/// does.
fn name_has(path: &Path, words: &[String]) -> bool {
    if words.is_empty() {
        return true;
    }
    let name = as_compared(&display_name(path));
    words.iter().all(|word| name.contains(word.as_str()))
}

fn is_subsequence(needle: &str, haystack: &str) -> bool {
    let mut chars = haystack.chars();
    needle.chars().all(|c| chars.any(|h| h == c))
}

/// The words a search's results are checked for: the ones fff-search matched
/// them by. It leaves out a word shorter than two bytes, which is a lone
/// letter, digit or symbol, when the search has a longer one, so `a budget`
/// is `budget` to it. `Desktop/Budget.csv` is then one of its matches with
/// no `a` in its path, and a check for one would take it out of the budgets.
/// [`rerank`] still goes by every word, so the names that have an `a` rank
/// higher. When no word is longer, fff-search matches by none of them, and
/// the check is all that looks for them.
///
/// # Arguments
///
/// * `words` - The search's fuzzy words, in lowercase
fn checked_words(words: &[String]) -> Vec<String> {
    let longer: Vec<String> = words.iter().filter(|w| w.len() >= 2).cloned().collect();
    if longer.is_empty() {
        words.to_vec()
    } else {
        longer
    }
}

/// The words of a search that may be misspelled, which a near miss can then
/// stand in for ([`near_miss`]): the ones that no result has as typed, with
/// their letters in a row. Letters that are only in order don't show that a
/// word was found. In a folder of any size some path has them by accident,
/// spread over its folders and its name, as `build/debug/target.txt` has
/// those of `bduget`. Were that taken for the word, the search would list
/// such paths and leave out `budget.txt`, which is one typo away. A word
/// that a result does have in a row is taken as spelled right, and lists
/// what it lists without typos: `main` brings no `mian.txt`.
///
/// A result here is a hit with every word's letters in order, which is
/// listed whatever else is. A word is looked for where the check looks for
/// it ([`RawHit::looked_in`]), so one typed without accents is as typed in
/// a name that has them. A word that can have no typo ([`typo_budget`]) is
/// never one of these.
///
/// # Arguments
///
/// * `checked` - The words the hits are checked for, [`as_compared`]
/// * `raw` - What the search found, before the check
fn may_be_misspelled<'a>(checked: &'a [String], raw: &[RawHit]) -> Vec<&'a String> {
    let mut open: Vec<&String> = checked
        .iter()
        .filter(|word| typo_budget(word) > 0)
        .collect();
    let has = |hit: &RawHit, word: &String| hit.looked_in(word).contains(word.as_str());
    for hit in raw {
        if open.is_empty() {
            break;
        }
        if open.iter().any(|word| has(hit, word))
            && checked
                .iter()
                .all(|word| is_subsequence(word, hit.looked_in(word)))
        {
            open.retain(|word| !has(hit, word));
        }
    }
    open
}

/// How many typos a near miss of `word` may have (see [`near_miss`]): none
/// in a word of up to three letters, of which one typo leaves too little to
/// tell what was meant, one in a word of up to seven, and two in a longer
/// one.
fn typo_budget(word: &str) -> usize {
    match word.chars().count() {
        0..=3 => 0,
        4..=7 => 1,
        _ => 2,
    }
}

/// Whether `text` has a near miss of `word` in it: letters in a row that are
/// `word` but for a few typos. A typo is a letter that is wrong, one that is
/// missing, one too many, or two side by side that have changed places.
///
/// fff-search calls something else a typo: a letter of `word` it does
/// without, while the rest are in order anywhere along a path. Most paths
/// pass that for a short word, which is why its matches are checked here.
///
/// # Arguments
///
/// * `word` - A word of the search, in lowercase
/// * `text` - What it is looked for in, in lowercase
/// * `typos` - The most typos the letters may have
fn near_miss(word: &str, text: &str, typos: usize) -> bool {
    near_miss_from(word, text.chars().map(|c| (c, true)), typos)
}

/// Whether a word of `name` begins with a near miss of `word`
/// ([`near_miss`]). A word begins where the name does, after a character
/// that is no letter or digit, and at a capital inside a word, as `Storage`
/// does in `NSTextStorage.rs`. A word that was typed with a typo sits in a
/// name like that. In the middle of a word the same letters are there by
/// chance more often than not, as those of `encenc` are in `frecency`, which
/// has all of them in a row but the first n.
///
/// # Arguments
///
/// * `word` - A word of the search, in lowercase
/// * `name` - A name, as it is written
/// * `typos` - The most typos the letters may have
fn begins_near_miss(word: &str, name: &str, typos: usize) -> bool {
    let written: Vec<char> = name.chars().collect();
    // Whether a word begins at the letter `at`, which isn't the name's
    // first. A capital begins one after a lowercase letter, and before one
    // when capitals lead up to it, as the P of `HTMLParser` does.
    let begins = |at: usize| {
        let (before, c) = (written[at - 1], written[at]);
        let after = written.get(at + 1);
        let capital = c.is_uppercase()
            && (before.is_lowercase() || after.is_some_and(|after| after.is_lowercase()));
        !before.is_alphanumeric() || capital
    };
    let letters = written.iter().enumerate().flat_map(|(at, c)| {
        let word_follows = at + 1 < written.len() && begins(at + 1);
        // The few letters that are two in lowercase have a word after the
        // second of them.
        let lower = c.to_lowercase();
        let last = lower.len() - 1;
        lower
            .enumerate()
            .map(move |(part, letter)| (letter, part == last && word_follows))
    });
    near_miss_from(word, letters, typos)
}

/// [`near_miss`] for letters that can begin only in some places of a text.
///
/// # Arguments
///
/// * `word` - A word of the search, in lowercase
/// * `text` - The letters of what it is looked for in, in lowercase, each
///   with whether the letters looked for can begin after it. They can where
///   the text begins
/// * `typos` - The most typos the letters may have
fn near_miss_from(word: &str, text: impl Iterator<Item = (char, bool)>, typos: usize) -> bool {
    let word: Vec<char> = word.chars().collect();
    let len = word.len();
    // Sellers' algorithm. Each letter of `text` has a column, which holds
    // for every length of `word`'s start the fewest typos between that start
    // and letters that end at the column's own. `prev` is the column of the
    // letter before `c`, and `before` the one before that.
    let mut before = vec![0; len + 1];
    let mut prev: Vec<usize> = (0..=len).collect();
    let mut cur = before.clone();
    let mut last = None;
    for (c, begins_after) in text {
        if prev[len] <= typos {
            return true;
        }
        // Where the letters can't begin, they begin at the last place where
        // they could, and each letter from there to here is one too many.
        cur[0] = if begins_after { 0 } else { prev[0] + 1 };
        for i in 1..=len {
            let wrong = usize::from(word[i - 1] != c);
            cur[i] = (prev[i - 1] + wrong).min(prev[i] + 1).min(cur[i - 1] + 1);
            // Two letters that changed places are one typo, not two.
            if i > 1 && last == Some(word[i - 1]) && word[i - 2] == c {
                cur[i] = cur[i].min(before[i - 2] + 1);
            }
        }
        std::mem::swap(&mut before, &mut prev);
        std::mem::swap(&mut prev, &mut cur);
        last = Some(c);
    }
    prev[len] <= typos
}

/// `text` with each letter spelled the one way. A letter with an accent has
/// two spellings that look the same: one character (`é`), which is what a
/// keyboard types, or the letter and then its accent (`e`, U+0301), which is
/// how macOS stores it in the names Finder and most apps make. Compared as
/// they come, the two never match. Here each is the one character wherever
/// there is one, and so is a Korean syllable that is stored as its parts.
fn composed(text: &str) -> Cow<'_, str> {
    // Text in ASCII has one spelling, and most names and words are that.
    if text.is_ascii() {
        return Cow::Borrowed(text);
    }
    ComposingNormalizerBorrowed::new_nfc().normalize(text)
}

/// `text` in lowercase and spelled one way ([`composed`]), which is how a
/// search's words and the names they are looked for in are compared.
fn as_compared(text: &str) -> String {
    let lower = text.to_lowercase();
    let respelled = match composed(&lower) {
        Cow::Owned(composed) => Some(composed),
        Cow::Borrowed(_) => None,
    };
    respelled.unwrap_or(lower)
}

/// `c` without its accents: `é`, `ü` and `ñ` are `e`, `u` and `n`.
///
/// # Returns
///
/// The letter, or `None` when `c` is an accent by itself
fn unaccented(mut c: char) -> Option<char> {
    if c.is_ascii() {
        return Some(c);
    }
    let parts = CanonicalDecompositionBorrowed::new();
    let class = CanonicalCombiningClassMapBorrowed::new();
    // An accent is a character that goes on the one before it.
    let accent = |c: char| class.get_u8(c) != 0;
    // A letter comes apart into a letter and the last of its accents, so
    // one with two (`ệ`) takes two turns. A Korean syllable comes apart as
    // well, into parts that are no accents, and stays whole.
    while let Decomposed::Expansion(letter, last) = parts.decompose(c)
        && accent(last)
    {
        c = letter;
    }
    (!accent(c)).then_some(c)
}

/// Whether `text` has an accent, on a letter or by itself. Text in ASCII
/// has none, and most names and words are that.
fn accented(text: &str) -> bool {
    !text.is_ascii() && text.chars().any(|c| unaccented(c) != Some(c))
}

/// `text` without its accents, when it has any ([`unaccented`]). A word
/// typed without accents is looked for in this (see [`looked_in`]).
///
/// # Arguments
///
/// * `text` - A name, a path or a word, spelled one way ([`as_compared`])
///
/// # Returns
///
/// `None` for text that has no accent, which is most
fn plain(text: &str) -> Option<String> {
    accented(text).then(|| text.chars().filter_map(unaccented).collect())
}

/// What a word of a search is looked for in: a text, or the same text
/// without its accents. A word typed without accents finds a letter with or
/// without one, as it does in Finder, so `resume` finds `Résumé.pdf`. A word
/// that has an accent was typed for it, and is looked for as it is spelled.
///
/// # Arguments
///
/// * `word` - A word of the search, [`as_compared`]
/// * `text` - A name or a path, [`as_compared`]
/// * `bare` - What [`plain`] makes of `text`
fn looked_in<'a>(word: &str, text: &'a str, bare: Option<&'a str>) -> &'a str {
    match bare {
        Some(bare) if !accented(word) => bare,
        _ => text,
    }
}

/// The spellings a search is made in, the one that was typed first. A
/// letter with an accent can be one character, or the letter and then the
/// accent ([`composed`] says why there are two). fff-search compares a
/// search with the names byte for byte, so a name that stores `é` one way is
/// found only by a search that spells it the same. A search can also be
/// typed neither way, with some of its letters apart and others not.
///
/// What a search leaves out, as `!café` does, it leaves out however a name
/// spells it, so each of the searches has such a token in every spelling.
/// Were it only in the search's own, a name left out of one search would
/// come back with another.
///
/// # Arguments
///
/// * `typed` - The search, its tokens a space apart
///
/// # Returns
///
/// One search for one with a single spelling, as any in ASCII has
fn spellings(typed: &str) -> Vec<String> {
    if typed.is_ascii() {
        return vec![typed.to_string()];
    }
    let apart = DecomposingNormalizerBorrowed::new_nfd();
    // As typed, with each such letter as one character, and with each apart.
    let spelled = |token: &str, way: usize| match way {
        0 => token.to_string(),
        1 => composed(token).into_owned(),
        _ => apart.normalize(token).into_owned(),
    };
    let mut searches: Vec<String> = Vec::new();
    for way in 0..3 {
        let mut tokens: Vec<String> = Vec::new();
        for token in typed.split_whitespace() {
            let ways = if token.starts_with('!') {
                0..3
            } else {
                way..way + 1
            };
            let own = tokens.len();
            for token in ways.map(|way| spelled(token, way)) {
                if !tokens[own..].contains(&token) {
                    tokens.push(token);
                }
            }
        }
        let search = tokens.join(" ");
        if !searches.contains(&search) {
            searches.push(search);
        }
    }
    searches
}

/// What brings the scores of a search made in one spelling to those of the
/// same search with each letter as one character ([`composed`]). fff-search
/// scores a match by the characters of the search it has, about 14 points
/// for each, and a letter spelled apart is two characters or three. Left at
/// that, a name that stores its accents apart ranks ahead of the same name
/// stored the other way for nothing but its spelling: by 28 points for
/// `résumé`, and for a Korean word of four syllables by more than
/// [`rerank`] gives a name that is the word over a name that has it.
///
/// # Arguments
///
/// * `fuzzy` - What fff-search matches loosely of the search, which is what
///   it scores by
///
/// # Returns
///
/// How many characters it scores with each letter as one character, and how
/// many as the search is spelled. A score times the first over the second is
/// on the one scale. `None` when the two are the same, as for any search in
/// ASCII
fn score_scale(fuzzy: &FuzzyQuery) -> Option<(i64, i64)> {
    let parts: &[&str] = match fuzzy {
        FuzzyQuery::Empty => &[],
        FuzzyQuery::Text(text) => std::slice::from_ref(text),
        FuzzyQuery::Parts(parts) => parts,
    };
    let (mut whole, mut spelled) = (0, 0);
    // fff-search matches by no part shorter than two bytes.
    for part in parts.iter().filter(|part| part.len() >= 2) {
        whole += composed(part).chars().count() as i64;
        spelled += part.chars().count() as i64;
    }
    (whole != spelled).then_some((whole, spelled))
}

/// What [`rerank`] takes off for each folder in a hit's path.
const DEPTH_PENALTY: i32 = 3;

/// What a near miss of a word adds to a hit's rank when a word of the hit's
/// own name begins with it ([`near_miss_bonus`]): less than a word adds that
/// is in the name as typed, and enough to list the name that was meant ahead
/// of the paths that have the word's letters in order by accident.
const NEAR_NAME: i32 = 30;

/// The fewest letters of a word whose near miss in a name is ranked up. One
/// typo in four letters leaves three of them to go by, and many names have
/// those side by side by chance: `lens.svg` and `icon.icns` are that close
/// to `lcns`. Ranked up, they would bury what the letters find in order,
/// which for `lcns` is `LICENSE`.
const NEAR_NAME_LETTERS: usize = 5;

/// What a near miss that is only in a folder's name takes off a hit's rank
/// ([`near_miss_bonus`]). One near miss scores much like another, and
/// without this `mian` lists everything in a folder named `Many` ahead of
/// `main.rs`.
const NEAR_FOLDER: i32 = 30;

/// What [`rerank`] adds for a word that may be misspelled
/// ([`may_be_misspelled`]) and that a hit's name doesn't have as typed. A
/// near miss of it that begins a word of the name counts for the hit
/// ([`begins_near_miss`]), when the word is long enough to tell by, and one
/// that is only in a folder's name counts against it. Any other hit has a
/// near miss inside a word of its name, or the word's letters in order
/// along its path, and is left where fff-search ranks it, as every hit is
/// when no word may be misspelled.
///
/// The word is looked for where the check looks for it
/// ([`RawHit::looked_in`]): one typed without accents has its near misses
/// in a name that has them, as `bjrok` has one in `Björk.mp3`.
///
/// # Arguments
///
/// * `hit` - A hit that the search lists
/// * `word` - The word, [`as_compared`]
fn near_miss_bonus(hit: &RawHit, word: &str) -> i32 {
    let typos = typo_budget(word);
    let path = hit.looked_in(word);
    let name = Path::new(path).file_name().and_then(|name| name.to_str());
    if near_miss(word, name.unwrap_or(path), typos) {
        let long = word.chars().count() >= NEAR_NAME_LETTERS;
        // In the name as it is written, for the capitals that begin its
        // words, spelled the way the word is looked for in it.
        let begins_word = || {
            let written = display_name(&hit.path);
            let written = composed(&written);
            let bare = plain(&written);
            begins_near_miss(word, looked_in(word, &written, bare.as_deref()), typos)
        };
        if long && begins_word() { NEAR_NAME } else { 0 }
    } else if is_subsequence(word, path) {
        0
    } else {
        // The hit is listed for a near miss, which the name doesn't have.
        -NEAR_FOLDER
    }
}

/// Finder-style ranking on top of fff's score: words found in the file
/// name beat words found only in its folders, and shallower paths win ties.
/// A word of `misspelled`, the ones that may be misspelled, also counts by
/// where a near miss of it is ([`near_miss_bonus`]).
fn rerank(hit: &RawHit, words: &[String], misspelled: &[&String]) -> i32 {
    if words.is_empty() {
        return hit.score;
    }
    let name = hit.name();
    let name = name.as_ref();
    let stem = name.rsplit_once('.').map_or(name, |(s, _)| s);
    let mut bonus = 0;
    let mut in_name = 0;
    for word in words {
        if stem == word || name == *word {
            bonus += 120;
        } else if name.starts_with(word.as_str()) {
            bonus += 70;
        } else if let Some(pos) = name.find(word.as_str()) {
            let boundary = name[..pos]
                .chars()
                .last()
                .is_some_and(|c| !c.is_alphanumeric());
            bonus += if boundary { 55 } else { 40 };
        } else {
            if misspelled.contains(&word) {
                bonus += near_miss_bonus(hit, word);
            }
            continue;
        }
        in_name += 1;
    }
    if in_name == words.len() {
        bonus += 40;
        // One word that is the whole name has an exact match's bonus above.
        // Several words that are the whole name between them match it as
        // exactly.
        if words.len() > 1 && (spells(stem, words) || spells(name, words)) {
            bonus += WHOLE_NAME;
        }
    }
    let depth = hit.path.components().count() as i32;
    hit.score + bonus - depth * DEPTH_PENALTY
}

/// What [`rerank`] adds to a name that a search's words spell out between
/// them: what a name that is one word has over a name that starts with it.
const WHOLE_NAME: i32 = 50;

/// Whether `words` are all there is to `name` apart from what separates
/// them: each is in it, and together they have as many letters and digits as
/// it has. `tax` and `return` spell `tax return` and `tax_return`, and not
/// `tax return 2024`.
///
/// # Arguments
///
/// * `name` - A name, or a name without its extension, in lowercase
/// * `words` - The search's fuzzy words, in lowercase
fn spells(name: &str, words: &[String]) -> bool {
    let letters = |text: &str| text.chars().filter(|c| c.is_alphanumeric()).count();
    words.iter().all(|word| name.contains(word.as_str()))
        && letters(name) == words.iter().map(|word| letters(word)).sum::<usize>()
}

/// The order a search lists its hits in: the best score first. Hits with the
/// same score match as well as each other, so the file that changed last
/// comes first among them, as Finder lists them, and the path settles what
/// is left ([`by_path`]), so that they come in the same order each time a
/// search is made. The index holds no date for a folder or an app, which
/// follow the files they tie with.
fn by_rank(a: &RawHit, b: &RawHit) -> std::cmp::Ordering {
    b.score
        .cmp(&a.score)
        .then(b.modified.cmp(&a.modified))
        .then_with(|| by_path(&a.path, &b.path))
}

/// The order of two hits that nothing but their paths tells apart. The paths
/// are compared as text, and not folder by folder as [`Path`] compares them.
/// Thousands of a search's hits can have one score and one date, as the
/// files of a folder that was unpacked or cloned do, and the sort comes here
/// for every two of them it compares. As text that takes a fraction of the
/// time, and the order only has to be the same each time.
fn by_path(a: &Path, b: &Path) -> std::cmp::Ordering {
    a.as_os_str().cmp(b.as_os_str())
}

/// How many hits past the ones a search keeps of a root fff-search is asked
/// for, so that [`through_ties`] can see where a group of equal scores ends.
/// The hits of such a group that are kept are ranked like any others, so
/// this is also the most that a search takes on for one.
const TIES_AHEAD: usize = 2_000;

/// How many of the hits fff-search returned for a root a search keeps:
/// `fetch` of them, and the ones after those that score the same as the last
/// one. fff-search returns its best in order of their scores, and which hits
/// of one score are among them changes from one search to the next. Cut
/// among them, a list would hold some of the group by chance, and a search
/// made again would list other items. Kept whole, the group is ranked by
/// [`rerank`] and [`by_rank`] like any other hits.
///
/// A group that goes on past what fff-search returned can't be had whole,
/// and is cut at `fetch`. Its files are then the ones that changed last,
/// which fff-search returns first of the files with one score.
///
/// # Arguments
///
/// * `scores` - The scores of the hits fff-search returned, best first
/// * `fetch` - How many the search keeps of them when none tie
/// * `matched` - How many matched in all
fn through_ties(scores: &[Score], fetch: usize, matched: usize) -> usize {
    let Some(last) = fetch.checked_sub(1).and_then(|ix| scores.get(ix)) else {
        return scores.len();
    };
    let tied = scores[fetch..]
        .iter()
        .take_while(|score| score.total == last.total)
        .count();
    let end = fetch + tied;
    if end == scores.len() && matched > end {
        fetch
    } else {
        end
    }
}

/// The files and the folders fff-search found for a search of both, as one
/// list, best first.
///
/// fff-search has a search of both. It sorts the two lists into one by
/// their scores alone, with a sort that leaves hits of one score in any
/// order, and cuts the result. The files come newest first where their
/// scores are equal, and the sort undoes that: of more equal matches than
/// the cut leaves room for, the ones that changed last can be the ones
/// dropped. Here the two lists keep their order. A file and a folder with
/// one score are taken in turn, so that when [`through_ties`] has to cut a
/// group, many of one kind don't keep the other out.
///
/// # Arguments
///
/// * `files` - The files found and their scores, best first
/// * `folders` - The folders found and theirs, best first
/// * `most` - The most to return, which is how many of each were asked for:
///   past that, the next best item can be one fff-search didn't return
///
/// # Returns
///
/// The items, and the score of each
fn best_of_both<T>(
    files: impl IntoIterator<Item = (T, Score)>,
    folders: impl IntoIterator<Item = (T, Score)>,
    most: usize,
) -> (Vec<T>, Vec<Score>) {
    let mut files = files.into_iter().peekable();
    let mut folders = folders.into_iter().peekable();
    let mut items = Vec::new();
    let mut scores = Vec::new();
    // Whether the one taken last was a folder.
    let mut folder = false;
    while items.len() < most {
        folder = match (files.peek(), folders.peek()) {
            (Some((_, file)), Some((_, other))) if file.total == other.total => !folder,
            (Some((_, file)), Some((_, other))) => other.total > file.total,
            (None, Some(_)) => true,
            (Some(_), None) => false,
            (None, None) => break,
        };
        let next = if folder { folders.next() } else { files.next() };
        let Some((item, score)) = next else {
            break;
        };
        items.push(item);
        scores.push(score);
    }
    (items, scores)
}

/// Add what the same search found when it was made another way. An item
/// found both ways keeps the higher of its two scores.
///
/// # Arguments
///
/// * `hits` - What one search of a root found
/// * `more` - What the other found there
fn keep_higher(hits: &mut Vec<RawHit>, more: Vec<RawHit>) {
    let found: HashMap<PathBuf, usize> = hits
        .iter()
        .enumerate()
        .map(|(ix, hit)| (hit.path.clone(), ix))
        .collect();
    for hit in more {
        match found.get(&hit.path) {
            Some(&ix) => hits[ix].score = hits[ix].score.max(hit.score),
            None => hits.push(hit),
        }
    }
}

/// fff returns `/`-separated relative paths on every OS.
/// `dir` inside `base` the way fff stores folders: `/`-separated and ending
/// in `/`, or empty for `base` itself.
///
/// # Returns
///
/// `None` when `dir` isn't inside `base`, or its name isn't UTF-8, which fff
/// can't look up either
fn folder_prefix(base: &Path, dir: &Path) -> Option<String> {
    let rel = dir.strip_prefix(base).ok()?.to_str()?;
    Some(match rel.is_empty() {
        true => String::new(),
        false => format!("{}/", fff_search::path_utils::to_canonical_slashes(rel)),
    })
}

/// Whether `picker` holds a folder at or inside `dir`, taken out since or
/// not. It's a binary search, where taking a folder out is a pass over
/// every file, so a folder fff never indexed, as one in the Trash usually
/// is, costs no pass.
///
/// # Arguments
///
/// * `picker` - The index
/// * `base` - Its base path
/// * `dir` - The folder, spelled the way fff spells `base`
///
/// # Returns
///
/// `true` when the folder may hold indexed files, as `base` always may
fn holds_folder(picker: &FilePicker, base: &Path, dir: &Path) -> bool {
    let Some(prefix) = folder_prefix(base, dir) else {
        return false;
    };
    if prefix.is_empty() {
        return true;
    }
    let dirs = picker.get_dirs();
    // The scan's folders come first, sorted by path, which fff's own lookups
    // rely on; folders a watcher added since follow them, unsorted.
    let (scanned, added) = dirs.split_at(dirs.partition_point(|d| !d.is_overflow()));
    let first = scanned.partition_point(|d| d.relative_path(picker) < prefix);
    let inside = |d: &DirItem| d.relative_path(picker).starts_with(&prefix);
    scanned.get(first).is_some_and(inside) || added.iter().any(inside)
}

/// The files `index` took out that `items`, items back on disk, hold: each
/// item taken out itself, and every file taken out from inside a folder
/// among them.
///
/// # Arguments
///
/// * `index` - The root whose files to look through
/// * `picker` - Its index
/// * `items` - The items that came back
///
/// # Returns
///
/// The files, spelled the way fff spells the index's base
fn forgotten_files(index: &RootIndex, picker: &FilePicker, items: &[Noted]) -> Vec<PathBuf> {
    let base = picker.base_path();
    let mut files = Vec::new();
    let mut folders = Vec::new();
    for item in items {
        for path in index.spellings(item, base) {
            match picker.get_file_by_path(&path) {
                Some(file) if file.is_deleted() => files.push(path),
                Some(_) => {}
                None if item.is_dir => folders.extend(folder_prefix(base, &path)),
                None => {}
            }
        }
    }
    if !folders.is_empty() {
        // Only files taken out are read for their paths, which keeps the
        // pass cheap.
        files.extend(
            picker
                .get_files()
                .iter()
                .filter(|file| file.is_deleted())
                .map(|file| file.relative_path(picker))
                .filter(|rel| {
                    folders
                        .iter()
                        .any(|prefix| rel.starts_with(prefix.as_str()))
                })
                .map(|rel| join_rel(base, &rel)),
        );
    }
    files
}

fn join_rel(base: &Path, rel: &str) -> PathBuf {
    let rel = rel.trim_end_matches('/');
    let mut path = base.to_path_buf();
    for part in rel.split('/').filter(|p| !p.is_empty()) {
        path.push(part);
    }
    path
}

/// The glob for everything inside one folder of a root, and for nothing
/// else. The folder's path is taken letter for letter: each character that
/// means something in a glob stands in a set of its own, so that
/// `Tax Returns [2024]` is the folder with that name and not one that ends
/// in a 2, a 0 or a 4. A backslash is one of them wherever it can be part
/// of a name, which is everywhere but on Windows. The names are joined with
/// `/`, as fff has them on every OS.
///
/// # Arguments
///
/// * `rel` - The folder's path inside the root
fn folder_glob(rel: &Path) -> String {
    let mut glob = String::new();
    for name in rel {
        for c in name.to_string_lossy().chars() {
            match c {
                '*' | '?' | '[' | ']' | '{' | '}' | '\\' => glob.extend(['[', c, ']']),
                _ => glob.push(c),
            }
        }
        glob.push('/');
    }
    glob.push_str("**");
    glob
}

/// The words a search's names are held to, as [`Engine::search`] makes them
/// of the search: its fuzzy words in lowercase, those of quoted phrases too,
/// without the ones fff-search doesn't match by (see [`checked_words`]).
/// A search lists what has each in its path with the letters in order. Where
/// typos are allowed it also lists near misses of the words that may be
/// misspelled ([`may_be_misspelled`]), which only its hits tell.
fn strict_words(req: &SearchRequest) -> Vec<String> {
    let (query, _) = split_quoted(&req.query);
    let folders =
        req.kind == KindFilter::Folder || (req.kind == KindFilter::Any && !req.files_only);
    let query = fold_word_case(&query, folders && !folder_tokens_filter(&query));
    let words: Vec<String> = fuzzy_text(&query)
        .split_whitespace()
        .map(as_compared)
        .collect();
    checked_words(&words)
}

/// Whether a search is for one letter, however the letter is spelled
/// ([`composed`]). fff-search ignores a word that short, so `search_root`
/// looks through the names for it.
fn one_letter(user: &str) -> bool {
    composed(&fuzzy_text(user)).chars().count() == 1 && !user.contains(char::is_whitespace)
}

/// The fuzzy words of a query, without constraint tokens.
fn fuzzy_text(query: &str) -> String {
    query
        .split_whitespace()
        .filter(|t| {
            !t.starts_with('!')
                && !t.contains(['*', '?', '[', '{'])
                && !t.contains(':')
                && !t.starts_with('/')
                && !t.ends_with('/')
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Whether `/notes/` and `src/` are folder filters in a search that can have
/// folders in its results. They are beside other tokens, as in `/notes/ todo`.
/// One that is the whole search is a word there instead, so that typing
/// `src/` lists the folders that match it.
fn folder_tokens_filter(query: &str) -> bool {
    query.split_whitespace().nth(1).is_some()
}

/// How fff-search reads a search that can have folders in its results. Its
/// own settings for these searches take every folder token for a word, and
/// `/notes/ todo` then finds `meeting-notes/todo.txt` as well.
struct WithFolders {
    /// Only folders are searched. They have no extension, file type or git
    /// status to filter by.
    only: bool,
    /// What [`folder_tokens_filter`] says of the search.
    folder_filters: bool,
}

impl ParserConfig for WithFolders {
    // Off, because fff-search's own folder filters take any token with a
    // slash at an end for a folder's name, a glob such as `src*/` too.
    // `parse_custom` reads them instead, which a glob never reaches.
    fn enable_path_segments(&self) -> bool {
        false
    }

    fn enable_extension(&self) -> bool {
        !self.only
    }

    fn enable_type_filter(&self) -> bool {
        !self.only
    }

    fn enable_git_status(&self) -> bool {
        !self.only
    }

    fn parse_custom<'a>(&self, token: &'a str) -> Option<Constraint<'a>> {
        let folder = token.trim_matches('/');
        let is_filter = self.folder_filters
            && !folder.is_empty()
            && (token.starts_with('/') || token.ends_with('/'));
        is_filter.then_some(Constraint::PathSegment(folder))
    }
}

/// The tokens that keep a search to the files of one kind, to go after the
/// typed ones: the kind's extensions, each as `*.ext`. fff-search takes the
/// extensions in a search as alternatives, though, so beside a typed `*.svg`
/// they would bring back every image. A search with a typed extension gets
/// none of them. It gets an exclusion for each typed extension the kind
/// doesn't have instead, so Image finds only the SVG files of `*.svg *.txt`
/// and nothing for `*.txt`. Were those files left to the check on each hit,
/// they would use up the hits fff-search is asked for.
///
/// # Arguments
///
/// * `kind` - The kind searched for
/// * `user` - What was typed, as fff-search is given it
///
/// # Returns
///
/// The tokens, each after a space; none for Any Kind and Folder, which have
/// no extensions
fn kind_tokens(kind: KindFilter, user: &str) -> String {
    let mut tokens = String::new();
    let extensions = kind.extensions();
    if extensions.is_empty() {
        return tokens;
    }
    let parsed = QueryParser::default().parse(user);
    let typed: Vec<&str> = parsed
        .constraints
        .iter()
        .filter_map(|constraint| match constraint {
            Constraint::Extension(ext) => Some(*ext),
            _ => None,
        })
        .collect();
    if typed.is_empty() {
        for ext in extensions {
            tokens.push_str(" *.");
            tokens.push_str(ext);
        }
    }
    for ext in typed {
        // A kind goes by a file's extension alone, so one name stands for
        // every file that has this one.
        if !kind.accepts(Path::new(&format!("x.{ext}"))) {
            tokens.push_str(" !*.");
            tokens.push_str(ext);
        }
    }
    tokens
}

/// Take the quoted phrases out of a name search, `"tax exemption"` and the
/// like. A quote left open runs to the end, so typing one narrows the results
/// right away.
///
/// # Arguments
///
/// * `query` - What was typed in the search field
///
/// # Returns
///
/// The query with each phrase's words left unquoted, for fff-search, and the
/// phrases each name must contain
fn split_quoted(query: &str) -> (String, Vec<String>) {
    let mut rest = String::new();
    let mut phrases = Vec::new();
    let mut parts = query.split('"');
    rest.push_str(parts.next().unwrap_or_default());
    for (i, part) in parts.enumerate() {
        if i % 2 == 0 {
            let phrase = part.trim();
            if !phrase.is_empty() {
                phrases.push(phrase.to_string());
                // Only words fff-search reads as fuzzy text, not as a glob,
                // folder, or exclusion.
                rest.push(' ');
                rest.push_str(&fuzzy_text(phrase));
                rest.push(' ');
            }
        } else {
            rest.push_str(part);
        }
    }
    (
        rest.split_whitespace().collect::<Vec<_>>().join(" "),
        phrases,
    )
}

/// Whether letter case is ignored for `text` under `case`.
fn ignores_case(case: SearchCase, text: &str) -> bool {
    match case {
        SearchCase::Smart => !text.chars().any(char::is_uppercase),
        SearchCase::Sensitive => false,
        SearchCase::Insensitive => true,
    }
}

/// Whether `name` has `phrase` in it, letters in a row.
///
/// # Arguments
///
/// * `name` - A file or folder name
/// * `phrase` - A quoted phrase from the search
/// * `case` - The letter case setting
fn contains_phrase(name: &str, phrase: &str, case: SearchCase) -> bool {
    match ignores_case(case, phrase) {
        true => as_compared(name).contains(&as_compared(phrase)),
        false => composed(name).contains(composed(phrase).as_ref()),
    }
}

/// Make the globs in a name search follow the letter case setting.
/// fff-search matches globs letter for letter, so where case is ignored each
/// letter outside a `[...]` set becomes a set of both cases: `*Tax*` turns
/// into `*[tT][aA][xX]*`. Extensions such as `*.pdf` are left alone.
///
/// # Arguments
///
/// * `query` - The search, after quoted phrases are taken out
/// * `case` - The letter case setting
fn fold_glob_case(query: &str, case: SearchCase) -> String {
    query
        .split_whitespace()
        .map(|token| {
            let body = token.strip_prefix('!').unwrap_or(token);
            let is_glob = body.contains(['*', '?', '[', '{']);
            let is_extension = body
                .strip_prefix("*.")
                .is_some_and(|ext| !ext.is_empty() && ext.chars().all(char::is_alphanumeric));
            match is_glob && !is_extension && ignores_case(case, body) {
                true => fold_case(token),
                false => token.to_string(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Turn each letter of a glob outside `[...]` and escapes into `[xX]`.
fn fold_case(glob: &str) -> String {
    let mut out = String::with_capacity(glob.len() * 2);
    let mut in_set = false;
    let mut chars = glob.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                out.push(c);
                out.extend(chars.next());
            }
            '[' if !in_set => {
                in_set = true;
                out.push(c);
            }
            ']' if in_set => {
                in_set = false;
                out.push(c);
            }
            _ if !in_set => {
                let mut lower = c.to_lowercase();
                let mut upper = c.to_uppercase();
                match (lower.next(), lower.next(), upper.next(), upper.next()) {
                    (Some(l), None, Some(u), None) if l != u => {
                        out.push('[');
                        out.push(l);
                        out.push(u);
                        out.push(']');
                    }
                    _ => out.push(c),
                }
            }
            _ => out.push(c),
        }
    }
    out
}

/// Put the words of a name search in lowercase, so that they ignore letter
/// case. fff-search matches a word that has a capital case for case:
/// `README` as typed never finds `readme.md`. Globs follow the letter case
/// setting and exclusions ignore case already, so both are left alone.
///
/// # Arguments
///
/// * `query` - The search, after quoted phrases are taken out
/// * `folder_words` - Whether fff-search reads `/notes/` and `src/` as words
///   too, as it does for one that is the whole search when the results can
///   have folders. Otherwise they are folder filters, which ignore case from
///   A to Z and match any other letter only as typed, so they are left alone
///   as well
fn fold_word_case(query: &str, folder_words: bool) -> String {
    query
        .split_whitespace()
        .map(|token| {
            let is_filter = token.starts_with('!')
                || token.contains(['*', '?', '[', '{'])
                || (!folder_words && (token.starts_with('/') || token.ends_with('/')));
            match is_filter {
                true => token.to_string(),
                false => lowercase_word(token),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// `word` with its capitals in lowercase, which makes fff-search match it in
/// either case. fff-search matches a lowercase letter against its capital
/// only when both are one character of the same length in UTF-8, so a word
/// with any other capital, such as `İ`, is left as typed and still finds
/// names spelled that way.
fn lowercase_word(word: &str) -> String {
    let lowered: Option<String> = word
        .chars()
        .map(|c| {
            if !c.is_uppercase() {
                return Some(c);
            }
            let mut lower = c.to_lowercase();
            match (lower.next(), lower.next()) {
                (Some(l), None)
                    if l.is_lowercase()
                        && l.len_utf8() == c.len_utf8()
                        && l.to_uppercase().eq([c]) =>
                {
                    Some(l)
                }
                _ => None,
            }
        })
        .collect();
    lowered.unwrap_or_else(|| word.to_string())
}

/// A lowercase search with its words as typed again, which is the search
/// fff-search can rank by capitals: it gives a word that has one more for
/// each name with the same capitals, and nothing for them once the word is
/// in lowercase. A token with a colon stays in lowercase, where it may be a
/// filter (`git:modified`) that it isn't as typed. So does a lone letter:
/// fff-search ignores it, and the search would be the same one again.
///
/// # Arguments
///
/// * `lowered` - The search from [`fold_word_case`]
/// * `typed` - The search it was made from
fn words_as_typed(lowered: &str, typed: &str) -> String {
    lowered
        .split_whitespace()
        .zip(typed.split_whitespace())
        .map(|(lowered, typed)| {
            let ranked = !typed.contains(':') && typed.chars().nth(1).is_some();
            match ranked {
                true => typed,
                false => lowered,
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The characters of `text` as a search compares them ([`as_compared`]),
/// each with where its letter is in `text`. An accent that is stored apart
/// from its letter is part of the letter, and so are the parts of a Korean
/// syllable, so that what is lit of a name is never half a letter.
fn letters(text: &str) -> Vec<(char, Range<usize>)> {
    let class = CanonicalCombiningClassMapBorrowed::new();
    let pairs = CanonicalCompositionBorrowed::new();
    let mut letters: Vec<(char, Range<usize>)> = Vec::with_capacity(text.len());
    for (at, c) in text.char_indices() {
        let end = at + c.len_utf8();
        // Most names are in ASCII, which has no accents and nothing that
        // joins what is before it.
        if c.is_ascii() {
            letters.push((c.to_ascii_lowercase(), at..end));
            continue;
        }
        // An accent goes on the letter before it, and some characters make
        // one character with the one before them.
        let joins = |last: char| class.get_u8(c) != 0 || pairs.compose(last, c).is_some();
        let start = match letters.last() {
            Some((last, letter)) if joins(*last) => letter.start,
            _ => at,
        };
        while letters
            .last()
            .is_some_and(|(_, letter)| letter.start == start)
        {
            letters.pop();
        }
        let letter = as_compared(&text[start..end]);
        letters.extend(letter.chars().map(|c| (c, start..end)));
    }
    letters
}

/// Greedy case-insensitive subsequence match of `needle` in `name`, for
/// highlighting. The ranges are of `name` as it is stored, whichever way it
/// spells a letter with an accent, and are whole letters ([`letters`]).
pub fn highlight(name: &str, needle: &str) -> Vec<(usize, usize)> {
    let needle: String = needle
        .chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect();
    let needle: Vec<char> = composed(&needle).chars().collect();
    if needle.is_empty() {
        return Vec::new();
    }
    let mut name = letters(name);
    // A letter typed without an accent is also the letter with one, as it
    // is where the words are looked for ([`looked_in`]).
    let same = |c: char, typed: char| c == typed || unaccented(c) == Some(typed);
    // An accent that has no character of its own with its letter is one by
    // itself in `name`, after the letter. To a search that has none typed
    // so, it is part of the letter, and not between it and the next one.
    if needle.iter().all(|typed| unaccented(*typed).is_some()) {
        name.retain(|(c, _)| unaccented(*c).is_some());
    }
    // Prefer a contiguous substring match when there is one.
    let in_a_row = |run: &[(char, Range<usize>)]| {
        let pairs = run.iter().zip(&needle);
        pairs.into_iter().all(|((c, _), typed)| same(*c, *typed))
    };
    if let Some(start) = name.windows(needle.len()).position(in_a_row) {
        let last = start + needle.len() - 1;
        return vec![(name[start].1.start, name[last].1.end)];
    }
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    let mut want = needle.iter().peekable();
    for (c, letter) in &name {
        let Some(&&typed) = want.peek() else { break };
        if same(*c, typed) {
            match ranges.last_mut() {
                // The letter after the last one, or more of the same letter.
                Some(last) if last.1 >= letter.start => last.1 = letter.end,
                _ => ranges.push((letter.start, letter.end)),
            }
            want.next();
        }
    }
    if want.peek().is_some() {
        // Typo-tolerant matches may not be subsequences; show no partial noise.
        return Vec::new();
    }
    ranges
}

fn normalize_roots(roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    for root in roots {
        let root = strip_trailing_separator(root);
        if !root.is_dir() {
            continue;
        }
        if out.iter().any(|r| root.starts_with(r)) {
            continue;
        }
        out.retain(|r| !r.starts_with(&root));
        out.push(root);
    }
    out
}

fn strip_trailing_separator(path: &Path) -> PathBuf {
    let s = path.to_string_lossy();
    let trimmed = s.trim_end_matches(['/', '\\']);
    if trimmed.is_empty() || (trimmed.len() == 2 && trimmed.ends_with(':')) {
        path.to_path_buf()
    } else {
        PathBuf::from(trimmed)
    }
}

/// `scope`, a folder that is really at `real`, spelled the way it has to be
/// searched by, when that isn't the way it was given. An index has a folder
/// under the names the disk gives it on the way down from the root. So a
/// folder given through a link, with `..` in its path, in another letter
/// case, or with an accent spelled another way than the disk has it
/// ([`composed`]) is in no index under the names it was given by, though by
/// them it may look as if it were in a root. One that is really in a root is
/// spelled the way that root is, and from there on by its real names. One
/// that only looks as if it were in a root is spelled by its real path, and
/// is then searched like any other folder outside the roots.
///
/// # Arguments
///
/// * `scope` - The folder as it was given
/// * `real` - Where it is: its path with no link or `..` in it, and each name
///   in the letter case and the spelling the disk has it in
/// * `roots` - The search roots
/// * `follows_links` - Whether the roots' indexes follow links
///
/// # Returns
///
/// The folder as it is to be searched, or `None` to search it as it was given
fn index_spelling(
    scope: &Path,
    real: PathBuf,
    roots: &[RootIndex],
    follows_links: bool,
) -> Option<PathBuf> {
    // The folder as each root that it is really in has it.
    let spellings: Vec<PathBuf> = roots
        .iter()
        .filter_map(|r| {
            let rest = real.strip_prefix(&r.canonical).ok()?;
            Some(if rest.as_os_str().is_empty() {
                r.path.clone()
            } else {
                r.path.join(rest)
            })
        })
        .collect();
    if spellings.iter().any(|spelled| spelled == scope) {
        return None;
    }
    let looks_inside = roots.iter().find_map(|r| scope.strip_prefix(&r.path).ok());
    if follows_links && let Some(rest) = looks_inside {
        // An index that follows links has a linked folder under the link's
        // name, unless its walk came to another name of the folder first,
        // and that is then the name to search it by. Under a `..` it has
        // nothing, and a path that is the folder's own but for its letter
        // case, or for the way it spells a letter with an accent, doesn't
        // lead through a link.
        let climbs = rest
            .components()
            .any(|part| part == std::path::Component::ParentDir);
        let compared = |path: &Path| -> Vec<String> {
            let names = path.components();
            names
                .map(|name| as_compared(&name.as_os_str().to_string_lossy()))
                .collect()
        };
        let recased = spellings
            .iter()
            .any(|spelled| compared(spelled) == compared(scope));
        if !climbs && !recased {
            return None;
        }
    }
    let inside = spellings.into_iter().next();
    inside.or_else(|| looks_inside.is_some().then_some(real))
}

fn open_dbs(dir: Option<&Path>) -> (SharedFrecency, SharedQueryTracker) {
    let frecency = SharedFrecency::default();
    let queries = SharedQueryTracker::default();
    let Some(dir) = dir else {
        return (frecency, queries);
    };
    match FrecencyTracker::open(dir.join("frecency")) {
        Ok(tracker) => {
            if let Err(err) = frecency.init(tracker) {
                log::warn!("frecency db: {err}");
            }
        }
        Err(err) => log::warn!("frecency db: {err}"),
    }
    match QueryTracker::open(dir.join("queries")) {
        Ok(tracker) => {
            if let Err(err) = queries.init(tracker) {
                log::warn!("query db: {err}");
            }
        }
        Err(err) => log::warn!("query db: {err}"),
    }
    (frecency, queries)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scope_follows_the_base_spelling() {
        // As on Windows, where fff spells `C:\Users\RUNNER~1` in full.
        let root = RootIndex {
            path: "/short/tree".into(),
            canonical: "/long/tree".into(),
            picker: SharedFilePicker::default(),
            saved: SharedFilePicker::default(),
            watches: Arc::default(),
            followed: Arc::default(),
            rules: IndexRules::default(),
        };
        let base = Path::new("/long/tree");
        let scope = |s: &str| root.in_base(Path::new(s), base);
        assert_eq!(scope("/short/tree"), base);
        assert_eq!(
            scope("/short/tree/Projects/atlas"),
            base.join("Projects/atlas")
        );
        assert_eq!(scope("/elsewhere"), Path::new("/elsewhere"));
    }

    #[test]
    fn spells_an_item_the_way_fff_spells_the_root() {
        // The root as given, as its links resolve, and as fff spells it.
        let root = RootIndex {
            path: "/given/tree".into(),
            canonical: "/real/tree".into(),
            picker: SharedFilePicker::default(),
            saved: SharedFilePicker::default(),
            watches: Arc::default(),
            followed: Arc::default(),
            rules: IndexRules::default(),
        };
        let base = Path::new("/fff/tree");
        let spell = |path: &str, real: Option<&str>, is_dir: bool| {
            root.spellings(
                &Noted {
                    path: path.into(),
                    real: real.map(PathBuf::from),
                    is_dir,
                },
                base,
            )
        };
        let inside = base.join("a.txt");
        assert_eq!(
            spell("/given/tree/a.txt", None, false),
            std::slice::from_ref(&inside)
        );
        assert_eq!(
            spell("/fff/tree/a.txt", None, false),
            std::slice::from_ref(&inside)
        );
        assert_eq!(
            spell("/link/a.txt", Some("/real/tree/a.txt"), false),
            std::slice::from_ref(&inside)
        );
        assert_eq!(
            spell("/given/tree/a.txt", Some("/real/tree/b.txt"), false),
            [inside, base.join("b.txt")],
            "a link fff followed holds the item under both names"
        );
        for holder in ["/given", "/fff", "/given/tree"] {
            assert_eq!(spell(holder, None, true), [base], "{holder}");
        }
        assert_eq!(spell("/link", Some("/real"), true), [base]);
        assert_eq!(
            spell("/given", None, false),
            Vec::<PathBuf>::new(),
            "a file holds nothing"
        );
        assert_eq!(
            spell("/elsewhere/a.txt", None, false),
            Vec::<PathBuf>::new()
        );
    }

    #[test]
    fn folders_are_spelled_as_fff_stores_them() {
        let base = Path::new("/base");
        assert_eq!(folder_prefix(base, base).as_deref(), Some(""));
        assert_eq!(folder_prefix(base, &base.join("a")).as_deref(), Some("a/"));
        assert_eq!(
            folder_prefix(base, &base.join("a/b")).as_deref(),
            Some("a/b/")
        );
        assert_eq!(folder_prefix(base, Path::new("/other/a")), None);
    }

    #[test]
    fn a_folder_is_searched_by_the_names_its_index_has() {
        let root = |path: &str, canonical: &str| RootIndex {
            path: path.into(),
            canonical: canonical.into(),
            picker: SharedFilePicker::default(),
            saved: SharedFilePicker::default(),
            watches: Arc::default(),
            followed: Arc::default(),
            rules: IndexRules::default(),
        };
        // The second is given through a link, as `/var` is one on macOS.
        let roots = [
            root("/home/me", "/home/me"),
            root("/var/work", "/private/var/work"),
        ];
        let spelling = |scope: &str, real: &str, follows_links: bool| {
            index_spelling(Path::new(scope), real.into(), &roots, follows_links)
        };
        let as_given = None;
        let by = |path: &str| Some(PathBuf::from(path));

        // Each is given with where the disk says it is.
        let searched = |scope: &str, real: &str| spelling(scope, real, false);
        assert_eq!(searched("/home/me/src/lib", "/home/me/src/lib"), as_given);
        assert_eq!(searched("/home/me", "/home/me"), as_given);
        assert_eq!(
            searched("/var/work/docs", "/private/var/work/docs"),
            as_given
        );
        // With `..`, in another letter case on a disk that takes either,
        // and through a link.
        assert_eq!(
            searched("/home/me/src/app/../lib", "/home/me/src/lib"),
            by("/home/me/src/lib")
        );
        assert_eq!(searched("/home/me/src/..", "/home/me"), by("/home/me"));
        assert_eq!(
            searched("/home/me/documents", "/home/me/Documents"),
            by("/home/me/Documents")
        );
        assert_eq!(
            searched("/var/work/Docs", "/private/var/work/docs"),
            by("/var/work/docs")
        );
        // With an accent as one character, where the disk has it after its
        // letter and takes the name either way, as macOS does.
        assert_eq!(
            searched("/home/me/Caf\u{e9}", "/home/me/Cafe\u{301}"),
            by("/home/me/Cafe\u{301}")
        );
        assert_eq!(
            searched("/home/me/link", "/home/me/src/lib"),
            by("/home/me/src/lib")
        );
        assert_eq!(
            searched("/private/var/work/docs", "/private/var/work/docs"),
            by("/var/work/docs")
        );
        assert_eq!(
            searched("/private/var/work", "/private/var/work"),
            by("/var/work")
        );
        // A link or a `..` that leads out of the root it starts in.
        assert_eq!(searched("/home/me/data", "/mnt/data"), by("/mnt/data"));
        assert_eq!(
            searched("/home/me/../shared", "/home/shared"),
            by("/home/shared")
        );
        // A folder that doesn't look as if it were in a root, and isn't in
        // one, has an index of its own under the name it is given by.
        assert_eq!(searched("/tmp/link", "/mnt/elsewhere"), as_given);
        assert_eq!(searched("/tmp/a/../b", "/tmp/b"), as_given);

        // An index that follows links has a folder under a link's name. It
        // has none under a `..`, in another letter case than the disk's, or
        // with an accent spelled another way.
        let followed = |scope: &str, real: &str| spelling(scope, real, true);
        assert_eq!(followed("/home/me/link", "/home/me/src/lib"), as_given);
        assert_eq!(followed("/home/me/data", "/mnt/data"), as_given);
        assert_eq!(
            followed("/home/me/link/../lib", "/home/me/src/lib"),
            by("/home/me/src/lib")
        );
        assert_eq!(
            followed("/home/me/../shared", "/home/shared"),
            by("/home/shared")
        );
        assert_eq!(
            followed("/home/me/documents", "/home/me/Documents"),
            by("/home/me/Documents")
        );
        assert_eq!(
            followed("/home/me/caf\u{e9}", "/home/me/Cafe\u{301}"),
            by("/home/me/Cafe\u{301}")
        );
        assert_eq!(
            followed("/private/var/work/docs", "/private/var/work/docs"),
            by("/var/work/docs")
        );
    }

    #[test]
    fn highlights() {
        assert_eq!(highlight("Project Atlas.txt", "proj"), vec![(0, 4)]);
        assert_eq!(highlight("main.rs", "mrs"), vec![(0, 1), (5, 7)]);
        assert!(highlight("abc", "xyz").is_empty());
    }

    #[test]
    fn what_is_lit_of_a_name_is_where_the_name_has_it_as_stored() {
        // The accents apart from their letters, as macOS stores them: ten
        // bytes for the six letters. Typed as one character each.
        let apart = "Re\u{301}sume\u{301}.pdf";
        assert_eq!(highlight(apart, "r\u{e9}sum\u{e9}"), vec![(0, 10)]);
        // The other way round, and the same way.
        let whole = "R\u{e9}sum\u{e9}.pdf";
        assert_eq!(highlight(whole, "re\u{301}sume\u{301}"), vec![(0, 8)]);
        assert_eq!(highlight(whole, "r\u{e9}sum\u{e9}"), vec![(0, 8)]);
        // A letter typed without its accent is lit with it, never half.
        assert_eq!(highlight(apart, "resume"), vec![(0, 10)]);
        assert_eq!(highlight(whole, "resume"), vec![(0, 8)]);
        assert_eq!(highlight(apart, "rsm"), vec![(0, 1), (4, 5), (6, 7)]);
        assert_eq!(highlight(apart, "eu"), vec![(1, 4), (5, 6)]);
        // One typed with an accent is that letter and no other.
        assert!(highlight("resume.pdf", "r\u{e9}sum\u{e9}").is_empty());
        assert!(highlight(apart, "r\u{e8}sum\u{e8}").is_empty());
        // Letters apart, with a space between the words.
        let dessert = "cre\u{300}me bru\u{302}le\u{301}e.txt";
        assert_eq!(
            highlight(dessert, "cr\u{e8}me br\u{fb}l\u{e9}e"),
            vec![(0, 7), (8, 18)]
        );
        // A Korean syllable stored as its three parts is one letter.
        let korean = "\u{1112}\u{1161}\u{11ab}\u{1100}\u{1173}\u{11af}.txt";
        assert_eq!(highlight(korean, "\u{ae00}"), vec![(9, 18)]);
        assert!(highlight(korean, "\u{d558}").is_empty(), "not half of one");
        // An accent that has no character of its own with its letter.
        assert_eq!(highlight("ax\u{303}b", "x\u{303}b"), vec![(1, 5)]);
        assert_eq!(highlight("ax\u{303}b", "xb"), vec![(1, 5)]);
        // It is not between its letter and the next: the two are in a row,
        // which is what is lit where a name has the letters in a row.
        assert_eq!(highlight("xx\u{303}b", "xb"), vec![(1, 5)]);
        // Other alphabets, as before.
        assert_eq!(
            highlight(
                "\u{41c}\u{43e}\u{441}\u{43a}\u{432}\u{430} 2024.txt",
                "\u{43c}\u{43e}\u{441}"
            ),
            vec![(0, 6)]
        );
        assert_eq!(highlight("\u{6771}\u{4eac}.txt", "\u{4eac}"), vec![(3, 6)]);
    }

    #[test]
    fn roots_are_normalized() {
        let tmp = std::env::temp_dir();
        let nested = tmp.join(format!("fff-norm-{}", std::process::id()));
        std::fs::create_dir_all(&nested).unwrap();
        let roots = normalize_roots(&[nested.clone(), tmp.clone(), PathBuf::from("/nope/x")]);
        assert_eq!(roots, vec![strip_trailing_separator(&tmp)]);
        std::fs::remove_dir_all(nested).unwrap();
    }

    #[test]
    fn subsequence() {
        assert!(is_subsequence("mrs", "main.rs"));
        assert!(!is_subsequence("engine", "crates/nu_plugin_fff/cargo.toml"));
    }

    #[test]
    fn a_letter_with_an_accent_is_compared_in_one_spelling() {
        // The letter and then its accent, and the two as one character.
        assert_eq!(composed("Re\u{301}sume\u{301}"), "R\u{e9}sum\u{e9}");
        assert_eq!(composed("R\u{e9}sum\u{e9}"), "R\u{e9}sum\u{e9}");
        assert_eq!(
            as_compared("RE\u{301}SUME\u{301}.PDF"),
            "r\u{e9}sum\u{e9}.pdf"
        );
        assert_eq!(as_compared("Budget 2024.TXT"), "budget 2024.txt");
        // The three parts of a Korean syllable.
        assert_eq!(as_compared("\u{1112}\u{1161}\u{11ab}"), "\u{d55c}");

        assert_eq!(plain("r\u{e9}sum\u{e9}").as_deref(), Some("resume"));
        assert_eq!(plain("vi\u{1ec7}t").as_deref(), Some("viet"), "two on one");
        assert_eq!(
            plain("\u{3b1}\u{3b8}\u{3ae}\u{3bd}\u{3b1}").as_deref(),
            Some("\u{3b1}\u{3b8}\u{3b7}\u{3bd}\u{3b1}")
        );
        // An accent that has no character of its own with its letter.
        assert_eq!(plain("x\u{303}y").as_deref(), Some("xy"));
        // Nothing to take off: no accent is among the parts of these.
        for text in [
            "budget.txt",
            "\u{d55c}\u{ae00}",
            "\u{6771}\u{4eac}",
            "stra\u{df}e",
            "\u{43c}\u{43e}\u{441}\u{43a}\u{432}\u{430}",
        ] {
            assert_eq!(plain(text), None, "{text}");
        }

        // A word typed without accents is looked for among letters without
        // them, and a word typed with one among the letters as they are.
        let (name, bare) = ("r\u{e9}sum\u{e9}.pdf", Some("resume.pdf"));
        assert_eq!(looked_in("resume", name, bare), "resume.pdf");
        assert_eq!(looked_in("r\u{e9}sume", name, bare), name);
        assert_eq!(looked_in("resume", "resume.pdf", None), "resume.pdf");

        // The spellings a search is made in, the one typed first.
        assert_eq!(
            spellings("r\u{e9}sum\u{e9} *.pdf"),
            ["r\u{e9}sum\u{e9} *.pdf", "re\u{301}sume\u{301} *.pdf"]
        );
        assert_eq!(
            spellings("re\u{301}sume\u{301}"),
            ["re\u{301}sume\u{301}", "r\u{e9}sum\u{e9}"]
        );
        assert_eq!(
            spellings("\u{d55c}"),
            ["\u{d55c}", "\u{1112}\u{1161}\u{11ab}"]
        );
        // Typed neither way: one letter whole, the other apart.
        assert_eq!(
            spellings("r\u{e9}sume\u{301}"),
            [
                "r\u{e9}sume\u{301}",
                "r\u{e9}sum\u{e9}",
                "re\u{301}sume\u{301}"
            ]
        );
        // The ohm sign is spelled as the Greek letter both ways.
        assert_eq!(spellings("10\u{2126}"), ["10\u{2126}", "10\u{3a9}"]);
        for one_spelling in [
            "budget *.pdf",
            "\u{43c}\u{43e}\u{441}\u{43a}\u{432}\u{430}",
            "\u{6771}\u{4eac}",
        ] {
            assert_eq!(spellings(one_spelling), [one_spelling]);
        }
        // What a search leaves out is left out of each of its searches in
        // every spelling, or one of them would bring it back.
        assert_eq!(
            spellings("budget !caf\u{e9}"),
            ["budget !caf\u{e9} !cafe\u{301}"]
        );
        assert_eq!(
            spellings("r\u{e9}sum\u{e9} !caf\u{e9} !draft"),
            [
                "r\u{e9}sum\u{e9} !caf\u{e9} !cafe\u{301} !draft",
                "re\u{301}sume\u{301} !caf\u{e9} !cafe\u{301} !draft"
            ]
        );

        // fff-search scores by the characters of the words it matches by,
        // of which a spelling with the letters apart has more.
        let scale = |query: &str| score_scale(&QueryParser::default().parse(query).fuzzy_query);
        assert_eq!(scale("re\u{301}sume\u{301}"), Some((6, 8)));
        assert_eq!(
            scale("\u{1112}\u{1161}\u{11ab}\u{1100}\u{1173}\u{11af}"),
            Some((2, 6))
        );
        // A lone letter is none of them, nor is a filter.
        assert_eq!(
            scale("cre\u{300}me a bru\u{302}le\u{301}e *.pdf"),
            Some((11, 14))
        );
        for one_scale in ["r\u{e9}sum\u{e9}", "budget 2024", "*.pdf", ""] {
            assert_eq!(scale(one_scale), None, "{one_scale}");
        }
    }

    #[test]
    fn a_near_miss_has_a_typo_or_two_in_one_place() {
        assert!(near_miss("budjet", "budget.txt", 1), "a wrong letter");
        assert!(near_miss("buget", "budget.txt", 1), "one missing");
        assert!(near_miss("budgget", "budget.txt", 1), "one too many");
        assert!(near_miss("bduget", "budget.txt", 1), "two changed places");
        assert!(near_miss("bduget", "plans/report-budget.txt", 1));
        assert!(near_miss("москав", "архив/москва.txt", 1));
        // The d, u, g, e and t are there in order, which is all fff-search
        // asks, but they spell nothing like the word.
        assert!(!near_miss("bduget", "debug-test.log", 1));
        assert!(!near_miss("xqz", "notes.txt", 0));
        assert!(!near_miss("cat", "cot.txt", 0));
        assert!(near_miss("cat", "concat.rs", 0));

        assert!(!near_miss("bvdjet", "budget.txt", 1), "two typos");
        assert!(near_miss("bvdjet", "budget.txt", 2));
        assert!(near_miss("sttaemnet", "plans/statement.pdf", 2));
        assert!(!near_miss("sttaemnet", "plans/statement.pdf", 1));
        // Two that changed places count once, and only side by side.
        assert!(!near_miss("budteg", "budget.txt", 1));
        assert!(near_miss("budteg", "budget.txt", 2));

        // A word's letters are counted, not its bytes.
        let budgets = ["tax", "taxe", "invoice", "invoices", "мск", "москва"].map(typo_budget);
        assert_eq!(budgets, [0, 1, 1, 2, 0, 1]);
    }

    #[test]
    fn a_near_miss_begins_a_word_where_one_begins_in_a_name() {
        // Where the name starts, and after a character that is no letter or
        // digit.
        assert!(begins_near_miss("bduget", "budget.txt", 1));
        assert!(begins_near_miss("bduget", "Budget.txt", 1));
        assert!(begins_near_miss("bduget", "report-budget.txt", 1));
        assert!(begins_near_miss("bduget", "my budget.txt", 1));
        assert!(begins_near_miss("москав", "архив Москва.txt", 1));
        assert!(begins_near_miss("taxreturn", "2026 Tax Return.pdf", 2));
        // At a capital inside a word: after a lowercase letter, and before
        // one where capitals lead up to it.
        assert!(begins_near_miss("stroage", "NSTextStorage.rs", 1));
        assert!(begins_near_miss("apis", "newAPI.md", 1));
        assert!(begins_near_miss("praser", "HTMLParser.java", 1));
        assert!(!begins_near_miss("mlpars", "HTMLParser.java", 1));
        // In the middle of a word it is a near miss still, and begins none.
        // A digit is part of a word, as it is for a word that a name has as
        // typed.
        for inside in ["mybudget.txt", "MYBUDGET.TXT", "2026budget.txt"] {
            assert!(near_miss("bduget", &inside.to_lowercase(), 1), "{inside}");
            assert!(!begins_near_miss("bduget", inside, 1), "{inside}");
        }
        assert!(!begins_near_miss("encenc", "frecency.rs", 1));
        // The typo can be in the word's first letter: a wrong one, two that
        // changed places, one too many, and one missing, which leaves the
        // name's own first letter over.
        assert!(begins_near_miss("nudget", "budget.txt", 1));
        assert!(begins_near_miss("ubdget", "budget.txt", 1));
        assert!(begins_near_miss("bbudget", "budget.txt", 1));
        assert!(begins_near_miss("udget", "budget.txt", 1));
        assert!(!begins_near_miss("udget", "budget.txt", 0));
        assert!(!begins_near_miss("uget", "budget.txt", 1), "two typos");
        // A letter that is two in lowercase is two letters to a word, and a
        // word after it begins after both.
        let istanbul = "My-\u{130}stanbul.txt";
        assert!(begins_near_miss("i\u{307}stanbul", istanbul, 0));
        assert!(begins_near_miss("by", "a\u{130}By.txt", 0));
        assert!(!begins_near_miss("\u{307}by", "a\u{130}By.txt", 0));
    }

    #[test]
    fn only_the_words_fff_search_matches_by_are_checked() {
        let checked = |words: &[&str]| {
            let words: Vec<String> = words.iter().map(|word| word.to_string()).collect();
            checked_words(&words).join(" ")
        };
        assert_eq!(checked(&["a", "budget", "2", "-", "tax"]), "budget tax");
        assert_eq!(checked(&["budget"]), "budget");
        // A letter beyond ASCII is two bytes or more.
        assert_eq!(checked(&["a", "ø"]), "ø");
        assert_eq!(checked(&["a", "b"]), "a b", "nothing longer beside them");
        assert_eq!(checked(&["a"]), "a");
        assert_eq!(checked(&[]), "");
    }

    /// A hit as a search of `/a` makes it of a path inside that folder.
    fn found(rel: &str, score: i32) -> RawHit {
        let path = Path::new("/a").join(rel);
        let rel = as_compared(rel);
        RawHit {
            bare: plain(&rel),
            rel,
            ..RawHit::file(path, 1, 1, None, score)
        }
    }

    #[test]
    fn a_word_that_no_result_has_as_typed_may_be_misspelled() {
        let misspelled = |checked: &[&str], paths: &[&str]| -> Vec<String> {
            let checked: Vec<String> = checked.iter().map(|word| word.to_string()).collect();
            let hits: Vec<RawHit> = paths.iter().map(|rel| found(rel, 0)).collect();
            let open = may_be_misspelled(&checked, &hits);
            open.into_iter().cloned().collect()
        };
        let none = Vec::<String>::new();
        let accident = "build/debug/target.txt";

        // Letters that are in order along a path don't show a word was
        // found, and a hit that hasn't even those shows nothing.
        assert_eq!(misspelled(&["bduget"], &[accident]), ["bduget"]);
        assert_eq!(
            misspelled(&["bduget"], &["finance/budget.xlsx"]),
            ["bduget"]
        );
        assert_eq!(misspelled(&["bduget"], &[]), ["bduget"]);
        // Letters in a row do, in a name or in a folder's.
        assert_eq!(misspelled(&["bduget"], &[accident, "old/bduget.txt"]), none);
        assert_eq!(misspelled(&["main"], &["Domain/index.html"]), none);
        // A word that can have no typo is never one of them.
        assert_eq!(misspelled(&["mna"], &["many/a.bin"]), none);
        assert_eq!(misspelled(&["mna"], &[]), none);
        // A word is looked for where the check looks for it: one typed
        // without accents is as typed in a name that has them, however the
        // name stores them, and one typed with an accent only where the
        // name has it too.
        let stored_apart = "cv/Re\u{301}sume\u{301}.pdf";
        assert_eq!(misspelled(&["resume"], &["cv/Résumé.pdf"]), none);
        assert_eq!(misspelled(&["resume"], &[stored_apart]), none);
        assert_eq!(misspelled(&["résumé"], &[stored_apart]), none);
        assert_eq!(misspelled(&["résumé"], &["cv/resume.pdf"]), ["résumé"]);
        // Each word is judged by itself, and only by a hit that has every
        // word's letters in order. The second hit here has "main" in a row
        // and no more than a near miss of "bduget".
        let both = ["main", "bduget"];
        assert_eq!(
            misspelled(&both, &["main/build/debug/target.txt"]),
            ["bduget"]
        );
        assert_eq!(misspelled(&both, &["src/main budget.rs"]), both);
        assert_eq!(misspelled(&both, &["main/bduget.txt"]), none);
    }

    #[test]
    fn glob_finds_files_inside_bundles() {
        let dir = std::env::temp_dir().join(format!("fff-glob-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for app in ["One.app", "nested/Two.app"] {
            std::fs::create_dir_all(dir.join(app).join("Contents")).unwrap();
            std::fs::write(dir.join(app).join("Contents/Info.plist"), "<plist/>").unwrap();
        }
        std::fs::write(dir.join("Info.plist"), "<plist/>").unwrap();
        let engine = Engine::new(EngineOptions {
            roots: vec![dir.clone()],
            app_dirs: Vec::new(),
            db_dir: None,
            watch: false,
            search: Default::default(),
        });
        assert!(engine.wait_ready(Duration::from_secs(20)));
        let found = engine.glob("**/*.app/Contents/Info.plist", 100);
        // fff spells the root its own way on Windows (long names, `\`), so
        // compare the files rather than the spelling.
        let real = |p: &Path| std::fs::canonicalize(p).unwrap();
        assert_eq!(
            found.iter().map(|p| real(p)).collect::<Vec<_>>(),
            vec![
                real(&dir.join("One.app/Contents/Info.plist")),
                real(&dir.join("nested/Two.app/Contents/Info.plist")),
            ]
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn package_contents_are_hidden() {
        let app = Path::new("/Applications/Xcode.app/Contents/README");
        assert!(inside_package(app, None));
        assert!(!inside_package(Path::new("/Applications/Xcode.app"), None));
        assert!(!inside_package(
            app,
            Some(Path::new("/Applications/Xcode.app"))
        ));
    }

    #[test]
    fn rerank_prefers_name_matches() {
        let words = vec!["project".to_string(), "atlas".to_string()];
        let deep = RawHit::file("/a/b/c/d/e/projected.h".into(), 1, 1, None, 78);
        let good = RawHit::file("/a/Project Atlas.txt".into(), 1, 1, None, 70);
        assert!(rerank(&good, &words, &[]) > rerank(&deep, &words, &[]));
    }

    #[test]
    fn words_that_spell_a_whole_name_rank_it_as_an_exact_match() {
        let score = |path: &str, words: &[&str]| {
            let words: Vec<String> = words.iter().map(|word| word.to_string()).collect();
            rerank(&RawHit::file(path.into(), 1, 1, None, 70), &words, &[])
        };
        let words = ["tax", "return"];
        let whole = score("/a/Tax Return.pdf", &words);
        assert_eq!(score("/a/tax_return.pdf", &words), whole);
        assert_eq!(score("/a/Return-Tax.pdf", &words), whole, "in any order");
        assert_eq!(whole - score("/a/Tax Return 2024.pdf", &words), WHOLE_NAME);
        assert!(whole > score("/a/Tax Return amended draft.pdf", &words));
        // As much as one word that is the whole name has over a longer one.
        let exact = score("/a/tax.pdf", &["tax"]) - score("/a/taxes.pdf", &["tax"]);
        assert_eq!(exact, WHOLE_NAME);

        // The extension can be one of the words, as it can be part of one.
        let typed = ["tax", "return", "pdf"];
        let whole = score("/a/Tax Return.pdf", &typed);
        assert_eq!(whole - score("/a/Tax Return 2.pdf", &typed), WHOLE_NAME);
        let dotted = ["se", "cret"];
        let whole = score("/a/.secret", &dotted);
        assert_eq!(whole - score("/a/.secrets", &dotted), WHOLE_NAME);

        // One word is in a longer name or it isn't, however long the name
        // is: the names of a numbered series tie, and their dates tell them
        // apart.
        let series = ["invoice"];
        assert_eq!(
            score("/a/invoice-9.pdf", &series),
            score("/a/invoice-100.pdf", &series)
        );
    }

    #[test]
    fn a_near_miss_ranks_by_where_it_is_and_how_long_its_word_is() {
        // What a word that may be misspelled adds to a hit's rank.
        let adds = |rel: &str, word: &str| {
            let words = vec![word.to_string()];
            let hit = found(rel, 70);
            rerank(&hit, &words, &[&words[0]]) - rerank(&hit, &words, &[])
        };
        // A near miss in the name counts for a hit, less than the word as
        // typed would.
        assert_eq!(adds("finance/budget.xlsx", "bduget"), NEAR_NAME);
        assert_eq!(adds("finance/Budget.xlsx", "bduget"), NEAR_NAME);
        assert_eq!(
            adds("benchmark.rs", "benchmrk"),
            NEAR_NAME,
            "in order as well"
        );
        let typed = |rel: &str| rerank(&found(rel, 70), &["bduget".to_string()], &[]);
        assert!(typed("a/my-bduget.txt") - typed("a/notes.txt") > NEAR_NAME);
        // Unless the word is too short to tell by.
        assert_eq!(adds("src/main.rs", "mian"), 0);
        assert_eq!(adds("budget.txt", "budgt"), NEAR_NAME, "five letters");
        assert_eq!(adds("nino.txt", "niño"), 0, "four letters, in five bytes");
        // Or the near miss doesn't begin a word of the name.
        assert_eq!(adds("my-budget.xlsx", "bduget"), NEAR_NAME);
        assert_eq!(adds("MyBudget.xlsx", "bduget"), NEAR_NAME);
        assert_eq!(adds("mybudget.xlsx", "bduget"), 0);
        // One that is only in a folder's name counts against it.
        assert_eq!(adds("Many/a.bin", "mian"), -NEAR_FOLDER);
        assert_eq!(adds("budget/a.bin", "bduget"), -NEAR_FOLDER);
        assert_eq!(adds("senor/a.txt", "señor"), -NEAR_FOLDER);
        // Letters in order along the path count neither way.
        assert_eq!(adds("build/debug/target.txt", "bduget"), 0);
        assert_eq!(adds("media/plan.txt", "mian"), 0);
        // A word typed without accents has its near misses where it is
        // looked for, in a name that has them, however the name stores
        // them.
        assert_eq!(adds("Björk.mp3", "bjrok"), NEAR_NAME);
        assert_eq!(adds("Live/Bjo\u{308}rkGudmunds.mp3", "bjrok"), NEAR_NAME);
        assert_eq!(adds("Björk/a.mp3", "bjrok"), -NEAR_FOLDER);
        // One typed with an accent has them where the name has the accent
        // too.
        assert_eq!(adds("Live/Bjo\u{308}rkGudmunds.mp3", "bjökr"), NEAR_NAME);
        // A word that is in the name as typed has that to rank by.
        assert_eq!(adds("a/my-bduget.txt", "bduget"), 0);
    }

    #[test]
    fn hits_that_score_the_same_go_by_date_and_then_by_path() {
        let file =
            |path: &str, modified, score| RawHit::file(path.into(), 1, modified, None, score);
        let mut hits = [
            file("/r/b/shot.png", 100, 50),
            RawHit::dir("/r/shots".into(), 50),
            file("/r/a/shot.png", 100, 50),
            file("/r/newest/shot.png", 900, 40),
            file("/r/a 2/shot.png", 100, 50),
            file("/r/c/shot.png", 300, 50),
        ];
        hits.sort_by(by_rank);
        let paths: Vec<&Path> = hits.iter().map(|hit| hit.path.as_path()).collect();
        // The file that changed last, then the three that changed in the
        // same second by their paths, then the folder, which has no date. A
        // better score comes before any date. The paths go as text, where a
        // space comes before a slash, so `a 2` is ahead of `a`.
        assert_eq!(
            paths,
            [
                Path::new("/r/c/shot.png"),
                Path::new("/r/a 2/shot.png"),
                Path::new("/r/a/shot.png"),
                Path::new("/r/b/shot.png"),
                Path::new("/r/shots"),
                Path::new("/r/newest/shot.png"),
            ]
        );
    }

    #[test]
    fn hits_that_score_what_the_last_one_kept_does_are_kept_too() {
        let kept = |totals: &[i32], fetch, matched| {
            let scores: Vec<Score> = totals
                .iter()
                .map(|&total| Score {
                    total,
                    ..Default::default()
                })
                .collect();
            through_ties(&scores, fetch, matched)
        };
        // No more than are kept, and a cut between two scores.
        assert_eq!(kept(&[9, 8], 3, 2), 2);
        assert_eq!(kept(&[9, 8, 7, 6], 2, 4), 2);
        // A cut inside a group, which ends before the hits do.
        assert_eq!(kept(&[9, 7, 7, 7, 6], 2, 9), 4);
        // It ends where the hits do, when those are every match.
        assert_eq!(kept(&[9, 7, 7, 7], 2, 4), 4);
        // When they aren't, more of the group may have matched.
        assert_eq!(kept(&[9, 7, 7, 7], 2, 9), 2);
    }

    #[test]
    fn files_and_folders_make_one_list_and_take_turns_where_they_score_the_same() {
        let scored = |names: &[(&'static str, i32)]| -> Vec<(&'static str, Score)> {
            names
                .iter()
                .map(|&(name, total)| {
                    let score = Score {
                        total,
                        ..Default::default()
                    };
                    (name, score)
                })
                .collect()
        };
        let files = || {
            scored(&[
                ("new.txt", 7),
                ("old.txt", 7),
                ("older.txt", 7),
                ("low.txt", 3),
            ])
        };
        let folders = || scored(&[("best", 9), ("docs", 7), ("last", 1)]);
        let (items, scores) = best_of_both(files(), folders(), 6);
        // The files stay in the order they came in, newest first.
        assert_eq!(
            items,
            ["best", "new.txt", "docs", "old.txt", "older.txt", "low.txt"]
        );
        let totals: Vec<i32> = scores.iter().map(|score| score.total).collect();
        assert_eq!(totals, [9, 7, 7, 7, 7, 3]);

        let (items, _) = best_of_both(files(), folders(), 20);
        assert_eq!(items.len(), 7);
        let (items, _) = best_of_both(files(), Vec::new(), 2);
        assert_eq!(items, ["new.txt", "old.txt"]);
    }

    #[test]
    fn a_result_found_both_ways_keeps_its_higher_score() {
        let hit = |path: &str, score| RawHit::file(path.into(), 1, 1, None, score);
        let mut hits = vec![hit("/a/README.md", 70), hit("/b/readme.md", 70)];
        let as_typed = vec![
            hit("/a/README.md", 94),
            hit("/b/readme.md", 12),
            hit("/c/Read me.md", 30),
        ];
        keep_higher(&mut hits, as_typed);
        let scores: Vec<(String, i32)> = hits
            .iter()
            .map(|h| (h.path.to_string_lossy().into_owned(), h.score))
            .collect();
        assert_eq!(
            scores,
            [
                ("/a/README.md".to_string(), 94),
                ("/b/readme.md".to_string(), 70),
                ("/c/Read me.md".to_string(), 30),
            ]
        );
    }

    #[test]
    fn an_app_scores_for_the_capitals_it_fits() {
        assert_eq!(case_fit("Safari.app", "Safari"), 6 * CASE_FIT);
        assert_eq!(case_fit("Safari.app", "SAFARI"), 0);
        assert_eq!(
            case_fit("TextEdit.app", "TE"),
            2 * CASE_FIT,
            "letters apart fit too"
        );
        assert_eq!(
            case_fit("Tax tables.app", "t Tax tables"),
            9 * CASE_FIT,
            "fff-search ignores a lone letter"
        );
        assert_eq!(
            case_fit("Cafe\u{301}.app", "Caf\u{e9}"),
            4 * CASE_FIT,
            "however the name stores an accent"
        );
    }

    #[test]
    fn fuzzy_text_drops_constraints() {
        assert_eq!(fuzzy_text("main *.rs /src/ !test git:m"), "main");
    }

    #[test]
    fn adds_up_folders_from_the_index() {
        let dir = std::env::temp_dir().join(format!("fff-engine-stats-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("a/deep")).unwrap();
        std::fs::create_dir_all(dir.join("b")).unwrap();
        std::fs::write(dir.join("a/one.txt"), "12345").unwrap();
        std::fs::write(dir.join("a/deep/two.txt"), "123").unwrap();
        std::fs::write(dir.join("b/three.txt"), "1").unwrap();
        std::fs::write(dir.join("top.txt"), "xx").unwrap();
        let engine = Engine::new(EngineOptions {
            roots: vec![dir.clone()],
            app_dirs: Vec::new(),
            db_dir: None,
            watch: false,
            search: Default::default(),
        });
        assert!(engine.wait_ready(Duration::from_secs(10)));
        let stats = engine.folder_stats(&dir);
        assert_eq!(stats.sizes.get(&dir.join("a")), Some(&8));
        assert_eq!(stats.sizes.get(&dir.join("b")), Some(&1));
        assert_eq!(stats.sizes.len(), 2, "files at the top aren't folders");
        let above = engine.folder_stats(dir.parent().unwrap());
        assert_eq!(
            above.sizes.get(&dir),
            Some(&11),
            "a root inside counts whole"
        );
        let both = engine.folder_stats_for(&[dir.join("a"), dir.clone()]);
        assert_eq!(both[0].sizes.get(&dir.join("a/deep")), Some(&3));
        assert_eq!(
            both[1], stats,
            "one pass gives what one folder at a time does"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// An engine indexing `root` alone, ready to search.
    fn engine_on(root: &Path, watch: bool) -> Result<Arc<Engine>, String> {
        let engine = Engine::new(EngineOptions {
            roots: vec![root.to_path_buf()],
            app_dirs: Vec::new(),
            db_dir: None,
            watch,
            search: Default::default(),
        });
        match engine.wait_ready(Duration::from_secs(10)) {
            true => Ok(engine),
            false => Err(format!("{} wasn't indexed in time", root.display())),
        }
    }

    /// The names of `items`, sorted.
    fn names(items: &[IndexedItem]) -> Vec<String> {
        let mut names: Vec<String> = items.iter().map(|i| display_name(&i.path)).collect();
        names.sort();
        names
    }

    #[cfg(unix)]
    #[test]
    fn forgets_what_a_link_spells_another_way() -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("fff-engine-link-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let real = dir.join("real");
        let link = dir.join("link");
        let away = dir.join("away");
        std::fs::create_dir_all(real.join("T/work"))?;
        std::fs::create_dir_all(&away)?;
        std::fs::write(real.join("T/work/a.txt"), "1")?;
        std::fs::write(real.join("T/work/b.txt"), "1")?;
        std::os::unix::fs::symlink(&real, &link)?;
        let engine = engine_on(&real.join("T/work"), false)?;

        // A window that reached the root's files through the link.
        let leaving = Leaving::note(&[link.join("T/work/a.txt")]);
        std::fs::rename(real.join("T/work/a.txt"), away.join("a.txt"))?;
        engine.forget(&leaving.gone());
        assert_eq!(names(&engine.list(false, None, 0)), ["b.txt"]);

        // A folder above the root, which takes all of it.
        let leaving = Leaving::note(&[link.join("T")]);
        std::fs::rename(real.join("T"), away.join("T"))?;
        engine.forget(&leaving.gone());
        assert_eq!(names(&engine.list(false, None, 0)), Vec::<String>::new());
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn forgets_what_left_the_disk() -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("fff-engine-forget-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("folder/deeper"))?;
        std::fs::write(dir.join("folder/inner.txt"), "123")?;
        std::fs::write(dir.join("folder/deeper/more.txt"), "12")?;
        std::fs::write(dir.join("gone.txt"), "1")?;
        std::fs::write(dir.join("kept.txt"), "1")?;
        let engine = engine_on(&dir, false)?;
        // Search results spell a path the way fff-search spells the root,
        // which on Windows is the root's long name.
        let found = engine.search(&SearchRequest {
            query: "gone".into(),
            limit: 10,
            ..Default::default()
        });
        let gone_as_found = found
            .hits
            .first()
            .ok_or("the search found no gone.txt")?
            .entry
            .path
            .clone();
        let leaving = Leaving::note([
            gone_as_found.clone(),
            dir.join("folder"),
            dir.join("kept.txt"),
        ]);
        std::fs::remove_file(dir.join("gone.txt"))?;
        std::fs::remove_dir_all(dir.join("folder"))?;

        let gone = leaving.gone();
        let left: Vec<&Path> = gone.paths().collect();
        assert_eq!(
            left,
            [gone_as_found.as_path(), &dir.join("folder")],
            "kept.txt is still there"
        );
        assert_eq!(engine.forget(&gone), 3);

        assert_eq!(names(&engine.list(false, None, 0)), ["kept.txt"]);
        assert!(
            names(&engine.list(true, None, 0))
                .iter()
                .all(|n| n != "folder" && n != "deeper")
        );
        let recents: Vec<String> = engine.recents(10).into_iter().map(|e| e.name).collect();
        assert_eq!(recents, ["kept.txt"]);
        assert!(
            engine.folder_stats(&dir).sizes.is_empty(),
            "no folder left to add up"
        );
        let found = engine.search(&SearchRequest {
            query: "inner".into(),
            limit: 10,
            ..Default::default()
        });
        assert!(found.hits.is_empty(), "{:?}", found.hits);
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn keeps_what_came_back_before_it_was_forgotten() -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("fff-engine-back-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("folder"))?;
        std::fs::write(dir.join("folder/inner.txt"), "1")?;
        std::fs::write(dir.join("file.txt"), "1")?;
        let engine = engine_on(&dir, false)?;
        let leaving = Leaving::note([dir.join("file.txt"), dir.join("folder")]);
        std::fs::remove_file(dir.join("file.txt"))?;
        std::fs::remove_dir_all(dir.join("folder"))?;
        let gone = leaving.gone();
        // As Undo or Put Back does before a queued forget runs.
        std::fs::create_dir_all(dir.join("folder"))?;
        std::fs::write(dir.join("folder/inner.txt"), "1")?;
        std::fs::write(dir.join("file.txt"), "1")?;

        assert_eq!(engine.forget(&gone), 0);

        assert_eq!(
            names(&engine.list(false, None, 0)),
            ["file.txt", "inner.txt"]
        );
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn remembers_what_came_back_after_it_was_forgotten() -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("fff-engine-remember-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let root = dir.join("root");
        let away = dir.join("away");
        std::fs::create_dir_all(root.join("folder/deeper"))?;
        std::fs::create_dir_all(root.join("nest/only"))?;
        std::fs::create_dir_all(&away)?;
        std::fs::write(root.join("file.txt"), "1")?;
        std::fs::write(root.join("kept.txt"), "1")?;
        std::fs::write(root.join("folder/inner.txt"), "1")?;
        std::fs::write(root.join("folder/deeper/more.txt"), "1")?;
        std::fs::write(root.join("nest/only/x.txt"), "1")?;
        let engine = engine_on(&root, false)?;
        let items = ["file.txt", "folder", "nest"];
        let leaving = Leaving::note(items.map(|name| root.join(name)));
        for name in items {
            std::fs::rename(root.join(name), away.join(name))?;
        }
        assert_eq!(engine.forget(&leaving.gone()), 4);
        assert_eq!(names(&engine.list(false, None, 0)), ["kept.txt"]);

        // Put back, with a file the index never saw.
        std::fs::write(away.join("folder/new.txt"), "1")?;
        for name in items {
            std::fs::rename(away.join(name), root.join(name))?;
        }
        let back = items.map(|name| root.join(name));

        assert_eq!(engine.remember(&back), 4);
        assert_eq!(
            names(&engine.list(false, None, 0)),
            ["file.txt", "inner.txt", "kept.txt", "more.txt", "x.txt"],
            "new.txt waits for a Rescan, as it would have without the Trash"
        );
        let folders = names(&engine.list(true, None, 0));
        for folder in ["folder", "deeper", "only"] {
            assert!(folders.iter().any(|f| f == folder), "{folders:?}");
        }
        let found = engine.search(&SearchRequest {
            query: "inner".into(),
            limit: 10,
            ..Default::default()
        });
        assert_eq!(found.hits.len(), 1, "{:?}", found.hits);
        assert_eq!(engine.remember(&back), 0, "nothing left to put back");
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn finds_folders_named_around_the_separator() -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("fff-engine-sorted-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // `-` and `.` sort before `/`, and `0` after it.
        for folder in ["a-b", "a.b", "a/sub", "a0", "ab"] {
            std::fs::create_dir_all(dir.join(folder))?;
            std::fs::write(dir.join(folder).join("f.txt"), "1")?;
        }
        let engine = engine_on(&dir, false)?;
        {
            let indexes = engine.read_indexes();
            let root = indexes.roots.first().ok_or("the engine has no root")?;
            let guard = root.picker.read()?;
            let picker = guard.as_ref().ok_or("the root has no index")?;
            let base = picker.base_path();
            let holds = |rel: &str| holds_folder(picker, base, &base.join(rel));
            for held in ["a", "a/sub", "a-b", "a.b", "a0", "ab"] {
                assert!(holds(held), "{held}");
            }
            for not_held in ["a/su", "a/sub/f.txt/x", "b", "zz"] {
                assert!(!holds(not_held), "{not_held}");
            }
            assert!(
                holds_folder(picker, base, base),
                "the root holds everything"
            );
            assert!(!holds_folder(picker, base, Path::new("/elsewhere")));
        }

        let leaving = Leaving::note([dir.join("a")]);
        std::fs::remove_dir_all(dir.join("a"))?;
        assert_eq!(engine.forget(&leaving.gone()), 1);
        let left = engine.list(false, None, 0);
        assert_eq!(left.len(), 4);
        assert!(left.iter().all(|i| !i.path.starts_with(dir.join("a"))));

        // A folder fff never indexed costs a lookup, not a pass.
        let elsewhere = dir.join("a-b").join("missing");
        let leaving = Leaving::note([elsewhere]);
        assert_eq!(engine.forget(&leaving.gone()), 0);
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn only_what_is_missing_is_gone() -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("fff-engine-is-gone-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir)?;
        std::fs::write(dir.join("file.txt"), "1")?;
        assert!(!is_gone(&dir.join("file.txt")));
        assert!(is_gone(&dir.join("missing.txt")));
        assert!(
            is_gone(&dir.join("file.txt/inside")),
            "a file has nothing in it"
        );
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn leaves_a_watched_folder_to_the_watcher() -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("fff-engine-watched-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("folder"))?;
        std::fs::write(dir.join("folder/inner.txt"), "1")?;
        std::fs::write(dir.join("file.txt"), "1")?;
        let engine = engine_on(&dir, true)?;
        let root = engine
            .read_indexes()
            .roots
            .first()
            .cloned()
            .ok_or("the engine has no root")?;
        assert!(root.picker.wait_for_watcher(Duration::from_secs(10)));
        let watch = engine.watch("", &[])?;
        assert!(root.is_watched());

        let leaving = Leaving::note([dir.join("folder")]);
        std::fs::remove_dir_all(dir.join("folder"))?;
        assert_eq!(
            engine.forget(&leaving.gone()),
            0,
            "the watcher takes the folder out, and says so"
        );
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut removed = false;
        while !removed && let Some(left) = deadline.checked_duration_since(Instant::now()) {
            let Ok(events) = watch.events.recv_timeout(left) else {
                break;
            };
            removed = events.iter().any(|e| {
                e.kind == fff_search::WatchEventKind::Removed && e.path.ends_with("inner.txt")
            });
        }
        assert!(removed, "a watcher sends `removed` for the folder's file");

        drop(watch);
        assert!(!root.is_watched());
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn a_root_inside_another_counts_once() {
        let dir = std::env::temp_dir().join(format!("fff-engine-nested-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("inner/deep")).unwrap();
        std::fs::write(dir.join("inner/deep/one.txt"), "12345").unwrap();
        std::fs::write(dir.join("inner/two.txt"), "123").unwrap();
        let engine = Engine::new(EngineOptions {
            roots: vec![dir.clone(), dir.join("inner")],
            app_dirs: Vec::new(),
            db_dir: None,
            watch: false,
            search: Default::default(),
        });
        assert!(engine.wait_ready(Duration::from_secs(10)));
        assert_eq!(
            engine.folder_stats(&dir).sizes.get(&dir.join("inner")),
            Some(&8)
        );
        assert_eq!(
            engine
                .folder_stats(&dir.join("inner"))
                .sizes
                .get(&dir.join("inner/deep")),
            Some(&5)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// An empty folder for one test of what an index holds.
    fn index_dir(name: &str) -> std::io::Result<PathBuf> {
        let dir = std::env::temp_dir().join(format!("fff-index-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir)?;
        Ok(dir)
    }

    /// Make each of `files`, paths inside `dir`, and the folders they are in.
    fn make_files(dir: &Path, files: &[&str]) -> std::io::Result<()> {
        for file in files {
            let path = dir.join(file);
            if let Some(folder) = path.parent() {
                std::fs::create_dir_all(folder)?;
            }
            std::fs::write(path, "1")?;
        }
        Ok(())
    }

    /// Make `dir` a git repository with nothing committed.
    fn git_init(dir: &Path) -> Result<(), Box<dyn std::error::Error>> {
        let git = std::process::Command::new("git")
            .args(["init", "-q"])
            .arg(dir)
            .output()?;
        match git.status.success() {
            true => Ok(()),
            false => Err(format!("git init: {}", String::from_utf8_lossy(&git.stderr)).into()),
        }
    }

    /// The files of the index of `location` that a search for `mark` finds,
    /// hidden ones too, as sorted paths inside `location`, and whether
    /// fff-search took the location to be in a git repository. Every file
    /// these tests look for has `mark` in its name, so the paths are all of
    /// them that the index holds.
    fn held(location: &Path) -> Result<(Vec<String>, bool), Box<dyn std::error::Error>> {
        let engine = engine_on(location, false)?;
        let in_git = engine.status().first().is_some_and(|root| root.git_repo);
        Ok((held_by(&engine, location)?, in_git))
    }

    /// [`held`], of the index `engine` has of `location`.
    fn held_by(engine: &Engine, location: &Path) -> Result<Vec<String>, String> {
        let found = engine.search(&SearchRequest {
            query: "mark".into(),
            limit: 100,
            show_hidden: true,
            files_only: true,
            ..Default::default()
        });
        // A hit spells the location the way fff-search does, so its path
        // inside is what follows the location's own name.
        let top = location.file_name().ok_or("the location has no name")?;
        let mut paths: Vec<String> = found
            .hits
            .iter()
            // Another location's files are not this one's.
            .filter(|hit| hit.entry.path.iter().any(|part| part == top))
            .map(|hit| {
                let inside: Vec<_> = hit
                    .entry
                    .path
                    .iter()
                    .skip_while(|part| *part != top)
                    .skip(1)
                    .map(|part| part.to_string_lossy())
                    .collect();
                inside.join("/")
            })
            .collect();
        paths.sort();
        Ok(paths)
    }

    #[test]
    fn an_index_outside_git_skips_hidden_files_and_folders()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = index_dir("hidden")?;
        make_files(
            &dir,
            &[
                "mark.txt",
                ".mark.txt",
                ".hidden/mark.txt",
                "folder/mark.txt",
                "folder/.mark.txt",
                "folder/.hidden/mark.txt",
            ],
        )?;
        let (paths, in_git) = held(&dir)?;
        assert!(!in_git);
        assert_eq!(paths, ["folder/mark.txt", "mark.txt"]);
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn an_index_outside_git_skips_node_modules_at_any_depth()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = index_dir("node-modules")?;
        make_files(
            &dir,
            &[
                "mark.txt",
                "node_modules/mark.js",
                "node_modules/deeper/mark.js",
                "a/b/mark.txt",
                "a/b/node_modules/mark.js",
            ],
        )?;
        let (paths, in_git) = held(&dir)?;
        assert!(!in_git);
        assert_eq!(paths, ["a/b/mark.txt", "mark.txt"]);
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn an_index_outside_git_skips_target_debug_at_any_depth()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = index_dir("target-debug")?;
        make_files(
            &dir,
            &[
                "target/mark.txt",
                "target/debug/mark.txt",
                "target/doc/mark.txt",
                "a/b/target/mark.txt",
                "a/b/target/debug/mark.txt",
                "a/b/target/debug/deeper/mark.txt",
            ],
        )?;
        let (paths, in_git) = held(&dir)?;
        assert!(!in_git);
        assert_eq!(
            paths,
            [
                "a/b/target/mark.txt",
                "target/doc/mark.txt",
                "target/mark.txt"
            ],
            "only the folder named in the list is skipped, not `target`"
        );
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    /// A home folder, a folder of home folders such as `/Users`, and a
    /// whole disk have a `Library` at the top, one folder down and two.
    #[cfg(target_os = "macos")]
    #[test]
    fn an_index_outside_git_skips_library_preferences_and_caches_at_any_depth()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = index_dir("library")?;
        make_files(
            &dir,
            &[
                "Library/mark.txt",
                "Library/Fonts/mark.ttf",
                "Library/Preferences/mark.plist",
                "Library/Caches/mark.txt",
                "someone/Library/mark.txt",
                "someone/Library/Preferences/mark.plist",
                "someone/Library/Caches/mark.txt",
                "Users/someone/Library/mark.txt",
                "Users/someone/Library/Preferences/mark.plist",
                "Users/someone/Library/Caches/mark.txt",
            ],
        )?;
        let (paths, in_git) = held(&dir)?;
        assert!(!in_git);
        assert_eq!(
            paths,
            [
                "Library/Fonts/mark.ttf",
                "Library/mark.txt",
                "Users/someone/Library/mark.txt",
                "someone/Library/mark.txt",
            ]
        );
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    /// A file in each of `folders`, in a folder below it, and in the same
    /// two places under `a/b`, with a file beside each folder that has a
    /// folder of its own above it (`target/mark.txt` beside `target/debug`).
    /// Returns the files beside, sorted: those no rule for the folder skips.
    fn listed_folder_files(dir: &Path, folders: &[&str]) -> std::io::Result<Vec<String>> {
        let mut beside = vec!["a/b/mark.txt".to_string(), "mark.txt".to_string()];
        let mut inside = Vec::new();
        for folder in folders {
            for top in ["", "a/b/"] {
                inside.push(format!("{top}{folder}/mark.txt"));
                inside.push(format!("{top}{folder}/deeper/mark.txt"));
                // Nothing is held beside a folder that is under a hidden one.
                if let Some((above, _)) = folder.rsplit_once('/')
                    && !folder.starts_with('.')
                {
                    beside.push(format!("{top}{above}/mark.txt"));
                }
            }
        }
        beside.sort();
        beside.dedup();
        let files: Vec<&str> = beside.iter().chain(&inside).map(String::as_str).collect();
        make_files(dir, &files)?;
        Ok(beside)
    }

    /// [`SKIPPED_FOLDERS`] is a copy of a list that fff-search keeps to
    /// itself. This is what the copy promises of an index, for the folders of
    /// the system the test runs on.
    #[test]
    fn an_index_outside_git_skips_every_listed_folder_at_any_depth()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = index_dir("listed-folders")?;
        let mut expected = listed_folder_files(&dir, SKIPPED_FOLDERS)?;
        // A name in other capitals isn't the listed one, also on a disk that
        // would open the folder by either.
        let recased = [
            "recased/Node_Modules/mark.js",
            "recased/Target/Debug/mark.txt",
        ];
        make_files(&dir, &recased)?;
        expected.extend(recased.map(String::from));
        expected.sort();
        let (paths, in_git) = held(&dir)?;
        assert!(!in_git);
        assert_eq!(paths, expected, "only what is beside the listed folders");
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    /// The same folders with fff-search left to itself, to notice when its
    /// list loses a name that the copy has, or when it starts to skip a name
    /// with a slash below the top of an index, which [`ignore_options`] is
    /// there for. A name it adds to its list goes unnoticed.
    #[test]
    fn fff_search_alone_skips_every_listed_folder_at_the_top_of_an_index_only()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = index_dir("listed-folders-alone")?;
        let mut expected = listed_folder_files(&dir, SKIPPED_FOLDERS)?;
        for folder in SKIPPED_FOLDERS {
            if folder.contains('/') && !folder.starts_with('.') {
                expected.push(format!("a/b/{folder}/deeper/mark.txt"));
                expected.push(format!("a/b/{folder}/mark.txt"));
            }
        }
        expected.sort();
        let picker = SharedFilePicker::default();
        FilePicker::new_with_shared_state(
            picker.clone(),
            open_dbs(None).0,
            picker_options(&dir, false, &SearchSettings::default()),
        )?;
        assert!(picker.wait_for_scan(Duration::from_secs(10)));
        let guard = picker.read()?;
        let index = guard.as_ref().ok_or("no index")?;
        let mut paths: Vec<String> = index
            .get_files()
            .iter()
            .filter(|file| !file.is_deleted())
            .map(|file| file.relative_path(index))
            .collect();
        paths.sort();
        assert!(!index.has_git_repo());
        assert_eq!(paths, expected);
        drop(guard);
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    /// A rule for a listed folder skips what fff-search's own name for it
    /// skips at the top of an index: the folder, and a link to a folder,
    /// which an index that follows links would go into.
    #[cfg(unix)]
    #[test]
    fn an_index_that_follows_links_skips_a_link_named_as_a_listed_folder()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = index_dir("listed-links")?;
        let location = dir.join("location");
        make_files(
            &dir,
            &[
                "location/mark.txt",
                "location/target/mark.txt",
                "location/a/b/target/mark.txt",
                "away/built/mark.txt",
                "away/kept/mark.txt",
            ],
        )?;
        let link = std::os::unix::fs::symlink;
        link(dir.join("away/built"), location.join("target/debug"))?;
        link(dir.join("away/built"), location.join("a/b/target/debug"))?;
        link(dir.join("away/built"), location.join("a/node_modules"))?;
        // A link by a name of no list, to tell that links are followed.
        link(dir.join("away/kept"), location.join("a/kept"))?;
        let engine = Engine::new(EngineOptions {
            roots: vec![location.clone()],
            app_dirs: Vec::new(),
            db_dir: None,
            watch: false,
            search: SearchSettings {
                follow_symlinks: true,
                ..Default::default()
            },
        });
        assert!(engine.wait_ready(Duration::from_secs(10)));
        assert_eq!(
            held_by(&engine, &location)?,
            [
                "a/b/target/mark.txt",
                "a/kept/mark.txt",
                "mark.txt",
                "target/mark.txt",
            ]
        );
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    /// fff-search's names for the listed folders don't ask for a folder, so
    /// a file by one of them is left out as well, and by the rules for the
    /// names with a slash that goes for every depth.
    #[test]
    fn an_index_outside_git_skips_a_file_named_as_a_listed_folder()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = index_dir("listed-files")?;
        make_files(
            &dir,
            &[
                "plain",
                "venv",
                "target/debug",
                "target/plain",
                "a/b/venv",
                "a/b/target/debug",
                "a/b/target/plain",
            ],
        )?;
        let engine = engine_on(&dir, false)?;
        let mut files: Vec<String> = engine
            .list(false, None, 0)
            .iter()
            .filter_map(|file| file.path.strip_prefix(&file.root).ok())
            .map(|inside| inside.to_string_lossy().replace('\\', "/"))
            .collect();
        files.sort();
        assert_eq!(files, ["a/b/target/plain", "plain", "target/plain"]);
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn an_index_outside_git_skips_what_a_gitignore_there_excludes()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = index_dir("stray-gitignore")?;
        make_files(
            &dir,
            &[
                "mark.txt",
                "mark-ignored.txt",
                "ignored/mark.txt",
                "folder/mark.txt",
                "folder/mark-ignored.txt",
                "folder/mark-inner.txt",
            ],
        )?;
        std::fs::write(dir.join(".gitignore"), "mark-ignored.txt\nignored/\n")?;
        std::fs::write(dir.join("folder/.gitignore"), "mark-inner.txt\n")?;
        let (paths, in_git) = held(&dir)?;
        assert!(!in_git);
        assert_eq!(
            paths,
            ["folder/mark.txt", "mark.txt"],
            "a .gitignore counts where no repository is"
        );
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn a_repository_in_a_location_outside_git_keeps_its_own_gitignore()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = index_dir("nested-repository")?;
        make_files(
            &dir,
            &[
                "mark.txt",
                "mark-ignored.txt",
                "build/mark.txt",
                "repo/mark.txt",
                "repo/mark-ignored.txt",
                "repo/build/mark.txt",
                "repo/src/mark-ignored.txt",
                "repo/.mark.txt",
                "repo/node_modules/mark.js",
                "repo/target/debug/mark.txt",
            ],
        )?;
        git_init(&dir.join("repo"))?;
        std::fs::write(dir.join("repo/.gitignore"), "mark-ignored.txt\nbuild/\n")?;
        let (paths, in_git) = held(&dir)?;
        assert!(!in_git);
        assert_eq!(
            paths,
            [
                "build/mark.txt",
                "mark-ignored.txt",
                "mark.txt",
                "repo/mark.txt"
            ],
            "its rules end where it does, and inside it hidden files and \
             the listed folders are skipped as they are around it"
        );
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn an_index_of_a_repository_holds_hidden_files_and_skips_what_its_gitignore_excludes()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = index_dir("repository")?;
        make_files(
            &dir,
            &[
                "mark.txt",
                ".mark.txt",
                ".hidden/mark.txt",
                "mark-ignored.txt",
                "build/mark.txt",
                "src/mark.txt",
                "src/mark-ignored.txt",
                "src/mark-inner.txt",
            ],
        )?;
        git_init(&dir)?;
        make_files(&dir, &[".git/mark.txt"])?;
        std::fs::write(dir.join(".gitignore"), "mark-ignored.txt\nbuild/\n")?;
        std::fs::write(dir.join("src/.gitignore"), "mark-inner.txt\n")?;
        let (paths, in_git) = held(&dir)?;
        assert!(in_git);
        assert_eq!(
            paths,
            [".hidden/mark.txt", ".mark.txt", "mark.txt", "src/mark.txt"]
        );
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    /// The folders fff-search skips by name are skipped outside git only. A
    /// global excludes file that named one would take it out here.
    #[test]
    fn an_index_of_a_repository_holds_node_modules_and_target_debug()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = index_dir("repository-list")?;
        let mut files = vec![
            "mark.txt",
            "node_modules/mark.js",
            "target/debug/mark.txt",
            "a/b/node_modules/mark.js",
            "a/b/target/debug/mark.txt",
        ];
        if cfg!(target_os = "macos") {
            files.extend(["Library/Caches/mark.txt", "Library/Preferences/mark.plist"]);
        }
        make_files(&dir, &files)?;
        git_init(&dir)?;
        let (paths, in_git) = held(&dir)?;
        assert!(in_git);
        files.sort();
        assert_eq!(paths, files);
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    /// What an index is told to skip depends on whether it is in a
    /// repository, which can change while it lives.
    #[test]
    fn a_rescan_follows_a_location_into_a_repository_and_out_of_it()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = index_dir("becomes-repository")?;
        let outside_git = ["a/b/target/mark.txt", "mark.txt"];
        let in_git = [
            ".mark.txt",
            "a/b/target/debug/mark.txt",
            "a/b/target/mark.txt",
            "mark.txt",
            "node_modules/mark.js",
        ];
        make_files(&dir, &in_git)?;
        let engine = engine_on(&dir, true)?;
        wait_until("the index is watched", || engine.follow_changes());
        assert_eq!(held_by(&engine, &dir)?, outside_git);
        let rescanned = |in_repository: bool| {
            engine.rescan();
            wait_until("the rescan ends", || {
                let status = engine.status();
                status
                    .first()
                    .is_some_and(|root| !root.scanning && root.git_repo == in_repository)
            });
            held_by(&engine, &dir)
        };

        git_init(&dir)?;
        assert_eq!(rescanned(true)?, in_git);
        // The index started in the first one's place is watched as that was,
        // once its scan has ended, and reports to the engine as that did.
        let watched = engine.read_indexes().roots[0].picker.clone();
        assert!(watched.wait_for_watcher(Duration::from_secs(10)));
        let (told, _) = engine.changes();
        let new = "a/b/target/debug/mark-new.txt";
        make_files(&dir, &[new])?;
        wait_until("the watcher takes the file in", || {
            held_by(&engine, &dir).is_ok_and(|paths| paths.iter().any(|path| path == new))
        });
        wait_until("the engine is told of it", || engine.changes().0 > told);
        // Unchanged, the location is rescanned as it is.
        let mut with_new = vec![new];
        with_new.extend(in_git);
        with_new.sort();
        assert_eq!(rescanned(true)?, with_new);
        std::fs::remove_dir_all(dir.join(".git"))?;
        assert_eq!(rescanned(false)?, outside_git);
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn an_index_of_a_folder_in_a_repository_does_not_follow_the_gitignore_above_it()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = index_dir("inside-repository")?;
        make_files(
            &dir,
            &[
                "mark-outside.txt",
                "inside/mark.txt",
                "inside/.mark.txt",
                "inside/mark-ignored.txt",
                "inside/build/mark.txt",
                "inside/node_modules/mark.js",
            ],
        )?;
        git_init(&dir)?;
        std::fs::write(dir.join(".gitignore"), "mark-ignored.txt\nbuild/\n")?;
        let (paths, in_git) = held(&dir.join("inside"))?;
        assert!(in_git, "a folder in a repository counts as git");
        assert_eq!(
            paths,
            [
                ".mark.txt",
                "build/mark.txt",
                "mark-ignored.txt",
                "mark.txt",
                "node_modules/mark.js",
            ],
            "ignore files are read from the location down"
        );
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn an_index_skips_what_an_ignore_file_excludes_in_git_and_outside()
    -> Result<(), Box<dyn std::error::Error>> {
        for in_repository in [false, true] {
            let dir = index_dir("ignore-file")?;
            make_files(
                &dir,
                &[
                    "mark.txt",
                    "mark-ignored.txt",
                    "skipped/mark.txt",
                    "folder/mark.txt",
                    "folder/mark-ignored.txt",
                    "folder/mark-inner.txt",
                    "other/mark-inner.txt",
                ],
            )?;
            if in_repository {
                git_init(&dir)?;
            }
            std::fs::write(dir.join(".ignore"), "mark-ignored.txt\nskipped/\n")?;
            std::fs::write(dir.join("folder/.ignore"), "mark-inner.txt\n")?;
            let (paths, in_git) = held(&dir)?;
            assert_eq!(in_git, in_repository);
            assert_eq!(
                paths,
                ["folder/mark.txt", "mark.txt", "other/mark-inner.txt"],
                "in a repository: {in_repository}"
            );
            let _ = std::fs::remove_dir_all(&dir);
        }
        Ok(())
    }

    #[test]
    fn an_index_outside_git_does_not_follow_an_ignore_file_above_its_location()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = index_dir("ignore-above")?;
        make_files(
            &dir,
            &[
                "inside/mark.txt",
                "inside/mark-ignored.txt",
                "inside/skipped/mark.txt",
                "inside/folder/mark-ignored.txt",
            ],
        )?;
        std::fs::write(dir.join(".ignore"), "mark-ignored.txt\nskipped/\n")?;
        let (paths, in_git) = held(&dir.join("inside"))?;
        assert!(!in_git);
        assert_eq!(
            paths,
            [
                "folder/mark-ignored.txt",
                "mark-ignored.txt",
                "mark.txt",
                "skipped/mark.txt",
            ]
        );
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn an_ignore_file_outside_git_brings_back_no_hidden_entry()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = index_dir("ignore-hidden")?;
        make_files(
            &dir,
            &[
                "mark.txt",
                "mark-ignored.txt",
                ".mark.txt",
                ".mark-other.txt",
                ".kept/mark.txt",
                ".kept/.mark-other.txt",
                ".other/mark.txt",
                "folder/.mark.txt",
            ],
        )?;
        std::fs::write(
            dir.join(".ignore"),
            "mark-ignored.txt\n!.mark.txt\n!.kept/\n",
        )?;
        let (paths, in_git) = held(&dir)?;
        assert!(!in_git);
        assert_eq!(
            paths,
            ["mark.txt"],
            "the file is read, as the file it leaves out shows, and hidden \
             entries are skipped before its `!` lines are asked"
        );
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    /// Rules of these lines and nothing else.
    fn lines(lines: &[&str]) -> IndexRules {
        IndexRules {
            rules: lines.iter().map(|line| line.to_string()).collect(),
            ..Default::default()
        }
    }

    /// An engine indexing each of `locations` by its own rules, ready to
    /// search.
    fn engine_with_rules(locations: &[(&Path, IndexRules)]) -> Result<Arc<Engine>, String> {
        let mut rules = LocationRules::default();
        for (location, own) in locations {
            rules.set(location, own.clone());
        }
        let options = EngineOptions {
            roots: locations.iter().map(|(l, _)| l.to_path_buf()).collect(),
            app_dirs: Vec::new(),
            db_dir: None,
            watch: false,
            search: Default::default(),
        };
        let engine = Engine::with_index_rules(options, rules);
        match engine.wait_ready(Duration::from_secs(10)) {
            true => Ok(engine),
            false => Err("the locations weren't indexed in time".into()),
        }
    }

    /// [`held`], of `location` indexed by `rules`.
    fn held_with(
        location: &Path,
        rules: IndexRules,
    ) -> Result<(Vec<String>, bool), Box<dyn std::error::Error>> {
        let engine = engine_with_rules(&[(location, rules)])?;
        let in_git = engine.status().first().is_some_and(|root| root.git_repo);
        Ok((held_by(&engine, location)?, in_git))
    }

    /// The files of `location` in which a content search finds `needle`, as
    /// sorted paths inside it.
    fn holding(engine: &Engine, location: &Path, needle: &str) -> Vec<String> {
        let found = engine.grep(&GrepRequest {
            patterns: vec![needle.into()],
            limit: 100,
            ..Default::default()
        });
        let top = location.file_name().unwrap_or_default();
        let mut paths: Vec<String> = found
            .hits
            .iter()
            .filter(|hit| hit.path.iter().any(|part| part == top))
            .map(|hit| {
                let inside: Vec<_> = hit
                    .path
                    .iter()
                    .skip_while(|part| *part != top)
                    .skip(1)
                    .map(|part| part.to_string_lossy())
                    .collect();
                inside.join("/")
            })
            .collect();
        paths.sort();
        paths
    }

    #[test]
    fn a_rule_brings_back_a_folder_the_index_skips_and_its_files_are_found()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = index_dir("rule-brings-back")?;
        make_files(
            &dir,
            &[
                "mark.txt",
                "node_modules/mark.js",
                "node_modules/deeper/mark.js",
                "a/b/node_modules/mark.js",
                "target/debug/mark.txt",
            ],
        )?;
        std::fs::write(dir.join("node_modules/deeper/mark.js"), "a needle here")?;
        // An ignore file that leaves the folder out as well.
        std::fs::write(dir.join("a/.ignore"), "node_modules/\n")?;

        let without = engine_on(&dir, false)?;
        assert_eq!(held_by(&without, &dir)?, ["mark.txt"]);
        assert!(holding(&without, &dir, "needle").is_empty());
        drop(without);

        let with = engine_with_rules(&[(&dir, lines(&["!node_modules"]))])?;
        assert_eq!(
            held_by(&with, &dir)?,
            [
                "a/b/node_modules/mark.js",
                "mark.txt",
                "node_modules/deeper/mark.js",
                "node_modules/mark.js",
            ],
            "the folder is back wherever it is, also where an ignore file leaves it \
             out, and the other listed folder is still skipped"
        );
        assert_eq!(
            holding(&with, &dir, "needle"),
            ["node_modules/deeper/mark.js"]
        );
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    /// The owner's case: a file in `~/Library/Preferences`, which no search
    /// found.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_rule_brings_back_library_preferences_at_the_top_of_a_location()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = index_dir("rule-library")?;
        make_files(
            &dir,
            &[
                "mark.txt",
                "Library/Preferences/mark.textClipping",
                "Library/Preferences/deeper/mark.plist",
                "Library/Preferences/.mark.plist",
                "Library/Caches/mark.txt",
                "someone/Library/Preferences/mark.plist",
            ],
        )?;
        std::fs::write(
            dir.join("Library/Preferences/mark.textClipping"),
            "a needle here",
        )?;

        let (without, _) = held(&dir)?;
        assert_eq!(without, ["mark.txt"]);

        let engine = engine_with_rules(&[(&dir, lines(&["!Library/Preferences"]))])?;
        assert_eq!(
            held_by(&engine, &dir)?,
            [
                "Library/Preferences/deeper/mark.plist",
                "Library/Preferences/mark.textClipping",
                "mark.txt",
            ],
            "a line with a slash counts from the top of the location, and a \
             hidden file in the folder stays out"
        );
        assert_eq!(
            holding(&engine, &dir, "needle"),
            ["Library/Preferences/mark.textClipping"]
        );
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn a_locations_lines_come_after_the_listed_folders_and_the_later_line_wins()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = index_dir("rule-order")?;
        make_files(
            &dir,
            &[
                "mark.txt",
                "mark-out.txt",
                "out/mark.txt",
                "target/debug/mark.txt",
                "a/b/target/debug/mark.txt",
                "a/b/mark-out.txt",
                "a/out/mark.txt",
            ],
        )?;
        let with = |rules: &[&str]| held_with(&dir, lines(rules)).map(|(paths, _)| paths);

        assert_eq!(
            with(&["mark-out.txt", "/out"])?,
            ["a/out/mark.txt", "mark.txt"],
            "a line leaves out: by name wherever it is, with a slash from the top"
        );
        assert_eq!(
            with(&["*-out.txt", "out/"])?,
            ["mark.txt"],
            "`*` is any part of a name, and a slash at the end is no slash in it"
        );
        let all = [
            "a/b/mark-out.txt",
            "a/b/target/debug/mark.txt",
            "a/out/mark.txt",
            "mark-out.txt",
            "mark.txt",
            "out/mark.txt",
            "target/debug/mark.txt",
        ];
        assert_eq!(with(&["!**/target/debug"])?, all);
        let top_only: Vec<&str> = all
            .into_iter()
            .filter(|path| *path != "a/b/target/debug/mark.txt")
            .collect();
        assert_eq!(with(&["!target/debug"])?, top_only);
        assert_eq!(
            with(&["!**/target/debug", "target"])?,
            [
                "a/b/mark-out.txt",
                "a/out/mark.txt",
                "mark-out.txt",
                "mark.txt",
                "out/mark.txt"
            ],
            "of two lines for one folder the later one counts"
        );
        let unchanged: Vec<&str> = top_only
            .iter()
            .copied()
            .filter(|path| *path != "target/debug/mark.txt")
            .collect();
        assert_eq!(
            with(&[" !target/debug", "!Target/Debug", "# !target/debug", ""])?,
            unchanged,
            "a space in front, other capitals, a comment and an empty line do nothing"
        );
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn a_watched_location_takes_in_what_comes_to_a_folder_its_rule_brought_back()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = index_dir("rule-watched")?;
        make_files(&dir, &["mark.txt", "node_modules/mark.js"])?;
        let mut rules = LocationRules::default();
        rules.set(&dir, lines(&["!node_modules"]));
        let options = EngineOptions {
            roots: vec![dir.clone()],
            app_dirs: Vec::new(),
            db_dir: None,
            watch: true,
            search: Default::default(),
        };
        let engine = Engine::with_index_rules(options, rules);
        assert!(engine.wait_ready(Duration::from_secs(10)));
        wait_until("the index is watched", || engine.follow_changes());

        // The last file is in a folder no rule brought back, and tells that
        // the watcher has been through the others.
        let new = [
            "node_modules/mark-new.js",
            "node_modules/fresh/mark.js",
            "node_modules/.mark-new.js",
            "target/debug/mark-new.txt",
            "mark-last.txt",
        ];
        for file in new {
            make_files(&dir, &[file])?;
            // In turn, so the watcher has each folder before the next file.
            if !file.starts_with("target") && !file.contains("/.") {
                wait_until("the watcher takes the file in", || {
                    held_by(&engine, &dir).is_ok_and(|paths| paths.iter().any(|p| p == file))
                });
            }
        }
        let with_new = [
            "mark-last.txt",
            "mark.txt",
            "node_modules/fresh/mark.js",
            "node_modules/mark-new.js",
            "node_modules/mark.js",
        ];
        assert_eq!(held_by(&engine, &dir)?, with_new);
        engine.rescan();
        wait_until("the rescan ends", || !engine.is_scanning());
        assert_eq!(held_by(&engine, &dir)?, with_new, "a scan holds the same");
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn two_locations_keep_their_rules_apart() -> Result<(), Box<dyn std::error::Error>> {
        let dir = index_dir("two-rules")?;
        let (one, two) = (dir.join("one"), dir.join("two"));
        for location in [&one, &two] {
            make_files(
                location,
                &["mark.txt", "mark-out.txt", "node_modules/mark.js"],
            )?;
        }

        let engine = engine_with_rules(&[
            (&one, lines(&["!node_modules"])),
            (&two, lines(&["mark-out.txt"])),
        ])?;

        assert_eq!(
            held_by(&engine, &one)?,
            ["mark-out.txt", "mark.txt", "node_modules/mark.js"]
        );
        assert_eq!(held_by(&engine, &two)?, ["mark.txt"]);
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn new_rules_index_their_location_again_and_no_other() -> Result<(), Box<dyn std::error::Error>>
    {
        let dir = index_dir("rules-change")?;
        let (one, two) = (dir.join("one"), dir.join("two"));
        for location in [&one, &two] {
            make_files(location, &["mark.txt", "node_modules/mark.js"])?;
        }
        // Nothing watches, so only a new index holds a file made from now on.
        let engine =
            engine_with_rules(&[(&one, IndexRules::default()), (&two, lines(&["nothing"]))])?;
        for location in [&one, &two] {
            make_files(location, &["mark-new.txt"])?;
        }
        let rules_of = |own: IndexRules| {
            let mut rules = engine.index_rules();
            rules.set(&one, own);
            rules
        };
        let (told, _) = engine.changes();

        engine.set_index_rules(rules_of(lines(&["!node_modules"])));

        assert!(engine.changes().0 > told, "a search on a window is told");
        assert!(engine.wait_ready(Duration::from_secs(10)));
        assert_eq!(
            held_by(&engine, &one)?,
            ["mark-new.txt", "mark.txt", "node_modules/mark.js"]
        );
        assert_eq!(held_by(&engine, &two)?, ["mark.txt"], "it kept its index");
        assert_eq!(engine.index_rules_of(&one), lines(&["!node_modules"]));
        assert_eq!(engine.index_rules_of(&two), lines(&["nothing"]));

        // The same rules again change nothing.
        make_files(&one, &["mark-newer.txt"])?;
        let (told, _) = engine.changes();
        engine.set_index_rules(rules_of(lines(&["!node_modules"])));
        engine.set_roots(&[one.clone(), two.clone()]);
        assert_eq!(engine.changes().0, told);
        assert!(engine.wait_ready(Duration::from_secs(10)));
        assert_eq!(
            held_by(&engine, &one)?,
            ["mark-new.txt", "mark.txt", "node_modules/mark.js"]
        );

        // Rules taken away are the rules of a location that has none.
        engine.set_index_rules(rules_of(IndexRules::default()));
        assert!(engine.wait_ready(Duration::from_secs(10)));
        assert_eq!(
            held_by(&engine, &one)?,
            ["mark-new.txt", "mark-newer.txt", "mark.txt"]
        );
        assert_eq!(held_by(&engine, &two)?, ["mark.txt"]);

        // A switch is a change of rules like a line.
        engine.set_index_rules(rules_of(IndexRules {
            index_hidden_and_ignored: true,
            ..Default::default()
        }));
        assert!(engine.wait_ready(Duration::from_secs(10)));
        assert_eq!(
            held_by(&engine, &one)?,
            [
                "mark-new.txt",
                "mark-newer.txt",
                "mark.txt",
                "node_modules/mark.js"
            ]
        );
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn a_location_keeps_its_rules_when_every_index_is_made_again()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = index_dir("rules-kept")?;
        let (one, two) = (dir.join("one"), dir.join("two"));
        for location in [&one, &two] {
            make_files(location, &["mark.txt", "node_modules/mark.js"])?;
        }
        let engine = engine_with_rules(&[
            (&one, lines(&["!node_modules"])),
            (&two, IndexRules::default()),
        ])?;
        let with_rule = ["mark.txt", "node_modules/mark.js"];
        assert_eq!(held_by(&engine, &one)?, with_rule);

        // A switch of Settings › Search Engine that makes every index anew.
        engine.set_search_settings(SearchSettings {
            follow_symlinks: true,
            ..engine.search_settings()
        });
        assert!(engine.wait_ready(Duration::from_secs(10)));
        assert_eq!(held_by(&engine, &one)?, with_rule);
        assert_eq!(held_by(&engine, &two)?, ["mark.txt"]);

        engine.rescan();
        wait_until("the rescan ends", || !engine.is_scanning());
        assert_eq!(held_by(&engine, &one)?, with_rule);

        // The locations given again, as Settings gives them after a change.
        engine.set_roots(&[two.clone(), one.clone()]);
        assert!(engine.wait_ready(Duration::from_secs(10)));
        assert_eq!(held_by(&engine, &one)?, with_rule);
        assert_eq!(held_by(&engine, &two)?, ["mark.txt"]);
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    /// The tree for the two switches: something of everything an index
    /// outside git skips, and a repository inside.
    fn skipped_of_every_kind(dir: &Path) -> Result<(), Box<dyn std::error::Error>> {
        make_files(
            dir,
            &[
                "mark.txt",
                ".mark.txt",
                ".hidden/mark.txt",
                "node_modules/mark.js",
                "a/b/target/debug/mark.txt",
                "mark-git-ignored.txt",
                "mark-dot-ignored.txt",
                "repo/mark.txt",
                "repo/mark-git-ignored.txt",
            ],
        )?;
        git_init(&dir.join("repo"))?;
        make_files(dir, &["repo/.git/mark.txt"])?;
        std::fs::write(dir.join(".gitignore"), "mark-git-ignored.txt\n")?;
        std::fs::write(dir.join("repo/.gitignore"), "mark-git-ignored.txt\n")?;
        std::fs::write(dir.join(".ignore"), "mark-dot-ignored.txt\n")?;
        Ok(())
    }

    #[test]
    fn a_location_can_hold_hidden_and_ignored_files() -> Result<(), Box<dyn std::error::Error>> {
        let dir = index_dir("switch-hidden")?;
        skipped_of_every_kind(&dir)?;
        let (without, _) = held(&dir)?;
        assert_eq!(without, ["mark.txt", "repo/mark.txt"]);

        let everything = IndexRules {
            index_hidden_and_ignored: true,
            ..Default::default()
        };
        let (paths, _) = held_with(&dir, everything.clone())?;
        assert_eq!(
            paths,
            [
                ".hidden/mark.txt",
                ".mark.txt",
                "a/b/target/debug/mark.txt",
                "mark-git-ignored.txt",
                "mark.txt",
                "node_modules/mark.js",
                "repo/mark-git-ignored.txt",
                "repo/mark.txt",
            ],
            "all but what the .ignore file leaves out and what is in .git"
        );
        // Without Show Hidden Files a search lists no hidden file, but does
        // list one with an ordinary name in a hidden folder.
        let engine = engine_with_rules(&[(&dir, everything.clone())])?;
        let shown = engine.search(&SearchRequest {
            query: "mark".into(),
            limit: 100,
            files_only: true,
            ..Default::default()
        });
        let hidden: Vec<bool> = [".mark.txt", ".hidden/mark.txt"]
            .iter()
            .map(|path| shown.hits.iter().any(|hit| hit.entry.path.ends_with(path)))
            .collect();
        assert_eq!(hidden, [false, true]);
        drop(engine);

        // Its lines still count, to leave out and to bring back.
        let narrowed = IndexRules {
            rules: vec!["node_modules".into(), "!mark-dot-ignored.txt".into()],
            ..everything.clone()
        };
        let (paths, _) = held_with(&dir, narrowed)?;
        assert_eq!(
            paths,
            [
                ".hidden/mark.txt",
                ".mark.txt",
                "a/b/target/debug/mark.txt",
                "mark-dot-ignored.txt",
                "mark-git-ignored.txt",
                "mark.txt",
                "repo/mark-git-ignored.txt",
                "repo/mark.txt",
            ]
        );

        // The price: a location that is a repository has no git status.
        let (in_repo, in_git) = held(&dir.join("repo"))?;
        assert!(in_git);
        assert_eq!(in_repo, ["mark.txt"]);
        let (in_repo, in_git) = held_with(&dir.join("repo"), everything)?;
        assert!(!in_git);
        assert_eq!(in_repo, ["mark-git-ignored.txt", "mark.txt"]);
        // Where the folder is can still be asked, which Settings does.
        assert!(Engine::in_repository(&dir.join("repo")));
        assert!(!Engine::in_repository(&dir));
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn a_location_can_stop_following_ignore_files() -> Result<(), Box<dyn std::error::Error>> {
        let dir = index_dir("switch-ignore-files")?;
        skipped_of_every_kind(&dir)?;
        let no_ignore_files = IndexRules {
            follow_ignore_files: false,
            ..Default::default()
        };

        let (paths, _) = held_with(&dir, no_ignore_files.clone())?;
        assert_eq!(
            paths,
            ["mark-dot-ignored.txt", "mark.txt", "repo/mark.txt"],
            "only what the .ignore file left out is new"
        );

        let (paths, _) = held_with(
            &dir,
            IndexRules {
                index_hidden_and_ignored: true,
                ..no_ignore_files
            },
        )?;
        assert_eq!(
            paths,
            [
                ".hidden/mark.txt",
                ".mark.txt",
                "a/b/target/debug/mark.txt",
                "mark-dot-ignored.txt",
                "mark-git-ignored.txt",
                "mark.txt",
                "node_modules/mark.js",
                "repo/mark-git-ignored.txt",
                "repo/mark.txt",
            ],
            "with both switches, everything but what is in .git"
        );
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    /// fff-search starts no index by a rule with a NUL character, which
    /// would leave the location with no index at all.
    #[test]
    fn a_location_whose_rules_are_refused_is_indexed_without_them()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = index_dir("rules-refused")?;
        make_files(&dir, &["mark.txt", "mark-out.txt", "node_modules/mark.js"])?;
        let refused = IndexRules {
            rules: vec!["mark-out.txt".into(), "!node_modules\0".into()],
            index_hidden_and_ignored: true,
            follow_ignore_files: false,
        };

        let engine = engine_with_rules(&[(&dir, refused)])?;

        assert_eq!(engine.status().len(), 1, "the location has an index");
        assert_eq!(held_by(&engine, &dir)?, ["mark-out.txt", "mark.txt"]);
        assert_eq!(engine.index_rules_of(&dir), IndexRules::default());
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn a_watched_index_outside_git_takes_in_of_what_is_new_what_a_scan_does()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = index_dir("watched")?;
        let home = dir.join("home");
        make_files(
            &dir,
            &[
                "home/mark.txt",
                "home/node_modules/mark.js",
                "away/fresh/mark.txt",
                "away/fresh/.mark.txt",
                "away/fresh/node_modules/mark.js",
                "away/fresh/target/debug/mark.txt",
                "away/fresh/a/target/debug/mark.txt",
            ],
        )?;
        let engine = engine_on(&home, true)?;
        // fff-search starts watching once the index is finished.
        wait_until("the index is watched", || engine.follow_changes());
        make_files(
            &home,
            &[
                "mark-new.txt",
                ".mark-new.txt",
                "node_modules/mark-new.js",
                "target/debug/mark-new.txt",
            ],
        )?;
        std::fs::rename(dir.join("away/fresh"), home.join("fresh"))?;
        // A watcher answers in its own time, and in the order things
        // happened. A file made once the index has an earlier one comes
        // after everything above, so when the index has that one too, the
        // watcher is through with the rest.
        for last in ["mark-last.txt", "mark-very-last.txt"] {
            make_files(&home, &[last])?;
            wait_until("the watcher takes the file in", || {
                held_by(&engine, &home).is_ok_and(|paths| paths.iter().any(|path| path == last))
            });
        }
        let watched = held_by(&engine, &home)?;
        assert_eq!(
            watched,
            [
                "fresh/mark.txt",
                "mark-last.txt",
                "mark-new.txt",
                "mark-very-last.txt",
                "mark.txt",
            ]
        );
        assert_eq!(watched, held(&home)?.0, "as a scan of the folder finds");
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    /// What a watcher reports of a file, as fff-search hands it over.
    fn reported(kind: WatchEventKind, path: &str, from: Option<&str>) -> WatchEvent {
        WatchEvent {
            path: path.into(),
            kind,
            from: from.map(PathBuf::from),
        }
    }

    fn no_roots() -> Arc<Engine> {
        Engine::new(EngineOptions {
            roots: Vec::new(),
            app_dirs: Vec::new(),
            db_dir: None,
            watch: false,
            search: Default::default(),
        })
    }

    #[test]
    fn a_search_is_told_which_changes_are_its_business() {
        let engine = no_roots();
        let base = Path::new("/home/me");
        engine.changes.reports(base.to_path_buf());
        let search = |query: &str| SearchRequest {
            query: query.into(),
            ..Default::default()
        };
        let lists_nothing = |_: &Path| false;
        let paths = |paths: &[&str]| Some(paths.iter().map(PathBuf::from).collect::<Vec<_>>());

        // A new file is the business of the searches that could list it.
        let new = "/home/me/Documents/Tax Return.pdf";
        engine
            .changes
            .note(base, &[reported(WatchEventKind::Created, new, None)]);
        assert_eq!(engine.changes().0, 1);
        let told = |req: &SearchRequest| engine.changes_for(req, 0..1, lists_nothing);
        assert_eq!(told(&search("tax")), paths(&[new]));
        assert_eq!(told(&search("budget")), paths(&[]));
        assert_eq!(
            told(&search("docu RETURN")),
            paths(&[new]),
            "words are looked for along the path, whatever their capitals"
        );
        assert_eq!(
            told(&search("home")),
            paths(&[]),
            "but not in the search location's own path"
        );
        assert_eq!(
            told(&search("k tax")),
            paths(&[new]),
            "and a lone letter beside a longer word isn't looked for at all"
        );
        assert_eq!(told(&search("k")), paths(&[]), "alone, it is");
        assert_eq!(
            told(&search(r#""Tax Return" *.pdf !draft"#)),
            paths(&[new]),
            "a phrase's words are words, and filters are left to the search"
        );
        assert_eq!(told(&search("*.png")), paths(&[new]), "no words to go by");
        let of_kind = |kind| SearchRequest {
            kind,
            ..search("tax")
        };
        assert_eq!(told(&of_kind(KindFilter::Document)), paths(&[new]));
        assert_eq!(told(&of_kind(KindFilter::Image)), paths(&[]));
        assert_eq!(
            told(&of_kind(KindFilter::Folder)),
            paths(&[new]),
            "a folder it is in may be new too"
        );
        let within = |scope: &str| SearchRequest {
            scope: Some(scope.into()),
            ..search("tax")
        };
        assert_eq!(told(&within("/home/me/Documents")), paths(&[new]));
        assert_eq!(told(&within("/home/me/Pictures")), paths(&[]));
        assert_eq!(
            told(&within("/Users/me/Pictures")),
            paths(&[new]),
            "a folder spelled another way than the index's paths may hold it"
        );
        // A folder that a search found in the index under another name than
        // it was given by holds what is under that name.
        let searched_as = |given: &str, searched: Option<&str>| {
            let searched = searched.map(Path::new);
            engine.changes.searched_as(Path::new(given), searched);
        };
        let link = "/home/me/Pictures/Scans";
        assert_eq!(told(&within(link)), paths(&[]));
        searched_as(link, Some("/home/me/Documents"));
        assert_eq!(told(&within(link)), paths(&[new]));
        searched_as("/home/me/Documents", Some("/home/me/Pictures"));
        assert_eq!(told(&within("/home/me/Documents")), paths(&[]));
        // Until a search finds it under the name it is given by.
        searched_as("/home/me/Documents", None);
        assert_eq!(told(&within("/home/me/Documents")), paths(&[new]));
        // Only the folders of the last few searches are kept.
        for n in 0..RESPELLED_KEPT {
            searched_as(&format!("/home/me/link {n}"), Some("/home/me/Documents"));
        }
        assert_eq!(told(&within("/home/me/link 0")), paths(&[new]));
        assert_eq!(
            told(&within(link)),
            paths(&[]),
            "one that isn't kept is taken as it was given"
        );
        assert_eq!(
            engine.changes_for(&search("tax"), 0..1, |path| path == Path::new(new)),
            paths(&[]),
            "a file the search lists already is nothing new to it"
        );

        // A file that went is the business of the search that lists it, or a
        // folder it was in.
        let old = "/home/me/Documents/2019/old.txt";
        engine
            .changes
            .note(base, &[reported(WatchEventKind::Removed, old, None)]);
        let told = |lists: &dyn Fn(&Path) -> bool| engine.changes_for(&search("tax"), 1..2, lists);
        assert_eq!(told(&|path| path == Path::new(old)), paths(&[old]));
        assert_eq!(
            told(&|path| path == Path::new("/home/me/Documents")),
            paths(&[old])
        );
        assert_eq!(told(&lists_nothing), paths(&[]));

        // A renamed file went from one place and came to another.
        let renamed = "/home/me/Documents/Taxes.pdf";
        engine.changes.note(
            base,
            &[reported(WatchEventKind::Renamed, renamed, Some(new))],
        );
        assert_eq!(
            engine.changes_for(&search("taxes"), 2..3, |path| path == Path::new(new)),
            paths(&[new, renamed])
        );
        assert_eq!(
            engine.changes_for(&search("taxes"), 0..3, lists_nothing),
            paths(&[renamed]),
            "of the three changes, the one that matters"
        );
        assert_eq!(
            engine.changes_for(&search("taxes"), 3..3, lists_nothing),
            paths(&[])
        );
        // The folder it was renamed in still has it, so that one hasn't gone
        // with it. A folder it was moved out of may have.
        let lists_documents = |path: &Path| path == Path::new("/home/me/Documents");
        assert_eq!(
            engine.changes_for(&search("budget"), 2..3, lists_documents),
            paths(&[])
        );
        let moved = "/home/me/Archive/Taxes.pdf";
        engine.changes.note(
            base,
            &[reported(WatchEventKind::Renamed, moved, Some(renamed))],
        );
        assert_eq!(
            engine.changes_for(&search("budget"), 3..4, lists_documents),
            paths(&[renamed])
        );

        // Only so many are kept by path. Asked about more, the answer is
        // that anything may have changed.
        let many: Vec<WatchEvent> = (0..=CHANGES_KEPT)
            .map(|n| reported(WatchEventKind::Created, &format!("/home/me/{n}.txt"), None))
            .collect();
        engine.changes.note(base, &many);
        let (listed, _) = engine.changes();
        assert_eq!(listed, 4 + many.len() as u64);
        let kept = listed - CHANGES_KEPT as u64;
        let told = |numbers| engine.changes_for(&search("txt"), numbers, lists_nothing);
        assert_eq!(told(4..listed), None);
        assert_eq!(told(kept - 1..listed), None);
        assert_eq!(
            told(kept..listed).map(|paths| paths.len()),
            Some(CHANGES_KEPT)
        );
        assert_eq!(
            told(listed - 1..listed),
            paths(&[&format!("/home/me/{CHANGES_KEPT}.txt")])
        );
    }

    #[test]
    fn a_new_file_is_a_searchs_business_however_its_name_stores_an_accent() {
        let engine = no_roots();
        let base = Path::new("/home/me");
        engine.changes.reports(base.to_path_buf());
        // The accents apart from their letters, as macOS stores them.
        let new = "/home/me/Documents/Re\u{301}sume\u{301}.pdf";
        engine
            .changes
            .note(base, &[reported(WatchEventKind::Created, new, None)]);
        let told = |query: &str| {
            let search = SearchRequest {
                query: query.into(),
                ..Default::default()
            };
            engine.changes_for(&search, 0..1, |_| false)
        };
        let it = Some(vec![PathBuf::from(new)]);

        assert_eq!(told("r\u{e9}sum\u{e9}"), it, "typed as one character each");
        assert_eq!(told("re\u{301}sume\u{301}"), it);
        assert_eq!(told("docu RESUME"), it, "and typed without them");
        assert_eq!(told("r\u{e8}sum\u{e8}"), Some(Vec::new()), "other accents");
    }

    #[test]
    fn a_rescan_counts_as_a_change_to_everything() {
        let engine = no_roots();
        let base = Path::new("/home/me");
        let search = SearchRequest {
            query: "notes".into(),
            ..Default::default()
        };
        engine.changes.note(
            base,
            &[reported(
                WatchEventKind::Created,
                "/home/me/notes.txt",
                None,
            )],
        );
        assert_eq!(engine.changes(), (1, 1));
        engine.rescan();
        assert_eq!(engine.changes(), (2, 2));
        assert_eq!(engine.changes_for(&search, 0..2, |_| false), None);
        assert_eq!(engine.changes_for(&search, 1..2, |_| false), None);
        assert_eq!(engine.changes_for(&search, 2..2, |_| false), Some(vec![]));

        // A watcher asks for a rescan of its own when it loses track.
        engine
            .changes
            .note(base, &[reported(WatchEventKind::Rescan, "/home/me", None)]);
        assert_eq!(engine.changes(), (3, 3));
        assert_eq!(engine.changes_for(&search, 2..3, |_| false), None);
        engine.changes.note(
            base,
            &[reported(
                WatchEventKind::Created,
                "/home/me/more notes.txt",
                None,
            )],
        );
        assert_eq!(
            engine.changes_for(&search, 3..4, |_| false),
            Some(vec![PathBuf::from("/home/me/more notes.txt")])
        );
    }

    #[test]
    fn what_the_engine_forgets_and_remembers_counts_as_a_change()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("fff-engine-own-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let root = dir.join("root");
        let away = dir.join("away");
        std::fs::create_dir_all(root.join("folder"))?;
        std::fs::create_dir_all(&away)?;
        for file in ["notes.txt", "kept.txt", "folder/inner.txt"] {
            std::fs::write(root.join(file), "1")?;
        }
        // Nothing watches, so nothing else says what comes and goes.
        let engine = engine_on(&root, false)?;
        let search = |query: &str| SearchRequest {
            query: query.into(),
            limit: 10,
            ..Default::default()
        };
        let (notes, kept) = (search("notes"), search("kept"));
        let found = engine.search(&notes).hits;
        let shown: Vec<PathBuf> = found.into_iter().map(|hit| hit.entry.path).collect();
        assert_eq!(shown.len(), 1);
        // What a search is told of the changes since the first `seen`.
        let told = |req: &SearchRequest, seen: u64, lists: bool| {
            let (now, _) = engine.changes();
            engine.changes_for(req, seen..now, |path| {
                lists && shown.iter().any(|s| s == path)
            })
        };

        // A file that went is the business of the search that lists it.
        let leaving = Leaving::note([root.join("notes.txt")]);
        std::fs::rename(root.join("notes.txt"), away.join("notes.txt"))?;
        assert_eq!(engine.changes(), (0, 0));
        assert_eq!(engine.forget(&leaving.gone()), 1);
        assert_eq!(engine.changes(), (1, 1), "Recents showed it too");
        assert_eq!(told(&notes, 0, true), Some(shown.clone()));
        assert_eq!(told(&kept, 0, false), Some(vec![]), "and of no other");

        // One that came back is the business of the search that could.
        std::fs::rename(away.join("notes.txt"), root.join("notes.txt"))?;
        assert_eq!(engine.remember(&[root.join("notes.txt")]), 1);
        assert_eq!(engine.changes(), (2, 2));
        assert_eq!(told(&notes, 1, false), Some(shown.clone()));
        assert_eq!(told(&kept, 1, false), Some(vec![]));

        // A folder takes its files with it, whichever they were.
        let leaving = Leaving::note([root.join("folder")]);
        std::fs::rename(root.join("folder"), away.join("folder"))?;
        assert_eq!(engine.forget(&leaving.gone()), 1);
        assert_eq!(engine.changes(), (3, 3));
        assert_eq!(
            told(&kept, 2, false),
            None,
            "any search may have listed one"
        );
        std::fs::rename(away.join("folder"), root.join("folder"))?;
        assert_eq!(engine.remember(&[root.join("folder")]), 1);
        assert_eq!(engine.changes(), (4, 4));
        let inner = engine.search(&search("inner")).hits;
        assert_eq!(inner.len(), 1);
        assert_eq!(
            told(&search("inner"), 3, false),
            Some(vec![inner[0].entry.path.clone()])
        );

        // What no index held changes nothing.
        let leaving = Leaving::note([root.join("never.txt"), dir.join("elsewhere")]);
        assert_eq!(engine.forget(&leaving.gone()), 0);
        assert_eq!(engine.remember(&[root.join("kept.txt")]), 0);
        assert_eq!(engine.changes(), (4, 4));
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn a_file_the_watcher_reports_is_left_for_it_to_count() -> Result<(), Box<dyn std::error::Error>>
    {
        let dir = std::env::temp_dir().join(format!("fff-engine-left-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("folder"))?;
        for file in ["file.txt", "folder/inner.txt"] {
            std::fs::write(dir.join(file), "1")?;
        }
        let engine = engine_on(&dir, false)?;
        // As once the index's watcher reports to the engine.
        let root = engine
            .read_indexes()
            .roots
            .first()
            .cloned()
            .ok_or("the engine has no root")?;
        *root.followed.lock().map_err(|err| err.to_string())? = true;

        let leaving = Leaving::note([dir.join("file.txt")]);
        std::fs::remove_file(dir.join("file.txt"))?;
        assert_eq!(engine.forget(&leaving.gone()), 1);
        assert_eq!(engine.changes(), (0, 0), "the watcher will report it");

        // It finds nothing left to report of a folder the index let go of.
        let leaving = Leaving::note([dir.join("folder")]);
        std::fs::remove_dir_all(dir.join("folder"))?;
        assert_eq!(engine.forget(&leaving.gone()), 1);
        assert_eq!(engine.changes(), (1, 1));
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn what_comes_back_where_a_watcher_takes_it_in_is_counted()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("fff-engine-returned-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let root = dir.join("root");
        std::fs::create_dir_all(root.join("folder"))?;
        for file in ["root/file.txt", "root/folder/inner.txt", "outside.txt"] {
            std::fs::write(dir.join(file), "1")?;
        }
        // Its index is left to its watcher, which nothing here sets off.
        let engine = engine_on(&root, true)?;
        let search = |query: &str| SearchRequest {
            query: query.into(),
            limit: 10,
            ..Default::default()
        };
        // How many of the changes since the first `seen` are a search's.
        let told = |query: &str, seen: u64| {
            let (now, _) = engine.changes();
            let matter = engine.changes_for(&search(query), seen..now, |_| false);
            matter.map(|paths| paths.len())
        };

        assert_eq!(engine.remember(&[root.join("file.txt")]), 0);
        assert_eq!(engine.changes(), (1, 1));
        assert_eq!(told("file", 0), Some(1), "the search that could list it");
        assert_eq!(told("inner", 0), Some(0));

        // A folder brings back whichever files it holds.
        assert_eq!(engine.remember(&[root.join("folder")]), 0);
        assert_eq!(engine.changes(), (2, 2));
        assert_eq!(told("file", 1), None);

        // What isn't there, and what no index holds, changes nothing.
        let nowhere = [root.join("missing.txt"), dir.join("outside.txt")];
        assert_eq!(engine.remember(&nowhere), 0);
        assert_eq!(engine.changes(), (2, 2));

        // Once the watcher reports to the engine, it says which files a
        // folder brought back. A file alone it would call written to.
        let index = engine
            .read_indexes()
            .roots
            .first()
            .cloned()
            .ok_or("the engine has no root")?;
        *index.followed.lock().map_err(|err| err.to_string())? = true;
        assert_eq!(engine.remember(&[root.join("folder")]), 0);
        assert_eq!(engine.changes(), (2, 2));
        assert_eq!(engine.remember(&[root.join("file.txt")]), 0);
        assert_eq!(engine.changes(), (3, 3));
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn a_folder_that_left_or_came_back_is_told_apart_from_a_rescan()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("fff-engine-own-since-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (unwatched, watched) = (dir.join("unwatched"), dir.join("watched"));
        for root in [&unwatched, &watched] {
            std::fs::create_dir_all(root.join("folder"))?;
            std::fs::create_dir_all(root.join("many"))?;
            for file in ["file.txt", "folder/inner.txt"] {
                std::fs::write(root.join(file), "1")?;
            }
        }
        let many: Vec<PathBuf> = (0..=CHANGES_KEPT)
            .map(|n| unwatched.join(format!("many/{n}.txt")))
            .collect();
        for file in &many {
            std::fs::write(file, "1")?;
        }
        let engine = engine_on(&unwatched, false)?;
        let count = || engine.changes().0;

        // A file that went is told by its path, to the searches it concerns.
        let leaving = Leaving::note([unwatched.join("file.txt")]);
        std::fs::remove_file(unwatched.join("file.txt"))?;
        assert_eq!(engine.forget(&leaving.gone()), 1);
        assert_eq!(count(), 1);
        assert!(!engine.own_since(0));

        // A folder that went concerns them all, as a rescan does.
        let leaving = Leaving::note([unwatched.join("folder")]);
        std::fs::remove_dir_all(unwatched.join("folder"))?;
        assert_eq!(engine.forget(&leaving.gone()), 1);
        assert_eq!(count(), 2);
        assert!(engine.own_since(0));
        assert!(engine.own_since(1));
        assert!(!engine.own_since(2), "nothing was counted since");

        // So do more files than are kept by path.
        let leaving = Leaving::note(many.clone());
        for file in &many {
            std::fs::remove_file(file)?;
        }
        assert_eq!(engine.forget(&leaving.gone()), many.len());
        assert_eq!(count(), 3);
        assert!(engine.own_since(2));

        // A rescan that a watcher asks for is no doing of the engine's.
        let rescan = reported(WatchEventKind::Rescan, "/home/me", None);
        engine.changes.note(Path::new("/home/me"), &[rescan]);
        assert_eq!(count(), 4);
        assert!(!engine.own_since(3));

        // A folder that came back where a watcher takes its files in, and
        // doesn't report them to the engine.
        let engine = engine_on(&watched, true)?;
        assert_eq!(engine.remember(&[watched.join("folder")]), 0);
        assert_eq!(engine.changes().0, 1);
        assert!(engine.own_since(0));
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn recents_is_told_of_the_files_it_would_show() {
        let engine = no_roots();
        let base = Path::new("/home/me");
        let note = |kind, path: &str| engine.changes.note(base, &[reported(kind, path, None)]);
        let written = |path: &str| note(WatchEventKind::Modified, path);
        // The one file written to since the second count was `seen`.
        let only = |seen| engine.only_written_since(seen);
        let file = |path: &str| Some(PathBuf::from(path));

        written("/home/me/notes.txt");
        assert_eq!(engine.changes(), (0, 1), "no file came or went");
        written("/home/me/notes.txt");
        written("/home/me/notes.txt");
        assert_eq!(engine.changes(), (0, 3));
        assert_eq!(only(0), file("/home/me/notes.txt"), "over and over");
        assert_eq!(only(2), file("/home/me/notes.txt"));
        written("/home/me/todo.txt");
        assert_eq!(only(2), None, "two files were");
        assert_eq!(only(3), file("/home/me/todo.txt"));
        written("/home/me/notes.txt");
        assert_eq!(engine.changes(), (0, 5));
        assert_eq!(only(3), None);
        assert_eq!(only(4), file("/home/me/notes.txt"));

        // Recents leaves these out wherever they are.
        written("/home/me/.config/app/state.json");
        written("/home/me/Library/Safari/History.db");
        written("/home/me/Tools/Editor.app/Contents/Info.plist");
        assert_eq!(engine.changes(), (0, 5));
        assert_eq!(only(4), file("/home/me/notes.txt"));

        note(WatchEventKind::Created, "/home/me/new.txt");
        assert_eq!(engine.changes(), (1, 6));
        assert_eq!(only(5), None, "a file that came wasn't only written to");
        written("/home/me/new.txt");
        assert_eq!(engine.changes(), (1, 7));
        assert_eq!(only(5), None);
        assert_eq!(only(6), file("/home/me/new.txt"));
        note(WatchEventKind::Created, "/home/me/.cache/thumb.png");
        assert_eq!(engine.changes(), (2, 7), "a search may list a hidden file");
        assert_eq!(only(6), file("/home/me/new.txt"));
        note(WatchEventKind::Removed, "/home/me/new.txt");
        assert_eq!(engine.changes(), (3, 8));
        assert_eq!(only(7), None);

        written("/home/me/notes.txt");
        assert_eq!(only(8), file("/home/me/notes.txt"));
        engine.rescan();
        assert_eq!(only(8), None, "anything may have changed");
    }

    #[test]
    fn what_a_search_lists_is_among_the_changes_that_matter_to_it() {
        let dir = std::env::temp_dir().join(format!("fff-matter-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Docs/Notes")).unwrap();
        for file in [
            "Docs/Notes/Project Atlas.txt",
            "Docs/Notes/todo.md",
            "Docs/README.md",
            "Docs/a.png",
            "atlas.png",
            "Straße.txt",
        ] {
            std::fs::write(dir.join(file), "x").unwrap();
        }
        let engine = Engine::new(EngineOptions {
            roots: vec![dir.clone()],
            app_dirs: Vec::new(),
            db_dir: None,
            watch: false,
            search: Default::default(),
        });
        assert!(engine.wait_ready(Duration::from_secs(10)));
        let search = |query: &str, kind, scope: Option<&str>| SearchRequest {
            query: query.into(),
            kind,
            scope: scope.map(|folder| dir.join(folder)),
            limit: 50,
            ..Default::default()
        };
        let any = KindFilter::Any;
        let searches = [
            search("atlas", any, None),
            search("Project ATLAS", any, None),
            search(r#""Project Atlas""#, any, None),
            search("notes", KindFilter::Folder, None),
            search("notes/", any, None),
            search("/docs/ todo", any, None),
            search("*.md", any, None),
            search("a", any, None),
            search("q atlas", any, None),
            search("straße", any, None),
            search("", KindFilter::Image, None),
            search("atlas *.png", KindFilter::Image, None),
            search("readme", any, Some("Docs")),
            search("atlas", KindFilter::Document, Some("Docs/Notes")),
            // Folders that are in the index under other names than these.
            search("readme", any, Some("Docs/Notes/..")),
            search("atlas", KindFilter::Document, Some("Docs/../Docs/Notes")),
        ];
        for req in &searches {
            let hits = engine.search(req).hits;
            assert!(!hits.is_empty(), "{:?} lists something", req.query);
            for hit in hits {
                // As a watcher reports the item: a file by its own path, and
                // a folder by a file that is new in it.
                let path = match hit.entry.is_dir {
                    true => hit.entry.path.join("new.txt"),
                    false => hit.entry.path.clone(),
                };
                engine.report_change_for_test(None, Some(&path));
                let (listed, _) = engine.changes();
                let matter = engine.changes_for(req, listed - 1..listed, |_| false);
                assert_eq!(
                    matter.map(|paths| paths.len()),
                    Some(1),
                    "{:?} lists {}",
                    req.query,
                    hit.entry.path.display()
                );
            }
        }

        // The exception: a near miss with a typo, which a search lists for a
        // word that no result has as typed.
        let near = search("atlsa", any, None);
        let hits = engine.search(&near).hits;
        assert!(!hits.is_empty(), "typos are allowed");
        engine.report_change_for_test(None, Some(&hits[0].entry.path));
        let (listed, _) = engine.changes();
        assert_eq!(
            engine.changes_for(&near, listed - 1..listed, |_| false),
            Some(vec![])
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_index_reports_the_files_that_come_and_go() {
        let dir = std::env::temp_dir().join(format!("fff-follow-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("kept.txt"), "x").unwrap();
        let engine = Engine::new(EngineOptions {
            roots: vec![dir.clone()],
            app_dirs: Vec::new(),
            db_dir: None,
            watch: true,
            search: Default::default(),
        });
        assert!(engine.wait_ready(Duration::from_secs(10)));
        // A watcher answers in its own time, so each step is waited for.
        let wait_until = |what: &str, done: &dyn Fn() -> bool| {
            let deadline = Instant::now() + Duration::from_secs(30);
            while !done() {
                assert!(Instant::now() < deadline, "{what}");
                std::thread::sleep(Duration::from_millis(20));
            }
        };
        // fff-search starts watching once the index is finished.
        wait_until("the index reports its changes", &|| engine.follow_changes());
        assert!(engine.follow_changes(), "asking again changes nothing");
        let req = SearchRequest {
            query: "fresh".into(),
            limit: 10,
            ..Default::default()
        };
        let fresh = |path: &Path| display_name(path) == "fresh.txt";
        // Whether the search is told of `fresh.txt` among the changes since
        // the first `seen`. It lists the file when `listed` says so.
        let told = |seen: u64, listed: bool| {
            let (now, _) = engine.changes();
            let paths = engine.changes_for(&req, seen..now, |path| listed && fresh(path));
            paths.is_none_or(|paths| paths.iter().any(|path| fresh(path)))
        };

        let (before, recent) = engine.changes();
        std::fs::write(dir.join("fresh.txt"), "new").unwrap();
        wait_until("the new file is reported", &|| told(before, false));
        assert!(engine.changes().1 > recent, "Recents would show it");
        // The index has the file by the time its watcher reports it.
        assert_eq!(engine.search(&req).hits.len(), 1);

        // A file written to is news for Recents.
        let (_, recent) = engine.changes();
        std::fs::write(dir.join("kept.txt"), "more").unwrap();
        wait_until("the write is counted", &|| engine.changes().1 > recent);

        let (before, _) = engine.changes();
        std::fs::remove_file(dir.join("fresh.txt")).unwrap();
        wait_until("the file's removal is reported", &|| told(before, true));
        assert!(engine.search(&req).hits.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn quoted_phrases_come_out_of_the_query() {
        assert_eq!(
            split_quoted(r#""tax exemption" *.sql"#),
            ("tax exemption *.sql".into(), vec!["tax exemption".into()])
        );
        assert_eq!(
            split_quoted(r#"report "Q3"#),
            ("report Q3".into(), vec!["Q3".into()]),
            "an open quote runs to the end"
        );
        assert_eq!(
            split_quoted(r#"a "" b"#),
            ("a b".into(), Vec::<String>::new())
        );
        assert_eq!(
            split_quoted("plain"),
            ("plain".into(), Vec::<String>::new())
        );
    }

    #[test]
    fn globs_follow_the_letter_case_setting() {
        use SearchCase::*;
        assert_eq!(
            fold_glob_case("*tax* budget", Insensitive),
            "*[tT][aA][xX]* budget"
        );
        assert_eq!(
            fold_glob_case("*Tax*", Smart),
            "*Tax*",
            "a capital asks for case"
        );
        assert_eq!(fold_glob_case("*tax*", Smart), "*[tT][aA][xX]*");
        assert_eq!(fold_glob_case("*tax*", Sensitive), "*tax*");
        assert_eq!(fold_glob_case("*.pdf !*.log", Insensitive), "*.pdf !*.log");
        assert_eq!(
            fold_glob_case(r"!src/[ab]x\*", Insensitive),
            r"![sS][rR][cC]/[ab][xX]\*"
        );
    }

    #[test]
    fn words_are_searched_in_lowercase() {
        assert_eq!(
            fold_word_case("Main *.RS !Test /Src/ Docs/ Lib.rs:42 Git:Modified", true),
            "main *.RS !Test /src/ docs/ lib.rs:42 git:modified"
        );
        assert_eq!(
            fold_word_case("Main /Src/ Docs/", false),
            "main /Src/ Docs/",
            "folder filters ignore case as typed"
        );
        assert_eq!(
            fold_word_case(
                &fold_glob_case("*Tax* Budget", SearchCase::Insensitive),
                true
            ),
            "*[tT][aA][xX]* budget"
        );
        assert_eq!(fold_word_case("ÜBER Москва", true), "über москва");
        // Capitals fff-search can't match from lowercase: "İ" becomes two
        // characters and "Ⱥ" a longer one, "ϴ" becomes the lowercase of "Θ",
        // and "ℂ" has none.
        for word in ["İSTANBUL", "ȺBC", "ϴETA", "ℂOMPLEX"] {
            assert_eq!(fold_word_case(word, true), word);
        }
        assert_eq!(fold_word_case("İSTANBUL Notes", true), "İSTANBUL notes");
    }

    #[test]
    fn words_are_searched_as_typed_too() {
        let typed = "Main T *.RS !Test /Src/ Docs/ Lib.rs:42 Git:Modified";
        assert_eq!(
            words_as_typed(&fold_word_case(typed, true), typed),
            "Main t *.RS !Test /Src/ Docs/ lib.rs:42 git:modified",
            "but not a lone letter, or what may be a filter in lowercase"
        );
        assert_eq!(
            words_as_typed(&fold_word_case(typed, false), typed),
            "Main t *.RS !Test /Src/ Docs/ lib.rs:42 git:modified"
        );
        assert_eq!(words_as_typed("main tax", "main tax"), "main tax");
    }

    #[test]
    fn quoted_words_match_names_letter_for_letter() {
        let dir = std::env::temp_dir().join(format!("fff-exact-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for folder in ["tax", "token"] {
            std::fs::create_dir_all(dir.join(folder).join("exemption/coding")).unwrap();
        }
        std::fs::write(dir.join("TaxExemptionCertificate.object"), "").unwrap();
        std::fs::write(dir.join("TAX_EXEMPTION_CODE.sql"), "").unwrap();
        // Every letter of "taxexemptionc", in order, across the path.
        std::fs::write(dir.join("tax/exemption/coding/Handler.java"), "").unwrap();
        // Every letter of it as well, but the a and the x come last.
        std::fs::write(dir.join("token/exemption/coding/TaxHandler.java"), "").unwrap();
        let engine = Engine::new(EngineOptions {
            roots: vec![dir.clone()],
            app_dirs: Vec::new(),
            db_dir: None,
            watch: false,
            search: Default::default(),
        });
        assert!(engine.wait_ready(Duration::from_secs(10)));
        let names = |query: &str| {
            let mut names: Vec<String> = engine
                .search(&SearchRequest {
                    query: query.into(),
                    files_only: true,
                    limit: 50,
                    ..Default::default()
                })
                .hits
                .into_iter()
                .map(|h| h.entry.name)
                .collect();
            names.sort();
            names
        };
        let set_case = |case| {
            let mut settings = engine.search_settings();
            settings.case = case;
            engine.set_search_settings(settings);
        };

        assert_eq!(
            names("taxexemptionc"),
            [
                "Handler.java",
                "TAX_EXEMPTION_CODE.sql",
                "TaxExemptionCertificate.object"
            ],
            "fuzzy finds the gaps too, where the letters are in order"
        );
        assert_eq!(
            names(r#""taxexemptionc""#),
            ["TaxExemptionCertificate.object"]
        );
        assert_eq!(
            names(r#""tax_exemption" *.sql"#),
            ["TAX_EXEMPTION_CODE.sql"]
        );
        assert_eq!(
            names(r#""TaxExemption""#),
            ["TaxExemptionCertificate.object"]
        );
        set_case(SearchCase::Sensitive);
        assert_eq!(names(r#""taxexemption""#), Vec::<String>::new());
        assert_eq!(names("*TaxEx*"), ["TaxExemptionCertificate.object"]);
        assert_eq!(names("*taxex*"), Vec::<String>::new());
        set_case(SearchCase::Insensitive);
        assert_eq!(names("*taxex*"), ["TaxExemptionCertificate.object"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn folder_filters_narrow_searches_that_can_list_folders() {
        let dir = std::env::temp_dir().join(format!("fff-folder-filter-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // Only the first two are inside a folder named "notes".
        for file in [
            "notes/todo.txt",
            "notes/todo-items/first.md",
            "meeting-notes/todo-agenda.txt",
            "other/notes-todo.txt",
            "other/todo-archive/second.md",
            "Москва/todo-moscow.txt",
        ] {
            let path = dir.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        }
        let engine = Engine::new(EngineOptions {
            roots: vec![dir.clone()],
            app_dirs: Vec::new(),
            db_dir: None,
            watch: false,
            search: Default::default(),
        });
        assert!(engine.wait_ready(Duration::from_secs(10)));
        // The window's search, which leaves `files_only` off.
        let hits = |query: &str, kind: KindFilter, scope: Option<&str>| {
            let request = SearchRequest {
                query: query.into(),
                scope: scope.map(|folder| dir.join(folder)),
                kind,
                limit: 50,
                ..Default::default()
            };
            engine.search(&request).hits
        };
        let find = |query: &str, kind: KindFilter| {
            let mut names: Vec<String> = hits(query, kind, None)
                .into_iter()
                .map(|h| h.entry.name)
                .collect();
            names.sort();
            names
        };
        let in_notes = ["first.md", "todo-items", "todo.txt"];

        assert_eq!(find("/notes/ todo", KindFilter::Any), in_notes);
        assert_eq!(find("/NOTES/ todo", KindFilter::Any), in_notes);
        assert_eq!(
            find("todo /notes", KindFilter::Any),
            in_notes,
            "a slash at either end makes it one"
        );
        assert_eq!(
            find("todo notes/", KindFilter::Any),
            in_notes,
            "written at the end, it doesn't ask for folders only"
        );
        assert_eq!(
            find("todo notes/ !other/", KindFilter::Any),
            in_notes,
            "nor do two of them"
        );
        assert_eq!(
            find("todo !notes/", KindFilter::Any),
            [
                "notes-todo.txt",
                "second.md",
                "todo-agenda.txt",
                "todo-archive",
                "todo-moscow.txt"
            ],
            "only the folder named notes is left out"
        );
        assert_eq!(
            find("/notes/ *.md *.txt", KindFilter::Any),
            ["first.md", "todo.txt"],
            "extensions are still alternatives beside one"
        );
        assert_eq!(find("todo notes/", KindFilter::Folder), ["todo-items"]);
        assert_eq!(
            find("/notes/ todo", KindFilter::Document),
            ["first.md", "todo.txt"]
        );
        assert_eq!(
            find("first /notes/todo-items/", KindFilter::Any),
            ["first.md"],
            "folders in a row"
        );
        // The folder a filter names counts as inside it: it is listed with
        // what it holds, and left out with it.
        assert_eq!(
            find("items todo-items/", KindFilter::Any),
            ["first.md", "todo-items"]
        );
        assert_eq!(
            find("todo !todo-items/", KindFilter::Folder),
            ["todo-archive"]
        );
        // Beyond A to Z, a filter's letters are compared as they are typed.
        assert_eq!(find("todo /Москва/", KindFilter::Any), ["todo-moscow.txt"]);

        // A folder token that is the whole search is a word, and lists the
        // folders that match it.
        let alone = hits("notes/", KindFilter::Any, None);
        assert!(alone.iter().all(|h| h.entry.is_dir));
        assert!(alone.iter().any(|h| h.entry.name == "notes"));
        assert!(alone.iter().any(|h| h.entry.name == "meeting-notes"));
        // It is the whole search when one folder is searched as well, and
        // lists only folders there too.
        let scoped = hits("archive/", KindFilter::Any, Some("other"));
        assert!(scoped.iter().all(|h| h.entry.is_dir));
        assert!(scoped.iter().any(|h| h.entry.name == "todo-archive"));
        // A glob stays a glob with a slash at its end, where it matches
        // folders: here the ones right inside a folder that begins with
        // `oth`, since a `*` stops at a slash.
        assert_eq!(
            find("archive oth*/*/", KindFilter::Folder),
            ["todo-archive"]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn typos_can_be_turned_off() {
        let dir = std::env::temp_dir().join(format!("fff-typos-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("budget.txt"), "").unwrap();
        let engine = Engine::new(EngineOptions {
            roots: vec![dir.clone()],
            app_dirs: Vec::new(),
            db_dir: None,
            watch: false,
            search: Default::default(),
        });
        assert!(engine.wait_ready(Duration::from_secs(10)));
        let names = |query: &str| -> Vec<String> {
            engine
                .search(&SearchRequest {
                    query: query.into(),
                    files_only: true,
                    limit: 50,
                    ..Default::default()
                })
                .hits
                .into_iter()
                .map(|h| h.entry.name)
                .collect()
        };
        // "bduget" isn't "budget"'s letters in order: only a typo match.
        assert_eq!(names("bduget"), ["budget.txt"], "typos are allowed");
        let mut settings = engine.search_settings();
        settings.typos = false;
        engine.set_search_settings(settings);
        assert_eq!(names("bduget"), Vec::<String>::new());
        assert_eq!(names("bdgt"), ["budget.txt"], "gaps still match");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_typo_finds_only_near_misses() {
        let dir = std::env::temp_dir().join(format!("fff-near-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for file in [
            "budget.txt",
            // To fff-search as good a match for "bduget" as the budgets:
            // five of its six letters, in order.
            "debug-test.log",
            "notes.txt",
            "plans/report-budget.txt",
            "plans/statement.pdf",
            "Catalog/a.txt",
            "Catalog/b.txt",
        ] {
            let path = dir.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        }
        let engine = Engine::new(EngineOptions {
            roots: vec![dir.clone()],
            app_dirs: Vec::new(),
            db_dir: None,
            watch: false,
            search: Default::default(),
        });
        assert!(engine.wait_ready(Duration::from_secs(10)));
        let find = |query: &str, folder: Option<&str>, files_only: bool| {
            let request = SearchRequest {
                query: query.into(),
                scope: folder.map(|folder| dir.join(folder)),
                files_only,
                limit: 50,
                ..Default::default()
            };
            let hits = engine.search(&request).hits;
            let mut names: Vec<String> = hits.into_iter().map(|h| h.entry.name).collect();
            names.sort();
            names
        };
        let names = |query: &str| find(query, None, true);
        let budgets = ["budget.txt", "report-budget.txt"];
        let none = Vec::<String>::new();

        assert_eq!(names("bduget"), budgets, "two letters changed places");
        assert_eq!(names("budjet"), budgets, "a wrong letter");
        assert_eq!(names("budgget"), budgets, "a letter too many");
        assert_eq!(names("bvdjet"), none, "two typos in six letters");
        assert_eq!(names("sttaemnet"), ["statement.pdf"], "two in nine");
        // fff-search takes any name with an x, a q or a z for a match.
        assert_eq!(names("xqz"), none);
        // Only the word with the typo has to be spelled in one place.
        assert_eq!(names("rpt bduget"), ["report-budget.txt"]);
        assert_eq!(names("nts bduget"), none);
        // That place can be a folder's name, as for a word spelled right.
        assert_eq!(names("catlaog"), ["a.txt", "b.txt"]);
        // The window's search, which lists folders too.
        assert_eq!(find("catlaog", None, false), ["Catalog", "a.txt", "b.txt"]);
        assert_eq!(find("bduget", None, false), budgets);
        // The name of the folder that is searched isn't one: fff-search
        // finds "catalog" there for every file in the folder.
        assert_eq!(find("catalog", Some("Catalog"), true), none);

        let mut settings = engine.search_settings();
        settings.typos = false;
        engine.set_search_settings(settings);
        for query in ["bduget", "budjet", "budgget", "sttaemnet", "rpt bduget"] {
            assert_eq!(names(query), none, "{query}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_typo_finds_what_was_meant_beside_letters_that_are_only_in_order() {
        let dir = std::env::temp_dir().join(format!("fff-beside-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for file in [
            "finance/budget.xlsx",
            // Between their folders and their names, these have the letters
            // of a misspelled word in order by accident: b, d, u, g, e, t
            // and b, u, d, g, e, t, t in the first, b, u, d, j, e, t in the
            // second, and m, i, a, n in the third.
            "build/debug/target.txt",
            "build/jobs/secrets.txt",
            "media/plan.txt",
            "src/main.rs",
            "Many/a.bin",
            "Many/b.bin",
            "notes.txt",
            "drafts/ntoes.md",
        ] {
            let path = dir.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        }
        let engine = Engine::new(EngineOptions {
            roots: vec![dir.clone()],
            app_dirs: Vec::new(),
            db_dir: None,
            watch: false,
            search: Default::default(),
        });
        assert!(engine.wait_ready(Duration::from_secs(10)));
        let find = |query: &str, files_only: bool| {
            let request = SearchRequest {
                query: query.into(),
                files_only,
                limit: 50,
                ..Default::default()
            };
            let hits = engine.search(&request).hits;
            hits.into_iter().map(|h| h.entry.name).collect::<Vec<_>>()
        };
        let names = |query: &str| find(query, true);

        // The name that was meant is listed, ahead of the accident.
        let meant = ["budget.xlsx", "target.txt"];
        assert_eq!(names("bduget"), meant, "two letters changed places");
        assert_eq!(names("budgett"), meant, "a letter too many");
        assert_eq!(
            names("budjet"),
            ["budget.xlsx", "secrets.txt"],
            "a wrong one"
        );
        // A word that lacks a letter is in the name with its letters in
        // order, which takes no typo to find.
        assert_eq!(names("budgt"), meant, "a letter missing");
        // One typo in four letters is too little to rank a name ahead of
        // the accident by. A near miss in a name still comes before the
        // ones in a folder's name.
        let mut mian = names("mian");
        assert_eq!(mian.len(), 4, "{mian:?}");
        mian[2..].sort();
        assert_eq!(mian, ["plan.txt", "main.rs", "a.bin", "b.bin"]);
        // The window's search, which lists folders too. The folder has the
        // near miss in its own name, and what is in it still comes last.
        assert_eq!(find("bduget", false), meant);
        let mut mian = find("mian", false);
        assert_eq!(mian.len(), 5, "{mian:?}");
        mian[..3].sort();
        mian[3..].sort();
        assert_eq!(mian, ["Many", "main.rs", "plan.txt", "a.bin", "b.bin"]);
        // A word of three letters has no near misses: only the first file
        // in Many has an m, an n and an a in order.
        assert_eq!(names("mna"), ["a.bin"]);

        // A word that a result has as typed is taken as spelled right, and
        // brings no near misses, whichever of two names it is.
        assert_eq!(names("budget"), meant);
        assert_eq!(names("notes"), ["notes.txt"]);
        assert_eq!(names("ntoes"), ["ntoes.md"]);

        let mut settings = engine.search_settings();
        settings.typos = false;
        engine.set_search_settings(settings);
        assert_eq!(names("bduget"), ["target.txt"]);
        assert_eq!(names("budjet"), ["secrets.txt"]);
        assert_eq!(names("mian"), ["plan.txt"]);
        assert_eq!(names("notes"), ["notes.txt"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_a_word_that_no_result_has_as_typed_brings_near_misses() {
        let dir = std::env::temp_dir().join(format!("fff-one-word-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for file in [
            // "reports" as typed, and by accident the letters of "bduget"
            // in order.
            "reports/build/debug/target.txt",
            // "reports" as typed, and a near miss of "bduget".
            "reports/budget.xlsx",
            // A near miss of each.
            "reprots/budget.csv",
        ] {
            let path = dir.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        }
        let engine = Engine::new(EngineOptions {
            roots: vec![dir.clone()],
            app_dirs: Vec::new(),
            db_dir: None,
            watch: false,
            search: Default::default(),
        });
        assert!(engine.wait_ready(Duration::from_secs(10)));
        let names = |query: &str| {
            let request = SearchRequest {
                query: query.into(),
                files_only: true,
                limit: 50,
                ..Default::default()
            };
            let hits = engine.search(&request).hits;
            let mut names: Vec<String> = hits.into_iter().map(|h| h.entry.name).collect();
            names.sort();
            names
        };

        // The first file shows that "reports" is spelled right, so only
        // "bduget" may be a near miss.
        assert_eq!(names("reports bduget"), ["budget.xlsx", "target.txt"]);
        // Nothing has both of these with their letters in order, so either
        // may be one.
        let all = ["budget.csv", "budget.xlsx", "target.txt"];
        assert_eq!(names("reprots bduget"), all);

        let mut settings = engine.search_settings();
        settings.typos = false;
        engine.set_search_settings(settings);
        assert_eq!(names("reports bduget"), ["target.txt"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_name_that_stores_an_accent_apart_is_found_by_the_letter_typed() {
        let dir = std::env::temp_dir().join(format!("fff-apart-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // The first of each two as macOS stores it, the letter and then its
        // accent, and the second with the two as one character. The last
        // is a Korean name stored as the parts of its syllables.
        for file in [
            "sen\u{303}or.txt",
            "Se\u{f1}or Lopez.txt",
            "Re\u{301}sume\u{301}.pdf",
            "r\u{e9}sum\u{e9}-2024.pdf",
            "Mu\u{308}nchen/karte.png",
            "u\u{308}bung.txt",
            "\u{fc}ber.txt",
            "senior.txt",
            "notes.txt",
            "\u{1112}\u{1161}\u{11ab}\u{1100}\u{1173}\u{11af}.txt",
        ] {
            let path = dir.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        }
        let engine = Engine::new(EngineOptions {
            roots: vec![dir.clone()],
            app_dirs: Vec::new(),
            db_dir: None,
            watch: false,
            search: Default::default(),
        });
        assert!(engine.wait_ready(Duration::from_secs(10)));
        let hits = |query: &str, files_only: bool| {
            let request = SearchRequest {
                query: query.into(),
                files_only,
                limit: 50,
                ..Default::default()
            };
            engine.search(&request).hits
        };
        // The names in one spelling, whichever way the disk gives them back.
        let find = |query: &str, files_only: bool| {
            let mut names: Vec<String> = hits(query, files_only)
                .iter()
                .map(|h| composed(&h.entry.name).into_owned())
                .collect();
            names.sort();
            names
        };
        let names = |query: &str| find(query, true);
        let senors = ["Se\u{f1}or Lopez.txt", "se\u{f1}or.txt"];
        let resumes = ["R\u{e9}sum\u{e9}.pdf", "r\u{e9}sum\u{e9}-2024.pdf"];

        // The names have the words whatever the setting: no typo is needed.
        for typos in [true, false] {
            let mut settings = engine.search_settings();
            settings.typos = typos;
            engine.set_search_settings(settings);
            // As a keyboard types them: one character.
            assert_eq!(names("se\u{f1}or"), senors, "typos: {typos}");
            assert_eq!(names("r\u{e9}sum\u{e9}"), resumes, "typos: {typos}");
            assert_eq!(names("R\u{e9}sum\u{e9}"), resumes, "with its capital");
            // As a name copied out of Finder has them.
            assert_eq!(names("sen\u{303}or"), senors, "typos: {typos}");
            assert_eq!(names("re\u{301}sume\u{301}"), resumes);
            // A quoted word is in a name letter for letter, and the letter
            // is the same one in either spelling.
            assert_eq!(names("\"se\u{f1}or\""), senors, "typos: {typos}");
            assert_eq!(names("\"sen\u{303}or\""), senors);
            // In a folder's name, and with folders among the results.
            assert_eq!(names("m\u{fc}nchen"), ["karte.png"], "typos: {typos}");
            assert_eq!(find("m\u{fc}nchen", false), ["M\u{fc}nchen", "karte.png"]);
            // The folder is found without its accent too, as the next test
            // finds files.
            assert_eq!(find("munchen", false), ["M\u{fc}nchen", "karte.png"]);
            assert_eq!(names("\u{d55c}\u{ae00}"), ["\u{d55c}\u{ae00}.txt"]);
            // One letter is looked for in the names, and not in the folders
            // they are in, as any one letter is.
            let umlauts = ["\u{fc}ber.txt", "\u{fc}bung.txt"];
            assert_eq!(names("\u{fc}"), umlauts, "typos: {typos}");
            assert_eq!(names("u\u{308}"), umlauts, "typos: {typos}");
            assert_eq!(
                find("\u{fc}", false),
                ["M\u{fc}nchen", "\u{fc}ber.txt", "\u{fc}bung.txt"]
            );
            // What a search leaves out stays out, in either spelling.
            assert_eq!(names("se\u{f1}or !lopez"), ["se\u{f1}or.txt"]);
            assert_eq!(
                names("*.txt !\u{fc}b"),
                [
                    "Se\u{f1}or Lopez.txt",
                    "notes.txt",
                    "senior.txt",
                    "se\u{f1}or.txt",
                    "\u{d55c}\u{ae00}.txt"
                ],
                "typos: {typos}"
            );
            // A glob and a folder filter have a letter in either spelling.
            // The globs have a capital, so they are matched case for case.
            assert_eq!(names("*R\u{e9}sum\u{e9}*"), ["R\u{e9}sum\u{e9}.pdf"]);
            assert_eq!(names("*Sen\u{303}or*"), ["Se\u{f1}or Lopez.txt"]);
            assert_eq!(names("/m\u{fc}nchen/ karte"), ["karte.png"]);
            // A name in ASCII has one spelling, and is held to it.
            assert_eq!(names("senior"), ["senior.txt"]);
            assert_eq!(names("xqz"), Vec::<String>::new());
        }

        // What is lit of a name is the word where the name has it, in the
        // name as it is stored.
        for hit in hits("se\u{f1}or", true) {
            let name = &hit.entry.name;
            let lit: String = hit.highlights.iter().map(|&(a, b)| &name[a..b]).collect();
            assert_eq!(as_compared(&lit), "se\u{f1}or", "{name:?}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_word_typed_without_accents_finds_the_names_that_have_them() {
        let dir = std::env::temp_dir().join(format!("fff-plain-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // Accents stored apart from their letters, as macOS stores them, and
        // as one character with them.
        for file in [
            "sen\u{303}or.txt",
            "Se\u{f1}or Lopez.txt",
            "senor.txt",
            "senior.txt",
            "Re\u{301}sume\u{301}.pdf",
            "r\u{e9}sum\u{e9}-2024.pdf",
            "resume.pdf",
            "Bjo\u{308}rk - Jo\u{301}ga.mp3",
            // To fff-search a match for a misspelled "björk" as well.
            "\u{dc}berblick.md",
            "\u{391}\u{3b8}\u{3ae}\u{3bd}\u{3b1}.txt",
            // Alphabets whose letters are spelled one way.
            "\u{41c}\u{43e}\u{441}\u{43a}\u{432}\u{430} 2024.txt",
            "\u{6771}\u{4eac}.txt",
            "notes.txt",
        ] {
            std::fs::write(dir.join(file), "").unwrap();
        }
        let engine = Engine::new(EngineOptions {
            roots: vec![dir.clone()],
            app_dirs: Vec::new(),
            db_dir: None,
            watch: false,
            search: Default::default(),
        });
        assert!(engine.wait_ready(Duration::from_secs(10)));
        // The names in one spelling, whichever way the disk gives them back.
        let listed = |query: &str| {
            let request = SearchRequest {
                query: query.into(),
                files_only: true,
                limit: 50,
                ..Default::default()
            };
            let hits = engine.search(&request).hits;
            hits.iter()
                .map(|h| composed(&h.entry.name).into_owned())
                .collect::<Vec<_>>()
        };
        let names = |query: &str| {
            let mut names = listed(query);
            names.sort();
            names
        };
        let set_typos = |typos: bool| {
            let mut settings = engine.search_settings();
            settings.typos = typos;
            engine.set_search_settings(settings);
        };
        let none = Vec::<String>::new();
        let moscow = "\u{41c}\u{43e}\u{441}\u{43a}\u{432}\u{430} 2024.txt";

        for typos in [true, false] {
            set_typos(typos);
            assert_eq!(
                names("senor"),
                [
                    "Se\u{f1}or Lopez.txt",
                    "senior.txt",
                    "senor.txt",
                    "se\u{f1}or.txt"
                ],
                "typos: {typos}"
            );
            assert_eq!(listed("senor")[0], "senor.txt", "as typed comes first");
            assert_eq!(
                names("resume"),
                [
                    "R\u{e9}sum\u{e9}.pdf",
                    "resume.pdf",
                    "r\u{e9}sum\u{e9}-2024.pdf"
                ],
                "typos: {typos}"
            );
            assert_eq!(listed("resume")[0], "resume.pdf", "as typed comes first");
            // Greek, typed without the mark its capital goes without.
            assert_eq!(
                names("\u{3b1}\u{3b8}\u{3b7}\u{3bd}\u{3b1}"),
                ["\u{391}\u{3b8}\u{3ae}\u{3bd}\u{3b1}.txt"]
            );
            // A word in another alphabet is found by its own letters.
            assert_eq!(
                names("\u{43c}\u{43e}\u{441}\u{43a}\u{432}\u{430}"),
                [moscow],
                "typos: {typos}"
            );
            assert_eq!(
                names("\u{6771}\u{4eac}"),
                ["\u{6771}\u{4eac}.txt"],
                "typos: {typos}"
            );
            // A word typed with an accent is for the names that have it.
            assert_eq!(
                names("se\u{f1}or"),
                ["Se\u{f1}or Lopez.txt", "se\u{f1}or.txt"],
                "typos: {typos}"
            );
            assert_eq!(names("r\u{e8}sum\u{e8}"), none, "not for another accent");
            // A quoted word is letter for letter.
            assert_eq!(names("\"senor\""), ["senor.txt"]);
            // One letter is looked for in the same way.
            assert_eq!(
                names("n"),
                [
                    "Se\u{f1}or Lopez.txt",
                    "notes.txt",
                    "senior.txt",
                    "senor.txt",
                    "se\u{f1}or.txt"
                ],
                "typos: {typos}"
            );
            assert_eq!(names("\u{f1}"), ["Se\u{f1}or Lopez.txt", "se\u{f1}or.txt"]);
        }

        // A typo in such a word is one typo, as in any other.
        set_typos(true);
        assert_eq!(names("bjrok"), ["Bj\u{f6}rk - J\u{f3}ga.mp3"]);
        assert_eq!(names("bjr\u{f6}k"), ["Bj\u{f6}rk - J\u{f3}ga.mp3"]);
        assert_eq!(
            names("r\u{e9}smu\u{e9}"),
            ["R\u{e9}sum\u{e9}.pdf", "r\u{e9}sum\u{e9}-2024.pdf"]
        );
        // Two letters that changed places, in another alphabet.
        let misspelled = "\u{43c}\u{441}\u{43e}\u{43a}\u{432}\u{430}";
        assert_eq!(names(misspelled), [moscow]);
        set_typos(false);
        for query in ["bjrok", "bjr\u{f6}k", "r\u{e9}smu\u{e9}", misspelled] {
            assert_eq!(names(query), none, "{query}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn names_rank_alike_however_they_store_their_accents() {
        let dir = std::env::temp_dir().join(format!("fff-ranked-apart-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // A Korean word of four syllables and a French one. Of the Korean
        // names, the one that is the word has each syllable as one
        // character, and the two with more to them are stored as macOS
        // stores them, a syllable as its parts. The French names are the
        // other way round: the one that is the word has each accent after
        // its letter. The last two have the same word in the same place.
        let korean = "\u{d55c}\u{ae00}\u{bb38}\u{c11c}";
        let korean_apart = "\u{1112}\u{1161}\u{11ab}\u{1100}\u{1173}\u{11af}\
                            \u{1106}\u{116e}\u{11ab}\u{1109}\u{1165}";
        for file in [
            format!("{korean}.txt"),
            format!("{korean_apart} \u{110e}\u{1169}\u{110b}\u{1161}\u{11ab}.txt"),
            format!("\u{1109}\u{1162} {korean_apart}.txt"),
            "re\u{301}sume\u{301}.pdf".to_string(),
            "r\u{e9}sum\u{e9} draft.pdf".to_string(),
            "my r\u{e9}sum\u{e9}.pdf".to_string(),
            "se\u{f1}or a.txt".to_string(),
            "sen\u{303}or b.txt".to_string(),
        ] {
            std::fs::write(dir.join(file), "").unwrap();
        }
        let engine = Engine::new(EngineOptions {
            roots: vec![dir.clone()],
            app_dirs: Vec::new(),
            db_dir: None,
            watch: false,
            search: Default::default(),
        });
        assert!(engine.wait_ready(Duration::from_secs(10)));
        // The names in one spelling, whichever way the disk gives them back,
        // each with its score.
        let listed = |query: &str| {
            let request = SearchRequest {
                query: query.into(),
                files_only: true,
                limit: 50,
                ..Default::default()
            };
            let hits = engine.search(&request).hits;
            hits.iter()
                .map(|h| (composed(&h.entry.name).into_owned(), h.score))
                .collect::<Vec<_>>()
        };
        let names = |query: &str| -> Vec<String> {
            listed(query).into_iter().map(|(name, _)| name).collect()
        };

        // The name that is the word comes first, then the one that begins
        // with it, as they do when every name is stored the same way.
        // fff-search scores the Korean names stored apart far higher, for
        // the seven characters more that the word has in their spelling,
        // which would count for more than being the word does.
        for typed in [korean, korean_apart] {
            assert_eq!(
                names(typed),
                [
                    "\u{d55c}\u{ae00}\u{bb38}\u{c11c}.txt",
                    "\u{d55c}\u{ae00}\u{bb38}\u{c11c} \u{cd08}\u{c548}.txt",
                    "\u{c0c8} \u{d55c}\u{ae00}\u{bb38}\u{c11c}.txt"
                ],
                "{typed}"
            );
        }
        for typed in ["r\u{e9}sum\u{e9}", "re\u{301}sume\u{301}"] {
            assert_eq!(
                names(typed),
                [
                    "r\u{e9}sum\u{e9}.pdf",
                    "r\u{e9}sum\u{e9} draft.pdf",
                    "my r\u{e9}sum\u{e9}.pdf"
                ],
                "{typed}"
            );
        }
        // Two names that match alike score alike, to within the few points
        // of fff-search's bonuses that don't go by the length of the word.
        // As fff-search scores them they are 14 points apart.
        for typed in ["se\u{f1}or", "sen\u{303}or"] {
            let found = listed(typed);
            let [(_, a), (_, b)] = found[..] else {
                panic!("{found:?}");
            };
            assert!((a - b).abs() <= 5, "{found:?}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_lone_letter_beside_longer_words_isnt_looked_for() {
        let dir = std::env::temp_dir().join(format!("fff-letter-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // Of the files with "budget" or ".csv" in their paths, only the last
        // two have an "a" there as well.
        for file in [
            "Pictures/photo 1.jpg",
            "Pictures/photo 2.jpg",
            "Desktop/Budget.csv",
            "Documents/annual budget.xlsx",
            "Documents/tax.csv",
        ] {
            let path = dir.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        }
        let engine = Engine::new(EngineOptions {
            roots: vec![dir.clone()],
            app_dirs: Vec::new(),
            db_dir: None,
            watch: false,
            search: Default::default(),
        });
        assert!(engine.wait_ready(Duration::from_secs(10)));
        let ranked = |query: &str, kind: KindFilter| {
            let request = SearchRequest {
                query: query.into(),
                kind,
                files_only: kind == KindFilter::Any,
                limit: 50,
                ..Default::default()
            };
            let hits = engine.search(&request).hits;
            hits.into_iter().map(|h| h.entry.name).collect::<Vec<_>>()
        };
        let find = |query: &str, kind: KindFilter| {
            let mut names = ranked(query, kind);
            names.sort();
            names
        };
        let names = |query: &str| find(query, KindFilter::Any);
        let budgets = ["Budget.csv", "annual budget.xlsx"];
        let none = Vec::<String>::new();

        for typos in [true, false] {
            let mut settings = engine.search_settings();
            settings.typos = typos;
            engine.set_search_settings(settings);
            // fff-search matches "budget" and nothing else, so each budget
            // is a match.
            assert_eq!(names("a budget"), budgets, "typos: {typos}");
            assert_eq!(names("budget a"), budgets, "typos: {typos}");
            let folders = find("k documents", KindFilter::Folder);
            assert_eq!(folders, ["Documents"], "typos: {typos}");
            // The names that have the letter are still the first listed.
            let photos = ranked("photo 2", KindFilter::Any);
            assert_eq!(photos, ["photo 2.jpg", "photo 1.jpg"], "typos: {typos}");
            // With no longer word beside them, letters are all there is to
            // look for, and fff-search leaves it to the check.
            assert_eq!(names("a *.csv"), ["tax.csv"], "typos: {typos}");
            assert_eq!(names("q *.csv"), none, "typos: {typos}");
            assert_eq!(find("d k", KindFilter::Folder), ["Desktop"]);
            assert_eq!(find("d q", KindFilter::Folder), none, "typos: {typos}");
        }
        let mut settings = engine.search_settings();
        settings.typos = true;
        engine.set_search_settings(settings);
        assert_eq!(names("a bduget"), budgets, "and beside a near miss");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn letters_in_the_search_locations_own_path_dont_count() {
        // The folder that is searched has "budget" in its own name, which
        // fff-search never sees: it matches the path inside the folder.
        let dir = std::env::temp_dir().join(format!("budget-box-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("invoices")).unwrap();
        for file in ["budget.txt", "bduget.txt", "invoices/inovice.pdf"] {
            std::fs::write(dir.join(file), "").unwrap();
        }
        let engine = Engine::new(EngineOptions {
            roots: vec![dir.clone()],
            app_dirs: Vec::new(),
            db_dir: None,
            watch: false,
            search: Default::default(),
        });
        assert!(engine.wait_ready(Duration::from_secs(10)));
        let find = |query: &str, kind: KindFilter, files_only: bool, scope: Option<&Path>| {
            let request = SearchRequest {
                query: query.into(),
                scope: scope.map(Path::to_path_buf),
                kind,
                files_only,
                limit: 50,
                ..Default::default()
            };
            let hits = engine.search(&request).hits;
            hits.into_iter().map(|h| h.entry.name).collect::<Vec<_>>()
        };
        let names = |query: &str| find(query, KindFilter::Any, true, None);

        assert_eq!(names("budget"), ["budget.txt"], "the near miss is dropped");
        assert_eq!(names("bduget"), ["bduget.txt"]);
        assert_eq!(
            find("budget", KindFilter::Any, true, Some(&dir)),
            ["budget.txt"],
            "and the same when only that folder is searched"
        );

        let mut settings = engine.search_settings();
        settings.typos = false;
        engine.set_search_settings(settings);
        // The b, u and g are in the folder's name, and the d, e and t in each
        // file's.
        assert_eq!(names("bugdet"), Vec::<String>::new());
        assert_eq!(names("budget"), ["budget.txt"]);
        // A folder inside the search location does count, in each kind of
        // search.
        assert_eq!(names("invoice"), ["inovice.pdf"]);
        assert_eq!(
            find("invoice", KindFilter::Any, false, None),
            ["invoices", "inovice.pdf"]
        );
        assert_eq!(
            find("invoice", KindFilter::Folder, false, None),
            ["invoices"]
        );
        // Searched itself, that folder is the one whose name doesn't count.
        let invoices = dir.join("invoices");
        assert_eq!(
            find("invoice", KindFilter::Any, true, Some(&invoices)),
            Vec::<String>::new()
        );
        assert_eq!(
            find("inovice", KindFilter::Any, true, Some(&invoices)),
            ["inovice.pdf"]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn capitals_in_a_word_dont_narrow_the_search() {
        let dir = std::env::temp_dir().join(format!("fff-caps-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // Each spelling in its own folder, for disks that ignore case.
        for file in [
            "a/README.md",
            "b/Readme.md",
            "c/readme.md",
            "pics/img_0001.jpg",
            "Notes/todo.txt",
        ] {
            let path = dir.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        }
        let engine = Engine::new(EngineOptions {
            roots: vec![dir.clone()],
            app_dirs: Vec::new(),
            db_dir: None,
            watch: false,
            search: Default::default(),
        });
        assert!(engine.wait_ready(Duration::from_secs(10)));
        let find = |query: &str, kind: KindFilter, files_only: bool| -> Vec<String> {
            engine
                .search(&SearchRequest {
                    query: query.into(),
                    kind,
                    files_only,
                    limit: 50,
                    ..Default::default()
                })
                .hits
                .into_iter()
                .map(|h| h.entry.name)
                .collect()
        };
        let names = |query: &str| find(query, KindFilter::Any, true);
        let sorted = |mut names: Vec<String>| {
            names.sort();
            names
        };
        let set_case = |case| {
            let mut settings = engine.search_settings();
            settings.case = case;
            engine.set_search_settings(settings);
        };
        let listed = |dirs: bool, query: &str| {
            let items = engine.list(dirs, Some(query), 0);
            sorted(items.iter().map(|i| display_name(&i.path)).collect())
        };
        let every_spelling = ["README.md", "Readme.md", "readme.md"];

        assert_eq!(sorted(names("README")), every_spelling);
        assert_eq!(names("README")[0], "README.md", "as typed comes first");
        assert_eq!(sorted(names("Readme")), every_spelling);
        assert_eq!(names("Readme")[0], "Readme.md", "as typed comes first");
        assert_eq!(names("IMG_0001"), ["img_0001.jpg"]);
        assert_eq!(names("TODO"), ["todo.txt"]);
        assert_eq!(
            find("NOTES", KindFilter::Any, false).first(),
            Some(&"Notes".to_string())
        );
        // With folders in the results, a folder token is a word to fff-search.
        assert_eq!(find("NOTES/", KindFilter::Folder, false), ["Notes"]);
        assert_eq!(listed(false, "README"), every_spelling);
        assert_eq!(listed(true, "NOTES"), ["Notes"]);

        // Quoting a word is how to ask for its capitals.
        assert_eq!(names(r#""README""#), ["README.md"]);
        set_case(SearchCase::Insensitive);
        assert_eq!(sorted(names(r#""README""#)), every_spelling);
        set_case(SearchCase::Sensitive);
        assert_eq!(names(r#""Readme""#), ["Readme.md"]);
        assert_eq!(names(r#""readme""#), ["readme.md"]);
        assert_eq!(
            sorted(names("README")),
            every_spelling,
            "the setting isn't for words"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn capitals_say_which_names_come_first() {
        let dir = std::env::temp_dir().join(format!("fff-humps-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for file in ["a/UserSettingsController.java", "b/user_service.rb"] {
            let path = dir.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        }
        let engine = Engine::new(EngineOptions {
            roots: vec![dir.clone()],
            app_dirs: Vec::new(),
            db_dir: None,
            watch: false,
            search: Default::default(),
        });
        assert!(engine.wait_ready(Duration::from_secs(10)));
        let names = |query: &str| -> Vec<String> {
            engine
                .search(&SearchRequest {
                    query: query.into(),
                    files_only: true,
                    limit: 50,
                    ..Default::default()
                })
                .hits
                .into_iter()
                .map(|h| h.entry.name)
                .collect()
        };

        // Both names have a u, an s and a c in that order, and fff-search
        // likes the second more until it is told which letters are capitals.
        assert_eq!(
            names("USC"),
            ["UserSettingsController.java", "user_service.rb"]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    // What a search opened is filed under the root as it was given, and looked
    // up under the root as fff-search spells it. For a temporary folder on
    // Windows the two differ (see `scope_follows_the_base_spelling`).
    #[cfg(not(windows))]
    #[test]
    fn a_search_remembers_what_it_opened_whatever_the_capitals() {
        let dir = std::env::temp_dir().join(format!("fff-opened-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let tree = dir.join("tree");
        for file in ["a/README.md", "b/readme.md"] {
            let path = tree.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        }
        let engine = Engine::new(EngineOptions {
            roots: vec![tree.clone()],
            app_dirs: Vec::new(),
            db_dir: Some(dir.join("db")),
            watch: false,
            search: Default::default(),
        });
        assert!(engine.wait_ready(Duration::from_secs(10)));
        let first = |query: &str| {
            let request = SearchRequest {
                query: query.into(),
                limit: 50,
                ..Default::default()
            };
            engine.search(&request).hits.swap_remove(0).entry.name
        };

        assert_eq!(first("README"), "README.md");
        engine.track_open(&tree.join("b/readme.md"), Some("README"));
        assert_eq!(first("README"), "readme.md", "opened from this search");
        assert_eq!(first("Readme"), "readme.md", "in any letter case");
        let _ = std::fs::remove_dir_all(&dir);
    }

    // Left out on Windows for the reason the test above is.
    #[cfg(not(windows))]
    #[test]
    fn a_search_remembers_what_it_opened_however_its_accents_are_stored() {
        let dir = std::env::temp_dir().join(format!("fff-opened-apart-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let tree = dir.join("tree");
        // The second with its accents apart from their letters, as macOS
        // stores them.
        let (whole, apart) = ("a/r\u{e9}sum\u{e9}.pdf", "b/re\u{301}sume\u{301} 2024.pdf");
        for file in [whole, apart] {
            let path = tree.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        }
        let engine = Engine::new(EngineOptions {
            roots: vec![tree.clone()],
            app_dirs: Vec::new(),
            db_dir: Some(dir.join("db")),
            watch: false,
            search: Default::default(),
        });
        assert!(engine.wait_ready(Duration::from_secs(10)));
        let first = |query: &str| {
            let request = SearchRequest {
                query: query.into(),
                limit: 50,
                ..Default::default()
            };
            let name = engine.search(&request).hits.swap_remove(0).entry.name;
            composed(&name).into_owned()
        };

        // Typed as one character each, the search finds the second file in
        // its other spelling, which is the one it has to be looked up under.
        assert_eq!(first("r\u{e9}sum\u{e9}"), "r\u{e9}sum\u{e9}.pdf");
        engine.track_open(&tree.join(apart), Some("r\u{e9}sum\u{e9}"));
        assert_eq!(first("r\u{e9}sum\u{e9}"), "r\u{e9}sum\u{e9} 2024.pdf");
        // And the other way round.
        engine.track_open(&tree.join(whole), Some("re\u{301}sume\u{301}"));
        assert_eq!(first("re\u{301}sume\u{301}"), "r\u{e9}sum\u{e9}.pdf");
        assert_eq!(first("r\u{e9}sum\u{e9}"), "r\u{e9}sum\u{e9}.pdf");
        let _ = std::fs::remove_dir_all(&dir);
    }

    // Left out on Windows for the reason the test above is.
    #[cfg(not(windows))]
    #[test]
    fn a_search_with_a_folder_filter_remembers_what_it_opened() {
        let dir = std::env::temp_dir().join(format!("fff-opened-in-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let tree = dir.join("tree");
        for file in ["Docs/a/README.md", "Docs/b/readme.md"] {
            let path = tree.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        }
        let engine = Engine::new(EngineOptions {
            roots: vec![tree.clone()],
            app_dirs: Vec::new(),
            db_dir: Some(dir.join("db")),
            watch: false,
            search: Default::default(),
        });
        assert!(engine.wait_ready(Duration::from_secs(10)));
        let first = |query: &str| {
            let request = SearchRequest {
                query: query.into(),
                limit: 50,
                ..Default::default()
            };
            engine.search(&request).hits.swap_remove(0).entry.name
        };

        // The filter is searched as typed, so the search is remembered with
        // it as typed.
        assert_eq!(first("/Docs/ README"), "README.md");
        engine.track_open(&tree.join("Docs/b/readme.md"), Some("/Docs/ README"));
        assert_eq!(first("/Docs/ README"), "readme.md");
        let _ = std::fs::remove_dir_all(&dir);
    }

    // Left out on Windows for the reason the two tests above are.
    #[cfg(not(windows))]
    #[test]
    fn a_search_of_one_folder_remembers_what_it_opened() {
        let dir = std::env::temp_dir().join(format!("fff-opened-here-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let tree = dir.join("tree");
        for file in ["Docs/a/README.md", "Docs/b/readme.md"] {
            let path = tree.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        }
        let engine = Engine::new(EngineOptions {
            roots: vec![tree.clone()],
            app_dirs: Vec::new(),
            db_dir: Some(dir.join("db")),
            watch: false,
            search: Default::default(),
        });
        assert!(engine.wait_ready(Duration::from_secs(10)));
        let first = |query: &str| {
            let request = SearchRequest {
                query: query.into(),
                scope: Some(tree.join("Docs")),
                limit: 50,
                ..Default::default()
            };
            engine.search(&request).hits.swap_remove(0).entry.name
        };

        // The folder is no part of the text fff-search is given, so the
        // search is looked up under the words it was remembered with.
        assert_eq!(first("README"), "README.md");
        engine.track_open(&tree.join("Docs/b/readme.md"), Some("README"));
        assert_eq!(first("README"), "readme.md");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn searches_a_folder() {
        let dir = std::env::temp_dir().join(format!("fff-engine-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("docs/notes")).unwrap();
        std::fs::write(dir.join("docs/notes/Project Atlas.txt"), "atlas").unwrap();
        std::fs::write(dir.join("docs/readme.md"), "hello").unwrap();
        std::fs::write(dir.join("photo.png"), [0u8; 4]).unwrap();
        let engine = Engine::new(EngineOptions {
            roots: vec![dir.clone()],
            app_dirs: Vec::new(),
            db_dir: None,
            watch: false,
            search: Default::default(),
        });
        assert!(engine.wait_ready(Duration::from_secs(10)));
        assert!(!engine.is_scanning());
        assert_eq!(engine.pending(None), 0);

        let res = engine.search(&SearchRequest {
            query: "atlas".into(),
            limit: 10,
            ..Default::default()
        });
        assert_eq!(res.hits[0].entry.name, "Project Atlas.txt");

        let res = engine.search(&SearchRequest {
            query: "notes".into(),
            kind: KindFilter::Folder,
            limit: 10,
            ..Default::default()
        });
        assert!(
            res.hits
                .iter()
                .any(|h| h.entry.is_dir && h.entry.name == "notes")
        );

        let res = engine.search(&SearchRequest {
            query: String::new(),
            kind: KindFilter::Image,
            limit: 10,
            ..Default::default()
        });
        assert_eq!(res.hits.len(), 1);
        assert_eq!(res.hits[0].entry.name, "photo.png");

        let res = engine.search(&SearchRequest {
            query: "readme".into(),
            scope: Some(dir.join("docs")),
            limit: 10,
            ..Default::default()
        });
        assert_eq!(res.hits.len(), 1);

        let res = engine.grep(&GrepRequest {
            patterns: vec!["hello".into()],
            limit: 10,
            ..Default::default()
        });
        assert_eq!(res.hits.len(), 1);
        assert_eq!(res.hits[0].line, 1);

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_folder_given_with_dot_dot_in_its_path_is_searched_where_it_is() {
        let dir = std::env::temp_dir().join(format!("fff-dot-dot-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for file in ["src/app/main.rs", "src/lib/parser.rs", "notes/parser.md"] {
            let path = dir.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "needle\n").unwrap();
        }
        let engine = Engine::new(EngineOptions {
            roots: vec![dir.clone()],
            app_dirs: Vec::new(),
            db_dir: None,
            watch: false,
            search: Default::default(),
        });
        assert!(engine.wait_ready(Duration::from_secs(10)));
        let by_name = |scope: &str, query: &str| {
            let found = engine.search(&SearchRequest {
                query: query.into(),
                scope: Some(dir.join(scope)),
                limit: 10,
                files_only: true,
                ..Default::default()
            });
            let hits = found.hits.into_iter();
            hits.map(|h| h.entry.name).collect::<Vec<_>>()
        };
        // The files with the word in them, each once.
        let by_contents = |scope: &str| {
            let found = engine.grep(&GrepRequest {
                patterns: vec!["needle".into()],
                scope: Some(dir.join(scope)),
                limit: 10,
                ..Default::default()
            });
            let mut names: Vec<String> = found.hits.iter().map(|h| display_name(&h.path)).collect();
            names.sort();
            names
        };

        // As `fffinder ../lib --here` asks when it is run in `src/app`.
        assert_eq!(by_name("src/app/../lib", "parser"), ["parser.rs"]);
        assert_eq!(by_contents("src/app/../lib"), ["parser.rs"]);
        // And `fffinder .. --here`: all of `src`, and nothing beside it.
        assert_eq!(by_name("src/app/..", "main"), ["main.rs"]);
        assert_eq!(by_name("src/app/..", "parser"), ["parser.rs"]);
        assert_eq!(by_contents("src/app/.."), ["main.rs", "parser.rs"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_given_through_a_link_is_searched_where_the_index_has_it() {
        let dir = std::env::temp_dir().join(format!("fff-links-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let root = dir.join("root");
        for file in ["root/src/lib/parser.rs", "elsewhere/far/parser-far.rs"] {
            let path = dir.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "needle\n").unwrap();
        }
        let link = |to: &str, at: &str| {
            std::os::unix::fs::symlink(dir.join(to), dir.join(at)).unwrap();
        };
        link("root/src/lib", "root/inside");
        link("elsewhere/far", "root/outside");
        link("root/src/lib", "into");
        let index = |follow_symlinks: bool| {
            let engine = Engine::new(EngineOptions {
                roots: vec![root.clone()],
                app_dirs: Vec::new(),
                db_dir: None,
                watch: false,
                search: SearchSettings {
                    follow_symlinks,
                    ..Default::default()
                },
            });
            assert!(engine.wait_ready(Duration::from_secs(10)));
            engine
        };
        // The files a search of `scope` finds, by name and by contents.
        let all_found = |engine: &Engine, scope: &str| {
            let scope = dir.join(scope);
            // A folder outside the root gets an index of its own first.
            assert!(engine.prepare(Some(&scope), Duration::from_secs(10)));
            let by_name = engine.search(&SearchRequest {
                query: "parser".into(),
                scope: Some(scope.clone()),
                limit: 10,
                ..Default::default()
            });
            let by_contents = engine.grep(&GrepRequest {
                patterns: vec!["needle".into()],
                scope: Some(scope),
                limit: 10,
                ..Default::default()
            });
            let names: Vec<PathBuf> = by_name.hits.into_iter().map(|h| h.entry.path).collect();
            let lines: Vec<PathBuf> = by_contents.hits.into_iter().map(|h| h.path).collect();
            assert_eq!(names, lines);
            names
        };
        // The one file it finds.
        let found = |engine: &Engine, scope: &str| {
            let names = all_found(engine, scope);
            assert_eq!(names.len(), 1, "{names:?}");
            names[0].clone()
        };

        // An index that doesn't follow links has nothing under a link's
        // name. The folder a link leads to is in the root under its own
        // name, or outside the root, where a `..` can lead as well.
        let engine = index(false);
        let inside = found(&engine, "root/inside");
        assert!(inside.ends_with("root/src/lib/parser.rs"), "{inside:?}");
        let outside = found(&engine, "root/outside");
        assert!(
            outside.ends_with("elsewhere/far/parser-far.rs"),
            "{outside:?}"
        );
        assert_eq!(found(&engine, "root/../elsewhere/far"), outside);
        // A link into the root from outside it leads to a folder in the root.
        assert_eq!(found(&engine, "into"), inside);

        // An index that follows links has a folder once, under the name its
        // walk comes to first, and that is the one name a search finds it
        // by. A link that leads out of the root is the only name of its
        // folder there.
        let engine = index(true);
        let outside = found(&engine, "root/outside");
        assert!(
            outside.ends_with("root/outside/parser-far.rs"),
            "{outside:?}"
        );
        // The walk has always come to this link first, one folder down where
        // the folder's own name is two, but fff-search's walker leaves open
        // which of two names wins.
        let by_link = all_found(&engine, "root/inside");
        let by_name = all_found(&engine, "root/src/lib");
        match (by_link.as_slice(), by_name.as_slice()) {
            ([file], []) => assert!(file.ends_with("root/inside/parser.rs"), "{file:?}"),
            ([], [file]) => assert!(file.ends_with("root/src/lib/parser.rs"), "{file:?}"),
            _ => panic!("under one name only: {by_link:?} {by_name:?}"),
        }
        // A `..` is in no index, so it leads to the folder's own name, as
        // the link from outside the root does.
        assert_eq!(all_found(&engine, "root/inside/../lib"), by_name);
        assert_eq!(all_found(&engine, "into"), by_name);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_folder_given_in_another_letter_case_is_searched_where_it_is() {
        let dir = std::env::temp_dir().join(format!("fff-letter-case-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Docs")).unwrap();
        std::fs::write(dir.join("Docs/readme.md"), "needle\n").unwrap();
        // Only a disk that takes a name in either letter case, as most of
        // those of macOS and Windows do, has the folder by this name too.
        let scope = dir.join("docs");
        if scope.is_dir() {
            let engine = Engine::new(EngineOptions {
                roots: vec![dir.clone()],
                app_dirs: Vec::new(),
                db_dir: None,
                watch: false,
                search: Default::default(),
            });
            assert!(engine.wait_ready(Duration::from_secs(10)));
            let by_name = engine.search(&SearchRequest {
                query: "readme".into(),
                scope: Some(scope.clone()),
                limit: 10,
                ..Default::default()
            });
            let names: Vec<String> = by_name.hits.into_iter().map(|h| h.entry.name).collect();
            assert_eq!(names, ["readme.md"]);
            let by_contents = engine.grep(&GrepRequest {
                patterns: vec!["needle".into()],
                scope: Some(scope),
                limit: 10,
                ..Default::default()
            });
            let lines: Vec<String> = by_contents
                .hits
                .iter()
                .map(|h| display_name(&h.path))
                .collect();
            assert_eq!(lines, ["readme.md"]);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_kind_goes_by_extension_and_a_typed_extension_narrows_it() {
        let dir = std::env::temp_dir().join(format!("fff-kinds-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("brand")).unwrap();
        for file in [
            "deck.pptx",
            "page.htm",
            "notes.log",
            "icon.svg",
            "mark.JPG",
            "brand/logo.svg",
            "brand/logo.png",
            "brand/logo.txt",
        ] {
            std::fs::write(dir.join(file), "").unwrap();
        }
        let engine = Engine::new(EngineOptions {
            roots: vec![dir.clone()],
            app_dirs: Vec::new(),
            db_dir: None,
            watch: false,
            search: Default::default(),
        });
        assert!(engine.wait_ready(Duration::from_secs(10)));
        let find_in = |query: &str, kind: KindFilter, scope: Option<&str>| {
            let request = SearchRequest {
                query: query.into(),
                scope: scope.map(|folder| dir.join(folder)),
                kind,
                limit: 50,
                ..Default::default()
            };
            let hits = engine.search(&request).hits;
            let mut names: Vec<String> = hits.into_iter().map(|h| h.entry.name).collect();
            names.sort();
            names
        };
        let find = |query: &str, kind: KindFilter| find_in(query, kind, None);

        // A kind is its list of extensions, whatever `kind::classify` makes
        // of a file: it has no kind of its own for a presentation.
        assert_eq!(find("deck", KindFilter::Document), ["deck.pptx"]);
        assert_eq!(find("page", KindFilter::Code), ["page.htm"]);
        assert_eq!(find("notes", KindFilter::Document), ["notes.log"]);
        assert_eq!(find("mark", KindFilter::Image), ["mark.JPG"]);

        // fff-search takes extensions as alternatives, and a typed one isn't
        // an alternative to the kind's.
        assert_eq!(find("logo", KindFilter::Image), ["logo.png", "logo.svg"]);
        assert_eq!(find("logo *.svg", KindFilter::Image), ["logo.svg"]);
        assert_eq!(find("logo *.SVG", KindFilter::Image), ["logo.svg"]);
        assert_eq!(find("*.svg", KindFilter::Image), ["icon.svg", "logo.svg"]);
        assert_eq!(
            find_in("*.svg", KindFilter::Image, Some("brand")),
            ["logo.svg"]
        );
        assert_eq!(find("logo *.txt", KindFilter::Image), Vec::<String>::new());
        assert_eq!(find("logo *.svg *.txt", KindFilter::Image), ["logo.svg"]);
        assert_eq!(find("logo *.txt", KindFilter::Document), ["logo.txt"]);
        // An exclusion is no extension to keep to, so the kind's still apply.
        assert_eq!(find("logo !*.png", KindFilter::Image), ["logo.svg"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_typed_extension_takes_the_place_of_the_kinds_own() {
        let image = |typed: &str| kind_tokens(KindFilter::Image, typed);
        let all = image("logo");
        assert!(all.starts_with(" *.png *.jpg "), "{all}");
        assert_eq!(image("logo *.svg"), "");
        assert_eq!(image("*.SVG"), "");
        // One the kind doesn't have is excluded, or fff-search would return
        // its files in place of the kind's.
        assert_eq!(image("logo *.svg *.txt"), " !*.txt");
        assert_eq!(image("logo *.txt"), " !*.txt");
        assert_eq!(image("*.tar.gz"), " !*.tar.gz");
        assert_eq!(kind_tokens(KindFilter::Archive, "*.tar.gz"), "");
        // No extensions to keep to: an exclusion, an escaped token and globs.
        for typed in [
            "",
            "logo !*.png",
            r"logo \*.svg",
            "*.test.*",
            "art/**/*.svg",
            "*.{svg,txt}",
        ] {
            assert_eq!(image(typed), all, "{typed}");
        }
        assert_eq!(kind_tokens(KindFilter::Any, "logo *.svg"), "");
        assert_eq!(kind_tokens(KindFilter::Folder, "logo *.txt"), "");
    }

    #[test]
    fn another_typed_extension_doesnt_crowd_out_the_kinds_files() {
        let dir = std::env::temp_dir().join(format!("fff-kinds-many-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // More text files than the 2,000 of fff-search's hits a search
        // keeps, each a better match for "logo" than the one image.
        for n in 0..2100 {
            std::fs::write(dir.join(format!("logo-{n:04}.txt")), "").unwrap();
        }
        std::fs::write(dir.join("lzzzozzzgzzzo.svg"), "").unwrap();
        let engine = Engine::new(EngineOptions {
            roots: vec![dir.clone()],
            app_dirs: Vec::new(),
            db_dir: None,
            watch: false,
            search: Default::default(),
        });
        assert!(engine.wait_ready(Duration::from_secs(20)));
        let found = engine.search(&SearchRequest {
            query: "logo *.txt *.svg".into(),
            kind: KindFilter::Image,
            limit: 50,
            ..Default::default()
        });
        let names: Vec<String> = found.hits.into_iter().map(|h| h.entry.name).collect();
        assert_eq!(names, ["lzzzozzzgzzzo.svg"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn finds_apps_without_indexing_them() {
        let dir = std::env::temp_dir().join(format!("fff-apps-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let home = dir.join("Users/me");
        let apps = dir.join("Applications");
        for app in [
            "Safari.app/Contents",
            "Notes.app",
            "Utilities/Terminal.app",
            // Its accent apart from the letter, as macOS stores it.
            "Cafe\u{301}.app",
        ] {
            std::fs::create_dir_all(apps.join(app)).unwrap();
        }
        std::fs::write(apps.join("Safari.app/Contents/Info.plist"), "plist").unwrap();
        std::fs::create_dir_all(home.join("Documents")).unwrap();
        for file in ["terminal-notes.txt", "Documents/safari-bookmarks.html"] {
            std::fs::write(home.join(file), "x").unwrap();
        }
        let engine = Engine::new(EngineOptions {
            roots: vec![home.clone()],
            app_dirs: vec![apps.clone()],
            db_dir: None,
            watch: false,
            search: Default::default(),
        });
        assert!(engine.wait_ready(Duration::from_secs(10)));
        let find = |query: &str, kind: KindFilter, files_only: bool| -> Vec<String> {
            let req = SearchRequest {
                query: query.into(),
                kind,
                files_only,
                limit: 20,
                ..Default::default()
            };
            engine
                .search(&req)
                .hits
                .into_iter()
                .map(|h| h.entry.name)
                .collect()
        };
        let at = |names: &[String], name: &str| names.iter().position(|n| n == name);

        let safari = find("safari", KindFilter::Any, false);
        assert_eq!(safari[0], "Safari.app");
        assert!(at(&safari, "safari-bookmarks.html").is_some());
        assert!(at(&safari, "Info.plist").is_none());

        let term = find("term", KindFilter::Any, false);
        assert!(at(&term, "Terminal.app") < at(&term, "terminal-notes.txt"));
        assert!(at(&term, "terminal-notes.txt").is_some());

        assert_eq!(find("notes", KindFilter::Folder, false)[0], "Notes.app");
        assert_eq!(find("utilities", KindFilter::Folder, false), ["Utilities"]);
        assert!(at(&find("notes", KindFilter::Any, true), "Notes.app").is_none());
        assert_eq!(
            find("notes", KindFilter::Document, false),
            ["terminal-notes.txt"]
        );
        assert!(at(&find("notes *.txt", KindFilter::Any, false), "Notes.app").is_none());
        // A lone letter beside a longer word isn't looked for in an app's
        // name, as it isn't in a file's path.
        assert!(at(&find("k safari", KindFilter::Any, false), "Safari.app").is_some());
        assert_eq!(find("k notes", KindFilter::Folder, false), ["Notes.app"]);
        // An app's name has a letter whichever way it stores the accent,
        // and for a word typed without the accent as well.
        for query in ["caf\u{e9}", "Caf\u{e9}", "cafe\u{301}", "cafe"] {
            let found = find(query, KindFilter::Any, false);
            let found: Vec<_> = found.iter().map(|name| composed(name)).collect();
            assert_eq!(found, ["Caf\u{e9}.app"], "{query}");
        }
        assert!(find("caf\u{e8}", KindFilter::Any, false).is_empty());
        let scoped = engine.search(&SearchRequest {
            query: "safari".into(),
            scope: Some(home.clone()),
            limit: 20,
            ..Default::default()
        });
        assert!(scoped.hits.iter().all(|h| h.entry.name != "Safari.app"));

        let sizes = engine.bundle_sizes(&apps);
        assert_eq!(sizes.get(&apps.join("Safari.app")), Some(&5));
        assert_eq!(sizes.get(&apps.join("Notes.app")), Some(&0));
        assert!(!sizes.contains_key(&apps.join("Utilities")));
        assert!(engine.bundle_sizes(&home).is_empty());

        let listed = engine.list(true, Some("safari"), 0);
        let app = listed.iter().find(|i| i.path == apps.join("Safari.app"));
        assert_eq!(app.map(|i| i.root.as_path()), Some(apps.as_path()));
        // An app is listed whichever way its name stores an accent too.
        for query in ["caf\u{e9}", "CAFE\u{301}", "cafe"] {
            let listed = engine.list(true, Some(query), 0);
            let cafe = |i: &IndexedItem| composed(&display_name(&i.path)) == "Caf\u{e9}.app";
            assert!(listed.iter().any(cafe), "{query}");
        }

        // A new app is found on the next search; folder times can be coarse.
        std::thread::sleep(Duration::from_millis(20));
        std::fs::create_dir_all(apps.join("Utilities/Console.app")).unwrap();
        assert_eq!(find("console", KindFilter::Any, false), ["Console.app"]);

        engine.set_app_dirs(&[]);
        assert!(at(&find("safari", KindFilter::Any, false), "Safari.app").is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_capital_keeps_an_app_ahead_of_other_items_with_its_name() {
        let dir = std::env::temp_dir().join(format!("fff-app-caps-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let home = dir.join("Users/me");
        let apps = dir.join("Applications");
        std::fs::create_dir_all(apps.join("Safari.app")).unwrap();
        std::fs::create_dir_all(home.join("Web/Safari")).unwrap();
        for file in ["Safari.txt", "Web/Safari/History.db"] {
            std::fs::write(home.join(file), "x").unwrap();
        }
        let engine = Engine::new(EngineOptions {
            roots: vec![home.clone()],
            app_dirs: vec![apps.clone()],
            db_dir: None,
            watch: false,
            search: Default::default(),
        });
        assert!(engine.wait_ready(Duration::from_secs(10)));
        let names = |query: &str| -> Vec<String> {
            let request = SearchRequest {
                query: query.into(),
                limit: 20,
                ..Default::default()
            };
            let hits = engine.search(&request).hits;
            hits.into_iter().map(|h| h.entry.name).collect()
        };

        // fff-search gives the file and the folder more for the capital, and
        // it never sees the app.
        for query in ["safari", "Safari"] {
            let found = names(query);
            assert_eq!(found[0], "Safari.app", "{query}: {found:?}");
            assert!(found.contains(&"Safari.txt".to_string()), "{found:?}");
            assert!(found.contains(&"Safari".to_string()), "{found:?}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn one_letter_app_hits_dont_flood() {
        let entries: Vec<PathBuf> = ["/Applications/Safari.app", "/System/Applications/Notes.app"]
            .into_iter()
            .map(PathBuf::from)
            .collect();
        let words = vec!["s".to_string()];
        // fff-search scores one-letter matches 0, as `search_root` asks it.
        let mut hits = app_hits(&entries, &words);
        for file in ["/Users/me/s.txt", "/Users/me/Documents/sketch.txt"] {
            hits.push(RawHit::file(file.into(), 1, 0, None, 0));
        }
        for hit in &mut hits {
            hit.score = rerank(hit, &words, &[]);
        }
        hits.sort_by(by_rank);
        let names: Vec<String> = hits.iter().map(|h| display_name(&h.path)).collect();
        assert_eq!(names, ["s.txt", "Safari.app", "sketch.txt", "Notes.app"]);
    }

    #[test]
    fn equal_matches_list_the_one_that_changed_last_first() {
        let dir = std::env::temp_dir().join(format!("fff-ties-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // Two search locations, and the first one's file changed longer ago.
        let day = Duration::from_secs(24 * 3600);
        let now = SystemTime::now();
        for (file, days) in [("a/shot-a.png", 3), ("b/shot-b.png", 1)] {
            let path = dir.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, "x").unwrap();
            let file = std::fs::File::options().write(true).open(&path).unwrap();
            file.set_modified(now - day * days).unwrap();
        }
        let engine = Engine::new(EngineOptions {
            roots: vec![dir.join("a"), dir.join("b")],
            app_dirs: Vec::new(),
            db_dir: None,
            watch: false,
            search: Default::default(),
        });
        assert!(engine.wait_ready(Duration::from_secs(10)));
        let found = engine.search(&SearchRequest {
            query: "shot".into(),
            limit: 10,
            ..Default::default()
        });
        let names: Vec<&str> = found.hits.iter().map(|h| h.entry.name.as_str()).collect();
        assert_eq!(found.hits[0].score, found.hits[1].score);
        assert_eq!(names, ["shot-b.png", "shot-a.png"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_match_isnt_left_out_for_others_that_match_no_better() {
        let dir = std::env::temp_dir().join(format!("fff-ties-kept-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // More files than a search ranks of a location, all matching alike.
        let pile = dir.join("pile/deep");
        std::fs::create_dir_all(&pile).unwrap();
        for n in 0..2_050 {
            std::fs::write(pile.join(format!("note-{n:04}.txt")), "x").unwrap();
        }
        // One more that matches like them. It changed before any of them,
        // and fff-search returns such files newest first.
        let old = dir.join("top/note-old.txt");
        std::fs::create_dir_all(old.parent().unwrap()).unwrap();
        std::fs::write(&old, "x").unwrap();
        let file = std::fs::File::options().write(true).open(&old).unwrap();
        let day = Duration::from_secs(24 * 3600);
        file.set_modified(SystemTime::now() - day).unwrap();
        let engine = Engine::new(EngineOptions {
            roots: vec![dir.clone()],
            app_dirs: Vec::new(),
            db_dir: None,
            watch: false,
            search: Default::default(),
        });
        assert!(engine.wait_ready(Duration::from_secs(20)));

        // It is ranked with the others, and first, being a folder higher up:
        // in a search for files, and in one for files and folders, which is
        // the one the window makes.
        for files_only in [true, false] {
            let found = engine.search(&SearchRequest {
                query: "note".into(),
                files_only,
                limit: 3,
                ..Default::default()
            });
            let names: Vec<&str> = found.hits.iter().map(|h| h.entry.name.as_str()).collect();
            assert_eq!(names[0], "note-old.txt", "{files_only} {names:?}");
            assert!(found.truncated);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_folder_isnt_left_out_for_others_that_match_no_better() {
        let dir = std::env::temp_dir().join(format!("fff-ties-folders-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // More folders than a search ranks of a location, all matching
        // alike, and one more, the last of them by its path. That is the
        // order fff-search returns these in, having no date for a folder.
        let folders = (0..2_050)
            .map(|n| format!("pile/deep/note-{n:04}"))
            .chain(["top/note-old".to_string()]);
        for folder in folders {
            let folder = dir.join(folder);
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join("in.txt"), "x").unwrap();
        }
        let engine = Engine::new(EngineOptions {
            roots: vec![dir.clone()],
            app_dirs: Vec::new(),
            db_dir: None,
            watch: false,
            search: Default::default(),
        });
        assert!(engine.wait_ready(Duration::from_secs(20)));

        let found = engine.search(&SearchRequest {
            query: "note".into(),
            kind: KindFilter::Folder,
            limit: 3,
            ..Default::default()
        });
        // It is ranked with the others, and first, being a folder higher up.
        let names: Vec<&str> = found.hits.iter().map(|h| h.entry.name.as_str()).collect();
        assert_eq!(names[0], "note-old", "{names:?}");
        assert!(found.truncated);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_newest_of_more_equal_matches_than_a_search_ranks_are_listed() {
        let dir = std::env::temp_dir().join(format!("fff-ties-newest-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // More files with one score than a search looks through, each a
        // second newer than the one before it.
        let pile = dir.join("pile");
        std::fs::create_dir_all(&pile).unwrap();
        let start = SystemTime::now() - Duration::from_secs(30 * 24 * 3600);
        for n in 0..4_100 {
            let file = std::fs::File::create(pile.join(format!("shot-{n:04}.png"))).unwrap();
            file.set_modified(start + Duration::from_secs(n)).unwrap();
        }
        // A folder that matches too, so that the search has both kinds.
        std::fs::create_dir_all(dir.join("shots")).unwrap();
        std::fs::write(dir.join("shots/readme.txt"), "x").unwrap();
        let engine = Engine::new(EngineOptions {
            roots: vec![dir.clone()],
            app_dirs: Vec::new(),
            db_dir: None,
            watch: false,
            search: Default::default(),
        });
        assert!(engine.wait_ready(Duration::from_secs(20)));

        let found = engine.search(&SearchRequest {
            query: "shot".into(),
            limit: 12,
            ..Default::default()
        });
        let names: Vec<&str> = found.hits.iter().map(|h| h.entry.name.as_str()).collect();
        // The pictures it ranks are the ones that changed last, so the ten
        // newest of them all are listed, newest first.
        let newest: Vec<String> = (4_090..4_100)
            .rev()
            .map(|n| format!("shot-{n:04}.png"))
            .collect();
        let pictures: Vec<&str> = names
            .iter()
            .copied()
            .filter(|name| name.ends_with(".png"))
            .take(10)
            .collect();
        assert_eq!(pictures, newest, "{names:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_hit_that_isnt_shown_takes_no_place_under_the_limit() {
        let hits = || -> Vec<RawHit> {
            [".env", ".envrc", "env.txt", "environment.md"]
                .into_iter()
                .map(|name| RawHit::file(Path::new("/r").join(name), 1, 0, None, 0))
                .collect()
        };
        let names = |hits: &[SearchHit]| -> Vec<String> {
            hits.iter().map(|hit| hit.entry.name.clone()).collect()
        };

        // With hidden files off, the two that rank first aren't shown, and
        // the two after them are the two the limit has room for.
        let (found, truncated) = cut_to_limit(hits(), 2, "env", false);
        assert_eq!(names(&found), ["env.txt", "environment.md"]);
        assert!(!truncated, "nothing that can be shown was left out");
        let (found, truncated) = cut_to_limit(hits(), 1, "env", false);
        assert_eq!(names(&found), ["env.txt"]);
        assert!(truncated);

        // As many hits as the limit is all of them.
        let (found, truncated) = cut_to_limit(hits(), 4, "env", true);
        assert_eq!(found.len(), 4);
        assert!(!truncated);
        let (found, truncated) = cut_to_limit(hits(), 3, "env", true);
        assert_eq!(names(&found), [".env", ".envrc", "env.txt"]);
        assert!(truncated);
    }

    #[test]
    fn a_sort_before_the_cut_stays_with_the_names_that_have_the_words() {
        // Best first. The last one has the word only in its folder's name.
        let hits = || -> Vec<RawHit> {
            [
                ("/r/tax.txt", 5),
                ("/r/my-tax-notes.txt", 300),
                ("/r/xtaxx.txt", 20),
                ("/r/tax/huge.bin", 9000),
            ]
            .into_iter()
            .map(|(path, size)| RawHit::file(path.into(), size, 0, None, 0))
            .collect()
        };
        let names = |hits: &[RawHit]| -> Vec<String> {
            hits.iter().map(|hit| display_name(&hit.path)).collect()
        };
        let largest = SortOrder {
            key: SortKey::Size,
            ascending: false,
        };
        let words = vec!["tax".to_string()];
        // The hits a sort chooses among, or `None` when it leaves the list
        // to the search.
        let sorted = |limit: usize, words: &[String]| {
            let mut raw = hits();
            if sort_before_cut(&mut raw, largest, limit, words) {
                return Some(names(&raw));
            }
            assert_eq!(names(&raw), names(&hits()), "left as they were");
            None
        };

        // Three names have the word and two fit, so the largest are chosen
        // among the three. The file in the folder isn't one of them.
        assert_eq!(
            sorted(2, &words).unwrap(),
            ["my-tax-notes.txt", "xtaxx.txt", "tax.txt"]
        );
        // All three fit, and the list has room for another match.
        assert_eq!(sorted(3, &words), None);

        // Without words every hit matches as well as the next.
        assert_eq!(
            sorted(2, &[]).unwrap(),
            ["huge.bin", "my-tax-notes.txt", "xtaxx.txt", "tax.txt"]
        );
    }

    #[test]
    fn a_list_with_more_in_it_than_names_with_the_words_is_left_to_the_ranking() {
        let hits = |paths: &[&str]| -> Vec<SearchHit> {
            paths
                .iter()
                .filter_map(|path| RawHit::file(path.into(), 0, 0, None, 0).into_hit("", true))
                .collect()
        };
        let words = vec!["tax".to_string()];
        let names = hits(&["/r/tax.txt", "/r/My-Tax-Notes.txt"]);
        assert!(sort_can_choose(&names, &words, false));
        // One hit that only its folder names, and the list is the ranking's:
        // a sort would take that hit out of it.
        let ranked = hits(&["/r/tax/opened-before.pdf", "/r/tax.txt"]);
        assert!(!sort_can_choose(&ranked, &words, false));

        // Without words every hit matches as well as the next.
        assert!(sort_can_choose(&ranked, &[], false));
        // Text matched loosely that the words leave out is no such search.
        assert!(!sort_can_choose(&names, &[], true));
        assert!(!sort_can_choose(&names, &words, true));
    }

    #[test]
    fn text_matched_loosely_is_told_from_the_words_and_the_filters() {
        let files = |query: &str| {
            let parsed = QueryParser::default().parse(query);
            loose_text(&parsed.fuzzy_query, query)
        };
        assert!(!files("tax report"));
        assert!(!files("tax *.pdf !draft src/"));
        assert!(!files("*.pdf"));
        assert!(!files(""));
        // fff-search reads these as `main.rs` and `10`, at a line.
        assert!(files("main.rs:42"));
        assert!(files("meeting 10:30"));

        // Where folders can be in the results, a folder token that is the
        // whole search is text as well.
        let with_folders = |query: &str| {
            let config = WithFolders {
                only: false,
                folder_filters: folder_tokens_filter(query),
            };
            let parsed = QueryParser::new(config).parse(query);
            loose_text(&parsed.fuzzy_query, query)
        };
        assert!(with_folders("src/"));
        assert!(!with_folders("src/ main"));
        assert!(!with_folders("main"));
    }

    #[test]
    fn names_that_arent_shown_dont_leave_a_sorted_list_short() {
        // Best first: three names with the word, two of them hidden, and a
        // file that only its folder names.
        let hits = || -> Vec<RawHit> {
            [
                ("/r/.tax-rc", 50),
                ("/r/.tax.env", 40),
                ("/r/tax.txt", 5),
                ("/r/tax/huge.bin", 9000),
            ]
            .into_iter()
            .map(|(path, size)| RawHit::file(path.into(), size, 0, None, 0))
            .collect()
        };
        let largest = SortOrder {
            key: SortKey::Size,
            ascending: false,
        };
        let words = vec!["tax".to_string()];
        let chosen = |raw: Vec<RawHit>, words: &[String], show_hidden: bool| {
            let cut = cut_in_order(raw, largest, 2, words, "tax", show_hidden)?;
            let names: Vec<String> = cut.0.into_iter().map(|hit| hit.entry.name).collect();
            Some((names, cut.1))
        };

        // Three names for two places: the largest two, and one is left out.
        let shown = chosen(hits(), &words, true).unwrap();
        assert_eq!(shown, (vec![".tax-rc".into(), ".tax.env".into()], true));
        // With the hidden ones not shown, one name is left for two places.
        // The search's own list has the file in the folder in the other.
        assert_eq!(chosen(hits(), &words, false), None);
        // Nothing is set aside where there are no words, so the one hit
        // that can be shown is the whole list.
        let mut all = hits();
        all.pop();
        let shown = chosen(all, &[], false).unwrap();
        assert_eq!(shown, (vec!["tax.txt".into()], false));
    }

    #[test]
    fn a_list_a_sort_chose_is_in_the_order_of_a_list_without_one() {
        let dir = std::env::temp_dir().join(format!("fff-sorted-ties-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // Hits with one score. The folder is on the disk, where its entry
        // is read from, and it changed after any of the files.
        let hits = || -> Vec<RawHit> {
            let mut hits = vec![RawHit::dir(dir.clone(), 0)];
            for (name, size, modified) in [
                ("a.log", 30, 100),
                ("b.log", 20, 100),
                ("c.log", 10, 200),
                ("d.log", 40, 300),
            ] {
                hits.push(RawHit::file(dir.join(name), size, modified, None, 0));
            }
            hits
        };
        let smallest = SortOrder {
            key: SortKey::Size,
            ascending: true,
        };
        let (chosen, truncated) = cut_in_order(hits(), smallest, 4, &[], "", true).unwrap();
        assert!(truncated);
        let chosen: Vec<PathBuf> = chosen.into_iter().map(|hit| hit.entry.path).collect();
        // The folder and the three smallest files, as a search without the
        // sort lists those four.
        let mut ranked = hits();
        ranked.retain(|hit| !hit.path.ends_with("d.log"));
        ranked.sort_by(by_rank);
        let ranked: Vec<PathBuf> = ranked.into_iter().map(|hit| hit.path).collect();
        assert_eq!(chosen, ranked);
        let files = ["c.log", "a.log", "b.log"].map(|name| dir.join(name));
        assert_eq!(ranked[..3], files);
        assert_eq!(ranked[3], dir);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn hits_are_sorted_before_the_cut_as_their_entries_are_listed() {
        let hits = || -> Vec<RawHit> {
            [
                ("/r/b/notes10.txt", 40, 300),
                ("/r/a/Notes2.txt", 40, 100),
                ("/r/a/empty.md", 0, 0),
                ("/r/c/photo.png", 7000, 200),
                ("/r/a/photo.png", 7000, 200),
            ]
            .into_iter()
            .map(|(path, size, modified)| RawHit::file(path.into(), size, modified, None, 0))
            .collect()
        };
        for key in [
            SortKey::Name,
            SortKey::Modified,
            SortKey::Size,
            SortKey::Kind,
            SortKey::Folder,
        ] {
            for ascending in [true, false] {
                let order = SortOrder { key, ascending };
                let mut raw = hits();
                assert!(sort_before_cut(&mut raw, order, 1, &[]));
                let entries: Vec<FileEntry> = raw
                    .into_iter()
                    .filter_map(|hit| hit.into_hit("", true))
                    .map(|hit| hit.entry)
                    .collect();
                assert_eq!(entries.len(), 5);
                let mut listed = entries.clone();
                listed.sort_by(|a, b| listing::compare(a, b, order));
                assert_eq!(entries, listed, "{order:?}");
            }
        }
    }

    #[test]
    fn a_sort_by_a_date_on_the_disk_reads_only_the_best_hits() {
        // Best first: a folder, then a file, and so on.
        let hits = || -> Vec<RawHit> {
            (0..SORT_READS + 10)
                .flat_map(|n| {
                    [
                        RawHit::dir(format!("/nowhere/folder-{n}").into(), 0),
                        RawHit::file(format!("/nowhere/file-{n}").into(), 0, 0, None, 0),
                    ]
                })
                .collect()
        };
        let sorted = |key: SortKey| {
            let order = SortOrder {
                key,
                ascending: true,
            };
            let mut raw = hits();
            assert!(sort_before_cut(&mut raw, order, 10, &[]));
            raw
        };
        let has = |read: &[RawHit], name: String| {
            let path = Path::new("/nowhere").join(name);
            read.iter().any(|hit| hit.path == path)
        };
        let every = 2 * (SORT_READS + 10);

        // Every hit is read for these, so the best of them all are sorted.
        for key in [SortKey::Created, SortKey::LastOpened] {
            let read = sorted(key);
            assert_eq!(read.len(), SORT_READS, "{key:?}");
            assert!(
                has(&read, format!("file-{}", SORT_READS / 2 - 1)),
                "{key:?}"
            );
            assert!(!has(&read, format!("folder-{}", SORT_READS / 2)), "{key:?}");
        }
        // The index holds when a file changed and not when a folder did, so
        // every file is sorted, with the best of the folders.
        let read = sorted(SortKey::Modified);
        assert_eq!(read.len(), every - 10);
        assert!(has(&read, format!("folder-{}", SORT_READS - 1)));
        assert!(!has(&read, format!("folder-{SORT_READS}")));
        // What the index holds takes no read, so every hit is sorted.
        assert_eq!(sorted(SortKey::Size).len(), every);
    }

    #[test]
    fn a_sort_chooses_the_hits_of_a_list_the_limit_cuts() {
        let dir = std::env::temp_dir().join(format!("fff-sorted-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ledger")).unwrap();
        // The larger a log, the longer ago it changed.
        let now = SystemTime::now();
        for (name, size, hours) in [
            ("a.log", 10, 1),
            ("b.log", 3000, 4),
            ("c.log", 200, 3),
            ("d.log", 50, 2),
        ] {
            let path = dir.join(name);
            std::fs::write(&path, vec![b'x'; size]).unwrap();
            let file = std::fs::File::options().write(true).open(&path).unwrap();
            file.set_modified(now - Duration::from_secs(hours * 3600))
                .unwrap();
        }
        // Three files and a folder with a word in their names, and a file
        // that only the folder names.
        for (name, size) in [
            ("ledger.txt", 5),
            ("my-ledger-notes.txt", 3000),
            ("xledgerx.txt", 200),
            ("ledger/huge.bin", 9000),
        ] {
            std::fs::write(dir.join(name), vec![b'x'; size]).unwrap();
        }
        let engine = Engine::new(EngineOptions {
            roots: vec![dir.clone()],
            app_dirs: Vec::new(),
            db_dir: None,
            watch: false,
            search: Default::default(),
        });
        assert!(engine.wait_ready(Duration::from_secs(10)));
        let find = |query: &str, key: SortKey, ascending: bool, limit: usize| {
            let found = engine.search(&SearchRequest {
                query: query.into(),
                limit,
                sort: Some(SortOrder { key, ascending }),
                ..Default::default()
            });
            let names: Vec<String> = found.hits.into_iter().map(|h| h.entry.name).collect();
            (names, found.truncated)
        };
        // The hits by name, as they come back best first and not sorted.
        let chosen = |query: &str, key: SortKey, ascending: bool, limit: usize| {
            let (mut names, _) = find(query, key, ascending, limit);
            names.sort();
            names
        };
        // What a search says of its list: whether a sort may choose its
        // items, as the search is made without a sort and by size.
        let may_choose = |query: &str, limit: usize| {
            let largest = SortOrder {
                key: SortKey::Size,
                ascending: false,
            };
            [None, Some(largest)].map(|sort| {
                let request = SearchRequest {
                    query: query.into(),
                    limit,
                    sort,
                    ..Default::default()
                };
                engine.search(&request).sort_chooses
            })
        };

        // Either end of all four logs, where the best two are the same two
        // whichever way the sort goes.
        let logs = |key, ascending| chosen("*.log", key, ascending, 2);
        assert_eq!(logs(SortKey::Size, false), ["b.log", "c.log"]);
        assert_eq!(logs(SortKey::Size, true), ["a.log", "d.log"]);
        assert_eq!(logs(SortKey::Modified, false), ["a.log", "d.log"]);
        assert_eq!(logs(SortKey::Modified, true), ["b.log", "c.log"]);
        assert_eq!(logs(SortKey::Name, false), ["c.log", "d.log"]);
        assert_eq!(logs(SortKey::Name, true), ["a.log", "b.log"]);
        assert!(find("*.log", SortKey::Size, false, 2).1, "two more match");
        assert_eq!(may_choose("*.log", 2), [true, true]);
        let (all, truncated) = find("*.log", SortKey::Size, false, 4);
        assert_eq!((all.len(), truncated), (4, false));
        assert_eq!(may_choose("*.log", 4), [false, false], "every match");

        // The largest three of the four names that have the word. The file
        // in the folder is larger than any and isn't among them, and the
        // best match comes first, small as it is.
        let (largest, truncated) = find("ledger", SortKey::Size, false, 3);
        assert_eq!(largest[0], "ledger.txt");
        assert_eq!(
            chosen("ledger", SortKey::Size, false, 3),
            ["ledger.txt", "my-ledger-notes.txt", "xledgerx.txt"]
        );
        assert!(truncated);
        assert_eq!(may_choose("ledger", 3), [true, true]);
        // All four fit, so the list is the one the search makes anyway. Only
        // a search made with the sort learns that there is no fifth name.
        assert_eq!(
            chosen("ledger", SortKey::Size, false, 4),
            [
                "ledger",
                "ledger.txt",
                "my-ledger-notes.txt",
                "xledgerx.txt"
            ]
        );
        assert_eq!(may_choose("ledger", 4), [true, false]);
        assert_eq!(chosen("ledger", SortKey::Size, false, 5).len(), 5);
        assert_eq!(may_choose("ledger", 5), [false, false], "every match");

        // A word with a line suffix is matched loosely and isn't one of the
        // words a name is held to, so its list stays the best matches, alone
        // or beside a word.
        for query in ["ledger:7", "ledger txt:7"] {
            let best = chosen(query, SortKey::Relevance, true, 2);
            assert!(best.contains(&"ledger.txt".to_string()), "{query}");
            assert_eq!(chosen(query, SortKey::Size, false, 2), best, "{query}");
            assert_eq!(may_choose(query, 2), [false, false], "{query}");
        }

        // A folder's date is read from the disk, where the index has none.
        let folder = CutKey::of(&RawHit::dir(dir.clone(), 0), SortKey::Modified);
        assert!(folder == CutKey::Date(listing::dir_stamp(&dir)));
        assert!(folder != CutKey::Date(None));
        let _ = std::fs::remove_dir_all(&dir);
    }

    // Left out on Windows for the reason
    // `a_search_remembers_what_it_opened_whatever_the_capitals` is.
    #[cfg(not(windows))]
    #[test]
    fn a_best_match_opened_before_stays_in_the_list_under_a_sort() {
        let dir = std::env::temp_dir().join(format!("fff-sorted-opened-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let tree = dir.join("tree");
        std::fs::create_dir_all(tree.join("ledger")).unwrap();
        // Three files and a folder with the word in their names, and the
        // largest file of all, which only the folder names.
        for (name, size) in [
            ("ledger.txt", 5),
            ("my-ledger-notes.txt", 3000),
            ("xledgerx.txt", 200),
            ("ledger/summary.pdf", 9000),
        ] {
            std::fs::write(tree.join(name), vec![b'x'; size]).unwrap();
        }
        let engine = Engine::new(EngineOptions {
            roots: vec![tree.clone()],
            app_dirs: Vec::new(),
            db_dir: Some(dir.join("db")),
            watch: false,
            search: Default::default(),
        });
        assert!(engine.wait_ready(Duration::from_secs(10)));
        let find = |sort: Option<SortOrder>| {
            let found = engine.search(&SearchRequest {
                query: "ledger".into(),
                limit: 3,
                sort,
                ..Default::default()
            });
            let mut names: Vec<String> = found.hits.into_iter().map(|h| h.entry.name).collect();
            let first = names[0].clone();
            names.sort();
            (first, names, found.sort_chooses)
        };
        let largest = Some(SortOrder {
            key: SortKey::Size,
            ascending: false,
        });

        // Four names for three places, so the sort chooses the largest.
        let (_, names, chooses) = find(largest);
        assert_eq!(names, ["ledger.txt", "my-ledger-notes.txt", "xledgerx.txt"]);
        assert!(chooses);

        // Opened from this search, the file in the folder is its best match.
        engine.track_open(&tree.join("ledger/summary.pdf"), Some("ledger"));
        let (first, best, chooses) = find(None);
        assert_eq!(first, "summary.pdf");
        assert_eq!(best, ["ledger", "ledger.txt", "summary.pdf"]);
        assert!(!chooses, "a sort would take the best match out");
        // So the list stays the best matches whatever it is sorted by.
        assert_eq!(find(largest), (first, best, false));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_sort_chooses_among_more_matches_than_a_search_ranks() {
        let dir = std::env::temp_dir().join(format!("fff-sorted-wide-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // A search for two items is handed the 2,000 that changed last: the
        // files score the same, and there are more of them than it looks
        // through for where such a group ends.
        for n in 0..4_050 {
            std::fs::write(dir.join(format!("new-{n:04}.log")), "x").unwrap();
        }
        // The largest of them all changed before any of those.
        let old = dir.join("old.log");
        std::fs::write(&old, vec![b'x'; 5000]).unwrap();
        let file = std::fs::File::options().write(true).open(&old).unwrap();
        let day = Duration::from_secs(24 * 3600);
        file.set_modified(SystemTime::now() - day).unwrap();
        let engine = Engine::new(EngineOptions {
            roots: vec![dir.clone()],
            app_dirs: Vec::new(),
            db_dir: None,
            watch: false,
            search: Default::default(),
        });
        assert!(engine.wait_ready(Duration::from_secs(20)));

        let largest = engine.search(&SearchRequest {
            query: "*.log".into(),
            limit: 2,
            sort: Some(SortOrder {
                key: SortKey::Size,
                ascending: false,
            }),
            ..Default::default()
        });
        let names: Vec<&str> = largest.hits.iter().map(|h| h.entry.name.as_str()).collect();
        assert!(names.contains(&"old.log"), "{names:?}");
        assert!(largest.truncated);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_search_reads_dates_and_permissions_only_when_asked() {
        let dir = std::env::temp_dir().join(format!("fff-metadata-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("ledger.txt");
        std::fs::write(&file, "x").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o640)).unwrap();
        }
        let engine = Engine::new(EngineOptions {
            roots: vec![dir.clone()],
            app_dirs: Vec::new(),
            db_dir: None,
            watch: false,
            search: Default::default(),
        });
        assert!(engine.wait_ready(Duration::from_secs(10)));
        let find = |request: SearchRequest| {
            let mut hits = engine
                .search(&SearchRequest {
                    query: "ledger".into(),
                    limit: 10,
                    ..request
                })
                .hits;
            assert_eq!(hits.len(), 1);
            hits.remove(0).entry
        };
        let by = |key: SortKey| {
            Some(SortOrder {
                key,
                ascending: true,
            })
        };
        // Not every file system records when a file was made.
        let created = std::fs::metadata(&file).unwrap().created().ok();
        let mode = cfg!(unix).then_some(0o640);

        let plain = find(SearchRequest::default());
        assert_eq!(
            (plain.created, plain.mode, plain.last_opened),
            (None, None, None),
            "the index holds none of them"
        );
        let full = find(SearchRequest {
            full_metadata: true,
            ..Default::default()
        });
        assert_eq!((full.created, full.mode), (created, mode));
        assert_eq!(full.last_opened, None);
        assert_eq!(full.size, Some(1), "the rest is as the index has it");
        let opened = find(SearchRequest {
            last_opened: true,
            ..Default::default()
        });
        assert!(opened.last_opened.is_some());
        assert_eq!(opened.mode, None);

        // A sort by one of the dates reads it without being asked.
        let sorted = find(SearchRequest {
            sort: by(SortKey::Created),
            ..Default::default()
        });
        assert_eq!((sorted.created, sorted.mode), (created, mode));
        let sorted = find(SearchRequest {
            sort: by(SortKey::LastOpened),
            ..Default::default()
        });
        assert!(sorted.last_opened.is_some());
        assert_eq!(
            find(SearchRequest {
                sort: by(SortKey::Size),
                ..Default::default()
            })
            .mode,
            None
        );

        // A file that has gone since it was indexed is listed as it was.
        std::fs::remove_file(&file).unwrap();
        let gone = find(SearchRequest {
            full_metadata: true,
            last_opened: true,
            ..Default::default()
        });
        assert_eq!(
            (gone.created, gone.mode, gone.last_opened),
            (None, None, None)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_content_search_told_to_stop_reads_no_more_than_a_few_files() {
        let dir = std::env::temp_dir().join(format!("fff-grep-stop-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let roots = vec![dir.join("one"), dir.join("two")];
        for root in &roots {
            std::fs::create_dir_all(root).unwrap();
            for n in 0..200 {
                std::fs::write(root.join(format!("{n}.txt")), "needle\n").unwrap();
            }
        }
        let engine = Engine::new(EngineOptions {
            roots,
            app_dirs: Vec::new(),
            db_dir: None,
            watch: false,
            search: Default::default(),
        });
        assert!(engine.wait_ready(Duration::from_secs(10)));
        let request = GrepRequest {
            patterns: vec!["needle".into()],
            limit: 1000,
            ..Default::default()
        };
        assert_eq!(engine.grep(&request).hits.len(), 400);

        let stop = Arc::new(AtomicBool::new(false));
        let whole = engine.grep_cancellable(&request, Some(&stop));
        assert_eq!(whole.hits.len(), 400, "nothing told it to stop");

        // fff-search looks at the flag every eighth file, and always reads
        // the first one.
        stop.store(true, Ordering::Relaxed);
        let cut = engine.grep_cancellable(&request, Some(&stop));
        assert!(!cut.hits.is_empty());
        assert!(cut.hits.len() < 50, "{} hits", cut.hits.len());
        assert!(cut.files_searched < 50, "{} files", cut.files_searched);
        assert!(
            cut.hits
                .iter()
                .all(|hit| hit.path.parent().is_some_and(|p| p.ends_with("one"))),
            "the second location isn't searched at all"
        );
        assert!(!cut.stopped, "it wasn't the time limit that ended it");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_content_search_says_when_its_limit_left_matches_out() {
        let dir = std::env::temp_dir().join(format!("fff-grep-more-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for n in 0..30 {
            std::fs::write(dir.join(format!("{n:02}.txt")), "needle\n".repeat(25)).unwrap();
        }
        let engine = Engine::new(EngineOptions {
            roots: vec![dir.clone()],
            app_dirs: Vec::new(),
            db_dir: None,
            watch: false,
            search: Default::default(),
        });
        assert!(engine.wait_ready(Duration::from_secs(10)));
        let grep = |limit: usize, per_file: usize| {
            engine.grep(&GrepRequest {
                patterns: vec!["needle".into()],
                limit,
                per_file,
                ..Default::default()
            })
        };
        let files = |response: &GrepResponse| {
            let paths: HashSet<&PathBuf> = response.hits.iter().map(|hit| &hit.path).collect();
            paths.len()
        };

        // With one match kept for a file, the limit counts files.
        let ten = grep(10, 1);
        assert_eq!((ten.hits.len(), files(&ten)), (10, 10));
        assert!(ten.more, "twenty more files have the word");
        assert!(!ten.stopped);

        let all = grep(100, 1);
        assert_eq!((all.hits.len(), files(&all)), (30, 30));
        assert!(!all.more);
        assert!(!all.stopped);

        // A limit met by the last file there is left nothing out.
        let exact = grep(30, 1);
        assert_eq!(files(&exact), 30);
        assert!(!exact.more);

        // The limit is in matches: twenty for a file reach 240 in twelve files.
        let lines = grep(240, 20);
        assert_eq!((lines.hits.len(), files(&lines)), (240, 12));
        assert!(lines.more);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_content_search_says_when_its_limit_left_out_part_of_a_later_root() {
        let dir = std::env::temp_dir().join(format!("fff-grep-roots-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let roots = vec![dir.join("one"), dir.join("two")];
        for (root, count) in roots.iter().zip([5, 18]) {
            std::fs::create_dir_all(root).unwrap();
            for n in 0..count {
                std::fs::write(root.join(format!("{n}.txt")), "needle\n").unwrap();
            }
        }
        let engine = Engine::new(EngineOptions {
            roots,
            app_dirs: Vec::new(),
            db_dir: None,
            watch: false,
            search: Default::default(),
        });
        assert!(engine.wait_ready(Duration::from_secs(10)));
        let grep = |limit: usize| {
            engine.grep(&GrepRequest {
                patterns: vec!["needle".into()],
                limit,
                per_file: 1,
                ..Default::default()
            })
        };
        let in_one = |response: &GrepResponse| {
            let one = |hit: &&GrepHit| hit.path.parent().is_some_and(|p| p.ends_with("one"));
            response.hits.iter().filter(one).count()
        };

        // The first root has just the five, and the second isn't searched.
        let first = grep(5);
        assert_eq!((first.hits.len(), in_one(&first)), (5, 5));
        assert!(first.more, "the second root may have the word too");

        // The second root has eighteen, and fifteen of them fit.
        let most = grep(20);
        assert_eq!((most.hits.len(), in_one(&most)), (20, 5));
        assert!(most.more, "three matches of the second root were left out");

        let all = grep(23);
        assert_eq!((all.hits.len(), in_one(&all)), (23, 5));
        assert!(!all.more, "the limit was met by the last match there is");
        assert!(!all.stopped);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_folder_with_a_space_in_its_name_isnt_crowded_out_of_a_content_search() {
        let dir = std::env::temp_dir().join(format!("fff-grep-space-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // fff-search looks inside newer files first and ends at a full page.
        // Were the folder searched along with everything around it, the
        // fifty files elsewhere would fill the page before its own came up.
        let folder = dir.join("my folder");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::create_dir_all(dir.join("elsewhere")).unwrap();
        let hour_ago = SystemTime::now() - Duration::from_secs(3600);
        for n in 0..3 {
            let path = folder.join(format!("{n}.txt"));
            std::fs::write(&path, "needle\n").unwrap();
            let file = std::fs::File::options().write(true).open(&path).unwrap();
            file.set_modified(hour_ago).unwrap();
        }
        for n in 0..50 {
            std::fs::write(dir.join(format!("elsewhere/{n}.txt")), "needle\n").unwrap();
        }
        let engine = Engine::new(EngineOptions {
            roots: vec![dir.clone()],
            app_dirs: Vec::new(),
            db_dir: None,
            watch: false,
            search: Default::default(),
        });
        assert!(engine.wait_ready(Duration::from_secs(10)));
        let grep = |patterns: &[&str], limit: usize| {
            engine.grep(&GrepRequest {
                patterns: patterns.iter().map(|p| p.to_string()).collect(),
                scope: Some(folder.clone()),
                limit,
                per_file: 1,
                ..Default::default()
            })
        };

        // Only the folder's own files are looked inside.
        let found = grep(&["needle"], 10);
        assert_eq!(found.hits.len(), 3);
        assert!(!found.more);
        assert_eq!((found.files_with_matches, found.files_searched), (3, 3));

        // So the limit counts the folder's files and no others.
        let cut = grep(&["needle"], 2);
        assert_eq!(cut.hits.len(), 2);
        assert!(cut.more, "the folder's third file was left out");

        // Several patterns keep to the folder as one does.
        let either = grep(&["needle", "zzz"], 10);
        assert_eq!((either.hits.len(), either.files_with_matches), (3, 3));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_folder_with_a_space_in_its_name_isnt_crowded_out_of_a_name_search() {
        let dir = std::env::temp_dir().join(format!("fff-find-space-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // More names elsewhere match better than a search ever keeps of
        // fff-search's hits: 20,000 at the most, and the ones that match
        // like the last of those. Were the folder searched along with
        // everything around it, its own file would not be among them.
        let folder = dir.join("my folder");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("n-e-e-d-l-e.txt"), "").unwrap();
        for part in 0..21 {
            let elsewhere = dir.join(format!("elsewhere/{part:02}"));
            std::fs::create_dir_all(&elsewhere).unwrap();
            for n in 0..1000 {
                std::fs::write(elsewhere.join(format!("needle-{n:03}.txt")), "").unwrap();
            }
        }
        let engine = Engine::new(EngineOptions {
            roots: vec![dir.clone()],
            app_dirs: Vec::new(),
            db_dir: None,
            watch: false,
            search: Default::default(),
        });
        assert!(engine.wait_ready(Duration::from_secs(60)));
        let found = engine.search(&SearchRequest {
            query: "needle".into(),
            scope: Some(folder),
            limit: 10,
            ..Default::default()
        });
        let names: Vec<&str> = found.hits.iter().map(|h| h.entry.name.as_str()).collect();
        assert_eq!(names, ["n-e-e-d-l-e.txt"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_folders_glob_has_its_name_letter_for_letter() {
        let glob = |rel: &str| folder_glob(Path::new(rel));
        assert_eq!(glob("a/b"), "a/b/**");
        assert_eq!(glob("Tax Returns [2024]"), "Tax Returns [[]2024[]]/**");
        // Outside a set, nothing else in a name means anything to a glob.
        assert_eq!(glob("q*r? x{a,b} !new-^"), "q[*]r[?] x[{]a,b[}] !new-^/**");
        // A backslash is part of a name, except on Windows, where it is
        // between two names.
        let backslash = if cfg!(windows) { "a/b/**" } else { r"a[\]b/**" };
        assert_eq!(glob(r"a\b"), backslash);
    }

    #[test]
    fn a_search_of_one_folder_takes_the_folders_name_letter_for_letter() {
        let dir = std::env::temp_dir().join(format!("fff-scope-names-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // Read as a glob, each name matches the folder beside it and not the
        // folder that has it: `[slug]` is one of four letters, `{a,b}` is an
        // `a` or a `b`. Read as one more word of the search, `!new` leaves
        // out the folder beside it.
        let mut folders = vec![
            ("My Docs [old]", "My Docs o"),
            ("app/[slug]", "app/s"),
            ("photos[2024]", "photos2"),
            ("x{a,b}", "xa"),
            ("!new", "new"),
        ];
        // Windows has no names with these in them.
        if cfg!(unix) {
            folders.extend([("q*r?", "qxxry"), (r"back\slash", "back/slash")]);
        }
        for (folder, beside) in &folders {
            for parent in [folder, beside] {
                std::fs::create_dir_all(dir.join(parent)).unwrap();
                std::fs::write(dir.join(parent).join("needle.txt"), "needle\n").unwrap();
            }
        }
        for parent in ["My Docs [old]", "My Docs o"] {
            std::fs::create_dir_all(dir.join(parent).join("archive")).unwrap();
            std::fs::write(dir.join(parent).join("archive/kept.txt"), "kept\n").unwrap();
        }
        let engine = Engine::new(EngineOptions {
            roots: vec![dir.clone()],
            app_dirs: Vec::new(),
            db_dir: None,
            watch: false,
            search: Default::default(),
        });
        assert!(engine.wait_ready(Duration::from_secs(10)));

        for (folder, _) in &folders {
            let scope = dir.join(folder);
            // The root is spelled another way in a hit's path on some
            // systems, so a hit is known by the end of its path.
            let own = Path::new(folder).join("needle.txt");
            // With folders in the results, as in the window, and without.
            for files_only in [false, true] {
                let by_name = engine.search(&SearchRequest {
                    query: "needle".into(),
                    scope: Some(scope.clone()),
                    limit: 10,
                    files_only,
                    ..Default::default()
                });
                let found: Vec<&Path> = by_name.hits.iter().map(|h| &*h.entry.path).collect();
                assert!(
                    matches!(found[..], [path] if path.ends_with(&own)),
                    "{found:?}"
                );
                assert_eq!(
                    by_name.total_matched, 1,
                    "{folder}: only its own are matched"
                );
            }

            for patterns in [vec!["needle"], vec!["needle", "zzz"]] {
                let inside = engine.grep(&GrepRequest {
                    patterns: patterns.iter().map(|p| p.to_string()).collect(),
                    scope: Some(scope.clone()),
                    limit: 10,
                    ..Default::default()
                });
                let found: Vec<&Path> = inside.hits.iter().map(|h| &*h.path).collect();
                assert!(
                    matches!(found[..], [path] if path.ends_with(&own)),
                    "{found:?}"
                );
                assert_eq!(inside.files_with_matches, 1, "{folder} {patterns:?}");
            }
        }

        // Folders are kept to the folder the same way.
        let folders_inside = engine.search(&SearchRequest {
            query: "archive".into(),
            scope: Some(dir.join("My Docs [old]")),
            kind: KindFilter::Folder,
            limit: 10,
            ..Default::default()
        });
        let names: Vec<&str> = folders_inside
            .hits
            .iter()
            .map(|h| h.entry.name.as_str())
            .collect();
        assert_eq!(names, ["archive"]);
        assert_eq!(folders_inside.total_matched, 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_content_search_of_one_folder_never_looks_outside_it() {
        let dir = std::env::temp_dir().join(format!("fff-grep-inside-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("plain")).unwrap();
        std::fs::create_dir_all(dir.join("other")).unwrap();
        let css = "color: red !important\nsee src/ and *.rs\nif a != b\n";
        std::fs::write(dir.join("plain/style.css"), css).unwrap();
        std::fs::write(dir.join("plain/glob.rs"), "let sources = \"*.rs\";\n").unwrap();
        std::fs::write(dir.join("plain/empty.txt"), "nothing to find\n").unwrap();
        // The same lines outside the folder, and a `zzz` with the folder's
        // glob after it. fff-search has a second search of its own for a
        // search with a filter in it that found nothing: it looks in every
        // file of the root for all the text it was given, which has the
        // glob in it when the glob is written into the search.
        let trap = format!("{css}zzz plain/**\n");
        std::fs::write(dir.join("other/trap.txt"), trap).unwrap();
        let index = |root: PathBuf| {
            let engine = Engine::new(EngineOptions {
                roots: vec![root],
                app_dirs: Vec::new(),
                db_dir: None,
                watch: false,
                search: Default::default(),
            });
            assert!(engine.wait_ready(Duration::from_secs(10)));
            engine
        };
        let grep = |engine: &Engine, scope: Option<PathBuf>, pattern: &str| {
            let found = engine.grep(&GrepRequest {
                patterns: vec![pattern.into()],
                scope,
                limit: 10,
                ..Default::default()
            });
            let mut lines: Vec<String> = found
                .hits
                .iter()
                .map(|h| format!("{}:{}", display_name(&h.path), h.line))
                .collect();
            lines.sort();
            (lines, found.files_with_matches)
        };
        let engine = index(dir.clone());
        let inside = |pattern: &str| grep(&engine, Some(dir.join("plain")), pattern);

        // A word the folder doesn't have is found nowhere.
        assert_eq!(inside("zzz"), (vec![], 0));

        // Text that reads as a filter is searched for as it is: an
        // exclusion, a folder, and an extension, which is looked for in the
        // files that have it when one of those has the text.
        assert_eq!(inside("!important"), (vec!["style.css:1".into()], 1));
        assert_eq!(inside("src/"), (vec!["style.css:2".into()], 1));
        assert_eq!(inside("*.rs"), (vec!["glob.rs:1".into()], 1));
        assert_eq!(inside("a != b"), (vec!["style.css:3".into()], 1));
        // Beside a word, a filter that leaves the folder no file with the
        // word in it was text after all.
        assert_eq!(inside("and *.rs"), (vec!["style.css:2".into()], 1));

        // Each is what fff-search finds by itself where the folder is all
        // there is to search: as a search location of its own.
        let alone = index(dir.join("plain"));
        for pattern in ["zzz", "!important", "src/", "*.rs", "a != b", "and *.rs"] {
            assert_eq!(inside(pattern), grep(&alone, None, pattern), "{pattern}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_content_search_told_to_stop_makes_no_second_search_of_a_folder() {
        let dir = std::env::temp_dir().join(format!("fff-grep-again-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("docs")).unwrap();
        std::fs::write(dir.join("docs/notes.md"), "list the *.rs files\n").unwrap();
        std::fs::write(dir.join("docs/main.rs"), "fn main() {}\n").unwrap();
        std::fs::write(dir.join("outside.md"), "nothing\n").unwrap();
        let engine = Engine::new(EngineOptions {
            roots: vec![dir.clone()],
            app_dirs: Vec::new(),
            db_dir: None,
            watch: false,
            search: Default::default(),
        });
        assert!(engine.wait_ready(Duration::from_secs(10)));
        let request = GrepRequest {
            patterns: vec!["the *.rs".into()],
            scope: Some(dir.join("docs")),
            limit: 10,
            ..Default::default()
        };
        // No file with the extension has the word, so the search is made
        // again for all of its text.
        assert_eq!(engine.grep(&request).hits.len(), 1);

        // fff-search looks at the flag at every eighth file, so the first
        // search, of the one file with the extension, runs to its end. The
        // second isn't made.
        let stop = Arc::new(AtomicBool::new(true));
        let cut = engine.grep_cancellable(&request, Some(&stop));
        assert!(cut.hits.is_empty());
        assert!(!cut.stopped, "it wasn't the time limit that ended it");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_full_page_isnt_taken_for_the_time_limit() {
        // A page of ten with the next page's first file, and the time up.
        assert_eq!(page_end(10, 10, 5, true), PageEnd::Full);
        assert_eq!(page_end(3, 10, 5, true), PageEnd::Stopped);
        assert_eq!(page_end(3, 10, 0, true), PageEnd::Complete);
        // Short of a page with time left: the search was told to stop.
        assert_eq!(page_end(3, 10, 5, false), PageEnd::Full);
        assert_eq!(page_end(10, 10, 0, false), PageEnd::Complete);
    }

    #[test]
    fn the_roots_of_a_content_search_share_one_time_limit() {
        let secs = Duration::from_secs;
        assert_eq!(root_budget_ms(5, secs(0)), Some(5000));
        assert_eq!(root_budget_ms(5, secs(2)), Some(3000));
        assert_eq!(root_budget_ms(5, secs(5)), None);
        assert_eq!(root_budget_ms(5, secs(6)), None);
        // A last moment isn't rounded down to 0, which would be no limit.
        assert_eq!(root_budget_ms(5, Duration::from_micros(4_999_600)), Some(1));
        assert_eq!(root_budget_ms(0, secs(600)), Some(0));
    }

    #[test]
    fn search_settings_change_content_search() {
        let dir = std::env::temp_dir().join(format!("fff-settings-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.txt"), "Hello there\n").unwrap();
        std::fs::write(dir.join("b.txt"), "hello there\n").unwrap();
        std::fs::write(dir.join("small.txt"), "needle\n").unwrap();
        let big = format!("needle\n{}\n", "x".repeat(2 * 1024 * 1024));
        std::fs::write(dir.join("big.txt"), big).unwrap();
        let engine = Engine::new(EngineOptions {
            roots: vec![dir.clone()],
            app_dirs: Vec::new(),
            db_dir: None,
            watch: false,
            search: Default::default(),
        });
        assert!(engine.wait_ready(Duration::from_secs(10)));
        let grep = |text: &str| {
            let mut names: Vec<String> = engine
                .grep(&GrepRequest {
                    patterns: vec![text.into()],
                    limit: 50,
                    ..Default::default()
                })
                .hits
                .iter()
                .map(|h| display_name(&h.path))
                .collect();
            names.sort();
            names
        };
        let set = |edit: &dyn Fn(&mut SearchSettings)| {
            let mut settings = engine.search_settings();
            edit(&mut settings);
            engine.set_search_settings(settings);
        };

        // Smart: lowercase ignores case, a capital letter matches it.
        assert_eq!(grep("hello"), ["a.txt", "b.txt"]);
        assert_eq!(grep("Hello"), ["a.txt"]);
        set(&|s| s.case = SearchCase::Sensitive);
        assert_eq!(grep("hello"), ["b.txt"]);
        set(&|s| s.case = SearchCase::Insensitive);
        assert_eq!(grep("Hello"), ["a.txt", "b.txt"]);

        assert_eq!(grep("needle"), ["big.txt", "small.txt"]);
        set(&|s| s.max_file_size_mb = 1);
        assert_eq!(grep("needle"), ["small.txt"]);

        set(&|s| s.max_file_size_mb = 10);
        assert_eq!(grep("needle"), ["big.txt", "small.txt"]);

        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// An empty folder for one test, holding `root` and `data`.
    fn saved_dirs(name: &str) -> Result<(PathBuf, PathBuf), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("fff-saved-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (root, data) = (dir.join("root"), dir.join("data"));
        std::fs::create_dir_all(root.join("folder"))?;
        for file in ["kept.txt", "gone.txt", "folder/inner.txt"] {
            std::fs::write(root.join(file), "1")?;
        }
        Ok((root, data))
    }

    /// An engine that saves the index of `root` in `data`.
    fn saving_engine(root: &Path, data: &Path, watch: bool) -> Arc<Engine> {
        Engine::new(EngineOptions {
            roots: vec![root.to_path_buf()],
            app_dirs: Vec::new(),
            db_dir: Some(data.to_path_buf()),
            watch,
            search: Default::default(),
        })
    }

    fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !done() {
            assert!(Instant::now() < deadline, "timed out: {what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// The names of the files saved in `data`, sorted.
    fn saved_files(data: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(data.join("indexes"))
            .map(|dir| {
                dir.flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    // A save in progress writes to a hidden file first.
                    .filter(|name| !name.starts_with('.'))
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }

    /// Scan `root` once and save its index, as a run of the app does.
    fn save_once(root: &Path, data: &Path) {
        let engine = saving_engine(root, data, false);
        wait_until("the scan is saved", || saved_files(data).len() == 1);
        drop(engine);
    }

    #[test]
    fn a_saved_index_answers_until_the_scan_ends() -> Result<(), Box<dyn std::error::Error>> {
        let (root, data) = saved_dirs("answers")?;
        let first = saving_engine(&root, &data, false);
        wait_until("the scan is saved", || saved_files(&data).len() == 1);
        // A file added since the scan is saved beside it.
        std::fs::write(root.join("added.txt"), "1")?;
        if let Some(index) = first.read_indexes().roots.first()
            && let Some(picker) = index.write()?.as_mut()
        {
            picker.handle_create_or_modify(root.join("added.txt"));
        }
        first.save_indexes();
        assert_eq!(saved_files(&data).len(), 2);

        // A root whose first scan never ends, with the saved index open.
        let engine = engine_on(&root, false)?;
        let settings = engine.search_settings();
        let index = RootIndex {
            path: root.clone(),
            canonical: std::fs::canonicalize(&root)?,
            picker: SharedFilePicker::default(),
            saved: SharedFilePicker::default(),
            watches: Arc::default(),
            followed: Arc::default(),
            rules: IndexRules::default(),
        };
        assert_eq!(index.pending(), 2, "a saved index and a scan are to come");
        SavedIndexes::new(data.join("indexes")).open(
            &Key::new(&root, false, &IndexRules::default()),
            &index.saved,
            &engine.frecency,
            picker_options(&root, false, &settings),
        );
        engine.indexes.write().map_err(|err| err.to_string())?.roots = vec![index];

        assert!(engine.wait_ready(Duration::ZERO), "it can be searched");
        assert!(engine.is_scanning(), "and still says it's scanning");
        assert_eq!(engine.pending(None), 1, "only the scan is to come");
        let all = ["added.txt", "gone.txt", "inner.txt", "kept.txt"];
        assert_eq!(names(&engine.list(false, None, 0)), all);
        let found = engine.search(&SearchRequest {
            query: "added".into(),
            limit: 10,
            ..Default::default()
        });
        assert!(found.indexing, "the window searches again after the scan");
        assert_eq!(found.hits[0].entry.name, "added.txt");

        // Trash and Put Back reach the saved index too.
        let away = data.join("away");
        let leaving = Leaving::note([root.join("folder"), root.join("added.txt")]);
        std::fs::remove_file(root.join("added.txt"))?;
        std::fs::rename(root.join("folder"), &away)?;
        assert_eq!(engine.forget(&leaving.gone()), 2);
        assert_eq!(
            names(&engine.list(false, None, 0)),
            ["gone.txt", "kept.txt"]
        );
        std::fs::rename(&away, root.join("folder"))?;
        assert_eq!(engine.remember(&[root.join("folder")]), 1);
        assert_eq!(
            names(&engine.list(false, None, 0)),
            ["gone.txt", "inner.txt", "kept.txt"]
        );
        let _ = std::fs::remove_dir_all(data.with_file_name(""));
        Ok(())
    }

    #[test]
    fn a_saved_index_answers_every_search_as_the_scanned_one_does()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("fff-saved-every-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (root, data) = (dir.join("root"), dir.join("data"));
        let (outside, apps) = (dir.join("outside"), dir.join("Applications"));
        // Each with what it holds, which is also how the sizes differ.
        for (file, text) in [
            ("notes/todo.txt", "a needle\n"),
            ("notes/todo-items/first.md", "one\n"),
            ("meeting-notes/todo-agenda.txt", "agenda\n"),
            ("other/notes-todo.txt", "x"),
            ("Docs/Tax Return.pdf", "pdf"),
            ("Docs/Tax Return 2024.pdf", "pdf 2024"),
            ("Docs/budget.txt", "needle\nneedle\n"),
            ("Docs/debug-test.log", "log"),
            ("Docs/README.md", "read me\n"),
            ("Docs/readme.txt", "read"),
            ("Docs/safari-bookmarks.html", "<html>"),
            // Its accents in one character each, and apart from the letters.
            ("Docs/R\u{e9}sum\u{e9}.pdf", "cv"),
            ("Finder/Re\u{301}sume\u{301}.pdf", "cv too"),
        ] {
            let path = root.join(file);
            std::fs::create_dir_all(path.parent().ok_or("a file in a folder")?)?;
            std::fs::write(path, text)?;
        }
        std::fs::create_dir_all(&outside)?;
        std::fs::write(outside.join("todo-elsewhere.txt"), "needle\n")?;
        std::fs::create_dir_all(apps.join("Safari.app"))?;

        let scanned = saving_engine(&root, &data, false);
        wait_until("the scan is saved", || saved_files(&data).len() == 1);
        // A root whose first scan never ends, with the saved index open.
        let saved = engine_on(&root, false)?;
        let index = RootIndex {
            path: root.clone(),
            canonical: std::fs::canonicalize(&root)?,
            picker: SharedFilePicker::default(),
            saved: SharedFilePicker::default(),
            watches: Arc::default(),
            followed: Arc::default(),
            rules: IndexRules::default(),
        };
        SavedIndexes::new(data.join("indexes")).open(
            &Key::new(&root, false, &IndexRules::default()),
            &index.saved,
            &saved.frecency,
            picker_options(&root, false, &saved.search_settings()),
        );
        saved.indexes.write().map_err(|err| err.to_string())?.roots = vec![index];
        for engine in [&scanned, &saved] {
            engine.set_app_dirs(std::slice::from_ref(&apps));
        }

        // An answer without how long it took and whether a scan was running.
        let answer = |found: SearchResponse| SearchResponse {
            elapsed: Duration::ZERO,
            indexing: false,
            ..found
        };
        let request = |query: &str| SearchRequest {
            query: query.into(),
            limit: 20,
            ..Default::default()
        };
        // A sort that chooses among more matches than the limit.
        let largest = SearchRequest {
            sort: Some(SortOrder {
                key: SortKey::Size,
                ascending: false,
            }),
            limit: 2,
            ..request("todo")
        };
        assert!(scanned.search(&largest).sort_chooses);
        let requests = [
            request("todo"),
            request("tax return"),
            request("README"),
            request(r#""Tax Return""#),
            request("*.md"),
            request("notes/** todo"),
            request("/notes/ todo"),
            request("todo !notes/"),
            request("r\u{e9}sum\u{e9}"),
            request("re\u{301}sume\u{301}"),
            request("resume"),
            // A near miss, and one letter.
            request("bduget"),
            request("a"),
            // An app, which no index holds, beside a file.
            request("safari"),
            SearchRequest {
                kind: KindFilter::Folder,
                ..request("notes")
            },
            SearchRequest {
                kind: KindFilter::Document,
                ..request("todo")
            },
            SearchRequest {
                files_only: true,
                ..request("notes")
            },
            largest,
            SearchRequest {
                scope: Some(root.join("notes")),
                ..request("todo")
            },
            // The same folder, spelled another way than the index has it.
            SearchRequest {
                scope: Some(root.join("other/../notes")),
                ..request("todo")
            },
        ];
        for req in &requests {
            let (was, is) = (scanned.search(req), saved.search(req));
            assert!(!was.hits.is_empty(), "{:?} lists something", req.query);
            assert!(!was.indexing, "{:?}", req.query);
            assert!(is.indexing, "{:?}: the scan is still to come", req.query);
            assert_eq!(answer(is), answer(was), "{:?}", req.query);
            // A better index is still to come for the same search.
            let scope = req.scope.as_deref();
            assert_eq!(
                (scanned.pending(scope), saved.pending(scope)),
                (0, 1),
                "{scope:?}"
            );
        }

        // A folder outside the search locations has an index of its own,
        // which is whole while the location's is still to come.
        let elsewhere = SearchRequest {
            scope: Some(outside.clone()),
            ..request("todo")
        };
        for engine in [&scanned, &saved] {
            assert!(engine.prepare(Some(&outside), Duration::from_secs(10)));
        }
        let (was, is) = (scanned.search(&elsewhere), saved.search(&elsewhere));
        assert_eq!(is.hits.len(), 1);
        assert!(!is.indexing);
        assert_eq!(saved.pending(Some(&outside)), 0);
        assert_eq!(answer(is), answer(was));

        for (dirs, query) in [
            (false, None),
            (true, None),
            (false, Some("todo")),
            (true, Some("notes")),
        ] {
            let listed = names(&saved.list(dirs, query, 0));
            assert!(!listed.is_empty(), "{dirs} {query:?}");
            assert_eq!(listed, names(&scanned.list(dirs, query, 0)), "{query:?}");
        }

        let lines = |found: GrepResponse| {
            let mut lines: Vec<(PathBuf, u64)> =
                found.hits.into_iter().map(|h| (h.path, h.line)).collect();
            lines.sort();
            lines
        };
        let contents = GrepRequest {
            patterns: vec!["needle".into()],
            limit: 100,
            ..Default::default()
        };
        let found = saved.grep(&contents);
        assert!(found.indexing);
        let found = lines(found);
        assert_eq!(found.len(), 3);
        assert_eq!(found, lines(scanned.grep(&contents)));
        // As the window searches, ready to be told to stop.
        let go_on = Arc::new(AtomicBool::new(false));
        assert_eq!(
            found,
            lines(saved.grep_cancellable(&contents, Some(&go_on)))
        );
        let in_notes = GrepRequest {
            scope: Some(root.join("other/../notes")),
            ..contents.clone()
        };
        let found = lines(saved.grep(&in_notes));
        assert_eq!(found.len(), 1);
        assert_eq!(found, lines(scanned.grep(&in_notes)));
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn a_restored_root_catches_up_and_is_watched() -> Result<(), Box<dyn std::error::Error>> {
        let (root, data) = saved_dirs("catches-up")?;
        save_once(&root, &data);
        // Changes made while the app is closed.
        std::fs::remove_file(root.join("gone.txt"))?;
        std::fs::write(root.join("new.txt"), "1")?;

        let engine = saving_engine(&root, &data, true);
        wait_until("the scan ends", || !engine.is_scanning());
        let listed = || names(&engine.list(false, None, 0));
        assert_eq!(listed(), ["inner.txt", "kept.txt", "new.txt"]);

        let index = engine.read_indexes().roots[0].clone();
        wait_until("the saved index is closed", || {
            index.saved.read().is_ok_and(|saved| saved.is_none())
        });
        assert!(index.picker.wait_for_watcher(Duration::from_secs(10)));
        std::fs::write(root.join("later.txt"), "1")?;
        wait_until("the watcher adds a file", || {
            listed().contains(&"later.txt".to_string())
        });
        let _ = std::fs::remove_dir_all(data.with_file_name(""));
        Ok(())
    }

    #[test]
    fn a_restored_root_reports_its_changes_once_it_is_scanned()
    -> Result<(), Box<dyn std::error::Error>> {
        let (root, data) = saved_dirs("reports")?;
        save_once(&root, &data);
        let engine = saving_engine(&root, &data, true);
        // The saved index has no watcher. The scanned one starts watching
        // when it is finished, and is the one that is asked.
        wait_until("the index reports its changes", || engine.follow_changes());
        let (before, _) = engine.changes();
        std::fs::write(root.join("later.txt"), "1")?;
        wait_until("the new file is counted", || engine.changes().0 > before);
        let _ = std::fs::remove_dir_all(data.with_file_name(""));
        Ok(())
    }

    #[test]
    fn a_damaged_saved_index_is_scanned_again() -> Result<(), Box<dyn std::error::Error>> {
        let (root, data) = saved_dirs("damaged")?;
        save_once(&root, &data);
        let file = data.join("indexes").join(&saved_files(&data)[0]);
        let whole = std::fs::read(&file)?;
        std::fs::write(&file, &whole[..whole.len() / 2])?;

        let engine = saving_engine(&root, &data, false);
        wait_until("the scan ends", || !engine.is_scanning());
        assert_eq!(
            names(&engine.list(false, None, 0)),
            ["gone.txt", "inner.txt", "kept.txt"]
        );
        wait_until("a good index replaces it", || {
            fff_search::LayerSnapshot::load(&file).is_ok()
        });
        let _ = std::fs::remove_dir_all(data.with_file_name(""));
        Ok(())
    }

    #[test]
    fn an_index_saved_under_other_rules_is_not_opened() -> Result<(), Box<dyn std::error::Error>> {
        let (root, data) = saved_dirs("other-rules")?;
        save_once(&root, &data);
        let without_rules = saved_files(&data);
        let own = lines(&["gone.txt"]);
        let mut rules = LocationRules::default();
        rules.set(&root, own.clone());
        let options = |roots: &[&PathBuf]| EngineOptions {
            roots: roots.iter().map(|root| root.to_path_buf()).collect(),
            app_dirs: Vec::new(),
            db_dir: Some(data.clone()),
            watch: false,
            search: Default::default(),
        };
        // Whether a launch that indexes the root by `rules` finds a saved
        // index to answer from.
        let opens = |rules: &IndexRules| {
            let held_back = Engine::new(options(&[]));
            let picker = SharedFilePicker::default();
            SavedIndexes::new(data.join("indexes")).open(
                &Key::new(&root, false, rules),
                &picker,
                &held_back.frecency,
                picker_options(&root, false, &SearchSettings::default()),
            );
            picker.read().is_ok_and(|picker| picker.is_some())
        };
        assert!(opens(&IndexRules::default()));
        assert!(!opens(&own), "it holds a file the rules leave out");

        let engine = Engine::with_index_rules(options(&[&root]), rules.clone());
        assert!(
            !saved_files(&data).contains(&without_rules[0]),
            "the one saved without the rules went when the root was indexed by them"
        );
        wait_until("the scan is saved", || saved_files(&data).len() == 1);
        let with_rules = saved_files(&data);
        assert_ne!(with_rules, without_rules);
        assert_eq!(
            names(&engine.list(false, None, 0)),
            ["inner.txt", "kept.txt"]
        );
        assert!(opens(&own), "the next launch by the same rules has it");
        assert!(!opens(&IndexRules::default()));

        // Rules that change while the app runs take the saved index along.
        engine.set_index_rules(LocationRules::default());
        assert!(!saved_files(&data).contains(&with_rules[0]));
        wait_until("the scan is saved", || saved_files(&data).len() == 1);
        assert_eq!(saved_files(&data), without_rules);
        drop(engine);

        // Rules that arrive while the roots are held back, as until Full
        // Disk Access is settled, remove no saved index, and count once the
        // roots are indexed.
        let held_back = Engine::new(options(&[]));
        held_back.set_index_rules(rules);
        assert_eq!(saved_files(&data), without_rules);
        held_back.set_roots(std::slice::from_ref(&root));
        wait_until("the scan ends", || !held_back.is_scanning());
        assert_eq!(
            names(&held_back.list(false, None, 0)),
            ["inner.txt", "kept.txt"]
        );
        let _ = std::fs::remove_dir_all(data.with_file_name(""));
        Ok(())
    }

    #[test]
    fn saved_indexes_go_with_their_root_or_the_setting() -> Result<(), Box<dyn std::error::Error>> {
        let (root, data) = saved_dirs("removed")?;
        save_once(&root, &data);
        // Held back until Full Disk Access is settled.
        let engine = Engine::new(EngineOptions {
            roots: Vec::new(),
            app_dirs: Vec::new(),
            db_dir: Some(data.clone()),
            watch: false,
            search: Default::default(),
        });
        assert_eq!(saved_files(&data).len(), 1, "roots held back keep theirs");

        // As a save cut short by a crash leaves behind.
        let leftover = data.join("indexes/.tmp123");
        std::fs::write(&leftover, "1")?;
        engine.set_roots(std::slice::from_ref(&root));
        assert!(!leftover.exists());
        wait_until("the scan ends", || !engine.is_scanning());
        let save = |on: bool| {
            engine.set_search_settings(SearchSettings {
                save_index: on,
                ..engine.search_settings()
            });
        };
        save(false);
        engine.save_indexes();
        assert!(saved_files(&data).is_empty(), "turned off");
        save(true);
        assert_eq!(saved_files(&data).len(), 1, "turned on");
        engine.set_roots(&[]);
        assert!(saved_files(&data).is_empty(), "the root was removed");
        let _ = std::fs::remove_dir_all(data.with_file_name(""));
        Ok(())
    }
}
