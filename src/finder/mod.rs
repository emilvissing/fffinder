//! The browser window: state, navigation, search, selection, and actions.
//! Rendering lives in the submodules.

mod bars;
mod batch_rename;
mod dialogs;
mod disk_access;
mod editor;
mod explore;
mod filter;
mod fit;
mod folder_tree;
mod fps;
mod go_to;
mod groups;
mod info;
mod inline_rename;
mod list;
mod make;
mod marquee;
mod menus;
mod nu_panel;
mod open_with;
mod pdf;
mod preview;
mod preview_images;
mod preview_pane;
mod quick_look;
mod root_rules;
mod sidebar;
mod tab_bar;
mod toolbar;
mod transfer;
mod trash;
mod views;
mod volumes;

use crate::actions::*;
use crate::model::{History, Location, Moves, SavedSearch, Selection, Step, search_title};
use crate::nushell::{self, NuRun};
use crate::theme::ui;
use fffinder_core::listing::dir_stamp;
use fffinder_core::places::{self, Place};
use fffinder_core::terminals::{self, CUSTOM, Terminal, TerminalSetting};
use fffinder_core::{
    Config, Engine, FileEntry, GrepRequest, KindFilter, ListColumn, RootStatus, SearchRequest,
    SidebarMode, SortKey, SortOrder, ViewMode, format, listing, subfolders,
};
use gpui_kit::TestSupportExt as _;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::menu::ContextMenuExt as _;
use gpui_kit::component::scroll::ScrollbarHandle as _;
use gpui_kit::component::slider::{SliderEvent, SliderState};
use gpui_kit::component::{
    ActiveTheme as _, ElementExt as _, Sizable as _, WindowExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::cell::Cell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

pub use explore::QuickLookMode;
pub use folder_tree::{NodeKey, Section};
pub use fps::ShowFps;
pub use menus::reveal_label;
pub use preview::Preview;
pub use views::path_id;

/// Shared by every window.
pub struct AppState {
    pub engine: Arc<Engine>,
    pub nu: Option<PathBuf>,
    /// Use these terminals instead of detecting them (tests).
    pub terminals: Option<Vec<Terminal>>,
}

impl Global for AppState {}

/// Look for `nu` again, at `configured` first, and use what's found. Every
/// browser observes [`AppState`] for it, so it's only written when another
/// `nu` was found than the one in use.
fn look_for_nu(configured: Option<&Path>, cx: &mut App) {
    let nu = nushell::find_nu(configured);
    if cx.global::<AppState>().nu != nu {
        cx.global_mut::<AppState>().nu = nu;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchScope {
    Computer,
    Folder,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PickerOptions {
    pub multiple: bool,
}

/// What a terminal opened by fffinder runs.
#[derive(Debug, Clone)]
pub(super) enum InTerminal {
    Nu,
    Command { program: PathBuf, args: Vec<String> },
}

/// One displayed item with its labels precomputed for fast rendering.
#[derive(Clone)]
pub struct Row {
    pub entry: FileEntry,
    pub name: SharedString,
    pub date: SharedString,
    pub size: SharedString,
    pub kind: SharedString,
    /// Parent folder (search results) or the matching line (content search).
    pub detail: SharedString,
    pub highlights: Vec<(usize, usize)>,
    /// How `LS_COLORS` draws the name, when that option is on.
    pub name_style: Option<crate::nu_env::NameStyle>,
    /// Git status (`modified`, `untracked`, …), or empty when clean.
    pub git: SharedString,
    /// How deep inside open folders the row is, in the list view's tree.
    pub depth: usize,
}

impl Row {
    fn new(entry: FileEntry, highlights: Vec<(usize, usize)>, detail: Option<String>) -> Row {
        let detail = detail.unwrap_or_else(|| entry.parent().map(tildify).unwrap_or_default());
        Row {
            name: entry.name.clone().into(),
            date: entry
                .modified
                .map(format::human_date)
                .unwrap_or_default()
                .into(),
            size: entry
                .size
                .map(format::human_size)
                .unwrap_or_else(|| "--".into())
                .into(),
            kind: entry.kind_label().into(),
            git: SharedString::default(),
            depth: 0,
            detail: detail.into(),
            highlights,
            name_style: None,
            entry,
        }
    }

    /// Get the text a list column shows for this item.
    ///
    /// # Arguments
    ///
    /// * `column` - The list view's column
    ///
    /// # Returns
    ///
    /// The text, made only now for the columns that aren't usually shown
    pub fn column_text(&self, column: ListColumn) -> SharedString {
        match column {
            ListColumn::Modified => self.date.clone(),
            ListColumn::Created => self.created(),
            ListColumn::LastOpened => self.opened(),
            ListColumn::Size => self.size.clone(),
            ListColumn::Kind => self.kind.clone(),
            ListColumn::Permissions => self.permissions(),
            ListColumn::Git => self.git.clone(),
        }
    }

    /// When the item was made, for the list view's column. This and the
    /// next two are only made for rows drawn with those columns showing.
    pub fn created(&self) -> SharedString {
        self.entry
            .created
            .map(format::human_date)
            .unwrap_or_default()
            .into()
    }

    /// When the item was last opened, for the list view's column.
    pub fn opened(&self) -> SharedString {
        self.entry
            .last_opened
            .map(format::human_date)
            .unwrap_or_default()
            .into()
    }

    /// `rwxr-xr-x`, for the list view's column. Windows has no permission
    /// bits, only read-only files.
    pub fn permissions(&self) -> SharedString {
        match (self.entry.mode, self.entry.is_dir, self.entry.readonly) {
            (Some(mode), _, _) => fffinder_core::info::mode_string(mode).into(),
            (None, true, _) => "--".into(),
            (None, false, true) => "read-only".into(),
            (None, false, false) => "read-write".into(),
        }
    }
}

/// `/Users/me/src` → `~/src`.
pub fn tildify(path: &Path) -> String {
    if let Some(home) = dirs::home_dir()
        && let Ok(rest) = path.strip_prefix(&home)
    {
        if rest.as_os_str().is_empty() {
            return "~".into();
        }
        return format!("~{}{}", std::path::MAIN_SEPARATOR, rest.display());
    }
    path.display().to_string()
}

/// One pane of the column browser.
pub struct ColumnPane {
    pub dir: PathBuf,
    pub entries: Vec<FileEntry>,
    pub selected: Option<usize>,
    pub scroll: UniformListScrollHandle,
    /// The pane's width in points.
    pub width: f32,
    /// The folder's change time as of reading it. The first pane mirrors
    /// the window's listing and goes without one.
    pub stamp: Option<SystemTime>,
}

/// A folder open in place in the list view.
struct OpenFolder {
    entries: Vec<FileEntry>,
    /// The folder's change time as of reading it.
    stamp: Option<SystemTime>,
}

/// What the index is doing, for the sidebar footer and the status bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IndexActivity {
    /// Some location is scanning; the files found so far, across all of them.
    Scanning(usize),
    /// Every location is scanned and searchable, but fff-search still reads
    /// files in some to flag binaries, which keeps the CPU busy.
    Finishing,
}

impl IndexActivity {
    /// `None` once every location is idle. A scan anywhere wins, since its
    /// results aren't complete yet.
    pub fn of(status: &[RootStatus]) -> Option<IndexActivity> {
        if status.iter().any(|s| s.scanning) {
            Some(IndexActivity::Scanning(
                status.iter().map(|s| s.indexed_files).sum(),
            ))
        } else if status.iter().any(|s| s.finishing) {
            Some(IndexActivity::Finishing)
        } else {
            None
        }
    }
}

/// Why the window can't show its location's items.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ListingError {
    message: String,
    /// Full Disk Access would let fffinder show them.
    needs_access: bool,
}

impl ListingError {
    fn new(message: String) -> ListingError {
        ListingError {
            message,
            needs_access: false,
        }
    }
}

impl From<crate::trash_bin::TrashError> for ListingError {
    fn from(err: crate::trash_bin::TrashError) -> ListingError {
        ListingError {
            needs_access: matches!(err, crate::trash_bin::TrashError::NeedsFullDiskAccess),
            message: err.to_string(),
        }
    }
}

#[derive(Default)]
pub struct SearchStats {
    pub elapsed: Duration,
    /// More items match than the result limit let the search list.
    pub truncated: bool,
    /// A sort may put other items in the list than the ones it holds: see
    /// [`fffinder_core::SearchResponse::sort_chooses`].
    pub sort_chooses: bool,
    pub indexing: bool,
    /// A content search hit the time limit before searching every file.
    pub stopped: bool,
}

/// The line a content search found first in a file, which its row shows.
pub(super) struct ContentHit {
    /// The line's number, counted from 1.
    pub(super) line: u64,
    /// The line as the row has it: without the space at its ends, and cut
    /// short when it's long.
    pub(super) text: String,
}

/// Tells a content search to stop when it's dropped: when the next search
/// starts, when the search ends, and when its tab closes. Dropping the
/// search's task isn't enough, as that only stops waiting for the answer.
#[derive(Default)]
struct AbortOnDrop(Arc<AtomicBool>);

impl AbortOnDrop {
    /// The flag the search watches.
    fn flag(&self) -> Arc<AtomicBool> {
        self.0.clone()
    }
}

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// The paths of `rows`, in their order.
fn paths_of(rows: &[Row]) -> impl Iterator<Item = &Path> {
    rows.iter().map(|row| row.entry.path.as_path())
}

/// Where `entry` is, with what its row shows of the file there that changes
/// when the file is saved: its size, and when it was last modified.
fn as_listed(entry: &FileEntry) -> (&Path, Option<u64>, Option<SystemTime>) {
    (&entry.path, entry.size, entry.modified)
}

/// Have the rows of `shown` show their items as `found` has them, where an
/// item came back with another size or date, as a file has that was saved
/// where it is. No row comes, goes or moves by it.
///
/// # Arguments
///
/// * `shown` - The results on screen
/// * `found` - The answer of the same search made again
///
/// # Returns
///
/// Whether any row changed
fn show_as_found(shown: &mut [Row], found: &[Row]) -> bool {
    let found: HashMap<&Path, &Row> = found
        .iter()
        .map(|row| (row.entry.path.as_path(), row))
        .collect();
    let mut changed = false;
    for row in shown {
        if let Some(&now) = found.get(row.entry.path.as_path())
            && as_listed(&row.entry) != as_listed(&now.entry)
        {
            *row = now.clone();
            changed = true;
        }
    }
    changed
}

/// What the index has reported, since a list on screen was made, that the
/// list may not show yet.
enum Stale {
    /// These files came or went.
    Files(Vec<PathBuf>),
    /// More than was told file by file, or a rescan: anything may have.
    Everything,
}

impl Stale {
    /// Whether a search's answer differs from the results on screen in what
    /// the changes account for. Apart from them, two answers to one search
    /// can differ by which of many equal matches made the list, and results
    /// that reshuffled whenever a file came or went somewhere would be worse
    /// than results that stayed.
    ///
    /// # Arguments
    ///
    /// * `shown` - The results on screen
    /// * `found` - The answer of the same search made again
    fn shows_in(&self, shown: &[Row], found: &[Row]) -> bool {
        match self {
            Stale::Everything => !paths_of(shown).eq(paths_of(found)),
            Stale::Files(files) => {
                let shown: HashSet<&Path> = paths_of(shown).collect();
                let found: HashSet<&Path> = paths_of(found).collect();
                // A folder that is listed comes and goes with its files.
                files.iter().any(|file| {
                    file.ancestors()
                        .any(|item| shown.contains(item) != found.contains(item))
                })
            }
        }
    }
}

/// How far a list on screen has fallen behind the index, and how making it
/// again is paced: see [`Finder::check_index_for_changes`].
#[derive(Default)]
struct Behind {
    /// The engine's count of changes as of the last look at it.
    seen: u64,
    /// What changed since the list was made, when anything did.
    stale: Option<Stale>,
    /// The list is being made again.
    catching_up: bool,
    /// The next time the list is made again it is for a folder that fffinder
    /// itself took off the disk or put back, or because a better index is
    /// ready. Coming out as it was then is no miss: neither says that
    /// changes pass the list by.
    excused: bool,
    /// How many times in a row the list, made again, came out as it was.
    misses: u32,
    /// The looks to let pass before it is made again.
    wait: u32,
    /// How many looks it has been behind for.
    looks_behind: u32,
    /// How many looks in a row have brought no news of it.
    quiet_looks: u32,
}

impl Behind {
    /// The most files to keep track of one by one.
    const MOST_FILES: usize = 256;

    /// The most looks to wait for files to stop arriving: half a minute's.
    const LONGEST_BEHIND: u32 = 15;

    /// The looks without news that make up for a search's misses: a minute's.
    const QUIET_ENOUGH: u32 = 30;

    /// Up to date with the first `seen` changes the engine counted.
    fn as_of(seen: u64) -> Behind {
        Behind {
            seen,
            ..Behind::default()
        }
    }

    /// The index reported that `files` came or went, or with `None` more
    /// than it could name.
    fn fell_behind(&mut self, files: Option<Vec<PathBuf>>) {
        match (&mut self.stale, files) {
            (Some(Stale::Files(known)), Some(files))
                if known.len() + files.len() <= Self::MOST_FILES =>
            {
                known.extend(files)
            }
            (None, Some(files)) => self.stale = Some(Stale::Files(files)),
            _ => self.stale = Some(Stale::Everything),
        }
    }

    /// Whether to make the list again at this look. It waits for a look that
    /// brings no `news`, so that files arriving one after the other are
    /// caught up with once, when they have all arrived. Files that keep
    /// arriving are waited for half a minute at most: two downloads written
    /// to in turn would leave Recents without either until one was done.
    fn due(&mut self, news: bool) -> bool {
        let waited = self.wait == 0;
        self.wait = self.wait.saturating_sub(1);
        if self.stale.is_none() {
            return false;
        }
        self.looks_behind += 1;
        waited && (!news || self.looks_behind > Self::LONGEST_BEHIND)
    }

    /// The list was made again and came out `fresh`, or as it was. Changes
    /// that keep leaving it as it was are followed less and less closely: it
    /// isn't made again for 1, 3, 7 and up to 127 looks, a little over four
    /// minutes, so that files coming and going elsewhere don't keep a search
    /// running. A list that was `excused` beforehand is held back no more
    /// than it was.
    fn caught_up(&mut self, fresh: bool) {
        self.catching_up = false;
        self.looks_behind = 0;
        let excused = std::mem::take(&mut self.excused);
        self.misses = match (fresh, excused) {
            (true, _) => 0,
            (false, true) => self.misses,
            (false, false) => self.misses + 1,
        };
        self.wait = (1 << self.misses.min(7)) - 1;
    }

    /// Follow the list closely again once it has kept up for as long as it
    /// was last held back: what kept changing without changing it has
    /// stopped. Only for a list that costs little to make again, as Recents
    /// does, where the index is asked for its newest files and nothing is
    /// read from the disk.
    fn forgive(&mut self) {
        if self.wait == 0 && self.stale.is_none() {
            self.misses = 0;
        }
    }

    /// Follow a search closely again once a minute of looks has brought it
    /// no `news`, and let what it still has to catch up with wait no longer.
    /// A search can take two passes over the index and read its results'
    /// dates from the disk, so it takes more than the wait that Recents is
    /// forgiven after. Held back until its results changed, though, a search
    /// would add up the files that came one at a time over a day, and be
    /// minutes behind for as long as it showed.
    fn forgive_after_quiet(&mut self, news: bool) {
        self.quiet_looks = match news {
            true => 0,
            false => self.quiet_looks.saturating_add(1),
        };
        if self.quiet_looks >= Self::QUIET_ENOUGH {
            self.misses = 0;
            self.wait = 0;
        }
    }
}

/// What the window showed when a search began, to go back to when it ends.
struct BeforeSearch {
    /// The selected items.
    selected: Vec<PathBuf>,
    /// The view it was in. Another one, chosen during the search, scrolls to
    /// the selection when the search ends.
    view: ViewMode,
    /// Where the list and the icon view were scrolled to.
    list: Point<Pixels>,
    grid: Point<Pixels>,
}

pub struct Finder {
    focus: FocusHandle,
    files_focus: FocusHandle,
    pub(crate) engine: Arc<Engine>,
    pub(crate) config: Config,
    history: History,

    listing: Vec<FileEntry>,
    listing_error: Option<ListingError>,
    listing_stamp: Option<SystemTime>,
    loading: bool,
    listing_task: Task<()>,
    /// Set while the rows are still those of the place the window left.
    /// They stay on screen until the place it went to has been read, so
    /// that a folder read at once doesn't flash placeholders first. Until
    /// then they only show: no key or click selects or opens one. The task
    /// drops them when the place hasn't been read after a moment.
    left_behind: Option<Task<()>>,

    search_input: Entity<InputState>,
    query: String,
    scope: SearchScope,
    search_contents: bool,
    results: Vec<Row>,
    /// The line a content search found first in each file in `results`.
    content_hits: HashMap<PathBuf, ContentHit>,
    search_stats: Option<SearchStats>,
    searching: bool,
    /// The search hasn't started yet: it's waiting for a pause in typing.
    search_waiting: bool,
    search_task: Task<()>,
    /// Stops the content search `search_task` started once it's replaced.
    search_abort: AbortOnDrop,
    search_gen: u64,
    /// Return or Down Arrow was pressed in the search field before the rows
    /// were the results for what's typed, and moves into them once they are.
    /// Holds the window that happens in, and the field's selection when the
    /// key was pressed: a caret that has moved since is back to editing.
    enter_results: Option<(AnyWindowHandle, std::ops::Range<usize>)>,
    /// The search isn't the one the results on screen answered, and hasn't
    /// answered yet itself. Its results start at the top with nothing
    /// selected, where a search that only runs again keeps both.
    new_search: bool,
    /// The selection and scroll position a search took the place of.
    before_search: Option<BeforeSearch>,
    /// The folder Back left for a search, to select among the results when
    /// they come in, as Back to a folder selects the one it left.
    select_in_results: Option<PathBuf>,
    /// How far a name search's results are behind the index, and how far
    /// Recents is.
    results_behind: Behind,
    recents_behind: Behind,
    /// Reads Recents again after the index reported changes.
    recents_task: Task<()>,

    rows: Vec<Row>,
    /// The groups `rows` are in, when the view uses groups.
    groups: Vec<fffinder_core::grouping::GroupSpan>,
    /// Groups collapsed in this browser, by name.
    collapsed_groups: HashSet<String>,
    selection: Selection,
    result_sort: SortOrder,
    grid_cols: usize,
    list_scroll: UniformListScrollHandle,
    /// The list's columns, when they're wider than the view.
    list_sideways: ScrollHandle,
    grid_scroll: gpui_kit::component::VirtualListScrollHandle,
    /// The icon view's lines, kept between frames.
    icon_layout: Option<groups::IconLayout>,
    strip_scroll: gpui_kit::component::VirtualListScrollHandle,
    columns_scroll: ScrollHandle,
    columns: Vec<ColumnPane>,
    active_column: usize,
    content_height: Pixels,

    /// Each item's preview, and the one being read for it, with the size
    /// and date of the item it was made for.
    previews: HashMap<PathBuf, (preview::PreviewStamp, Preview)>,
    preview_tasks: HashMap<PathBuf, (preview::PreviewStamp, Task<()>)>,
    /// The images the large previews show (see preview_images.rs).
    preview_images: Entity<preview_images::PreviewImages>,
    /// The PDF the large preview shows page by page.
    pdf: Option<pdf::PdfView>,
    quick_look_open: bool,
    /// How Quick Look shows a structured file: as text or as data.
    quick_look_mode: QuickLookMode,
    /// Explore mode's state for the file Quick Look shows.
    explore: Option<explore::Explore>,
    quick_look_focus: FocusHandle,
    /// Quick Look's own window, while it's open (outside `--term` mode).
    quick_look_window: Option<AnyWindowHandle>,
    /// Quick Look's window is on its way.
    quick_look_opening: bool,
    /// Type-to-select: the letters typed so far and when the last arrived.
    type_select: String,
    type_select_at: Option<std::time::Instant>,
    /// Where an item was last right-clicked. Context menus don't stop
    /// propagation, so the empty-space menu around the item checks this and
    /// stays closed for the same click.
    item_menu_at: Option<Point<Pixels>>,
    /// A button under the file area's message was clicked, and the left
    /// button hasn't been pressed in the file area since. The second press
    /// of a double-click on the button finds what the first one put in its
    /// place.
    message_button_clicked: bool,
    /// What the last presses of the mouse landed on, for telling a
    /// double-click on an item from a second click that only ends up on it.
    presses: views::Presses,

    nu_open: bool,
    /// The open "Rename N Items" dialog's state.
    batch: Option<batch_rename::BatchRename>,
    /// The Nushell filter bar (see filter.rs).
    filter_input: Entity<InputState>,
    filter_open: bool,
    /// The filter in effect; empty for none.
    filter: String,
    filter_task: Task<()>,
    filter_debounce: Task<()>,
    /// Paths the filter kept, for the rows in `filter_source`.
    filter_keep: Option<HashSet<PathBuf>>,
    filter_source: Option<Vec<filter::FilterInput>>,
    filter_error: Option<String>,
    filtering: bool,
    /// Rows before the filter, for the status bar.
    unfiltered_len: usize,
    /// Rows after the filter, those of collapsed groups among them: the
    /// items listed, shown or not, for the status bar.
    listed_len: usize,
    /// What the Smart Folder that's open searches with, and what the window
    /// searched with before it (see filter.rs).
    smart_folder_setup: Option<filter::SmartFolderSetup>,
    /// The user's Nushell environment, when "use Nushell's colors and
    /// editor" is on (see nu_env.rs).
    nu_env: Option<Arc<crate::nu_env::NuEnv>>,
    ls_colors: Option<Arc<lscolors::LsColors>>,
    nu_env_error: Option<String>,
    nu_env_loading: bool,
    nu_env_task: Task<()>,
    /// Commands from the user's actions.nu, for the "Nushell Actions" menus.
    user_actions: Vec<crate::user_actions::UserAction>,
    user_actions_error: Option<String>,
    /// When actions.nu was last read, to reload it after edits.
    user_actions_stamp: Option<SystemTime>,
    user_actions_task: Task<()>,
    /// Installed terminals for "Open Nushell Here"; `None` until detected.
    terminals: Option<Vec<Terminal>>,
    terminals_task: Task<()>,
    nu_input: Entity<InputState>,
    nu_result: Option<NuRun>,
    nu_running: bool,
    nu_task: Task<()>,

    favorites: Vec<Place>,
    locations: Vec<Place>,
    /// The sidebar's folder tree, when it's on (see folder_tree.rs).
    tree: folder_tree::FolderTree,
    /// The sidebar has the keyboard, with the tree on.
    tree_focus: FocusHandle,
    sidebar_scroll: gpui_kit::component::VirtualListScrollHandle,
    /// Where the sidebar's tree is scrolled sideways, when it's wider than
    /// the sidebar.
    sidebar_sideways: ScrollHandle,
    /// The sidebar's lines, kept between frames.
    sidebar_layout: Option<sidebar::SidebarLayout>,
    /// Rereads the locations; a newer reread replaces it.
    locations_task: Task<()>,
    index_status: Vec<RootStatus>,
    status_task: Task<()>,
    /// Applies a change of search roots; a newer change replaces it.
    roots_task: Task<()>,
    /// Applies Settings › Search engine; a newer change replaces it.
    search_settings_task: Task<()>,
    watch_task: Task<()>,
    /// The app's one copy of the settings.
    settings: Entity<crate::settings::Settings>,
    /// `config` as last published, to tell what this browser has changed.
    published: Config,
    /// The open Get Info panel's contents.
    info: Option<info::InfoPanel>,
    /// Folders open in the list view's tree, and what they hold.
    expanded: HashSet<PathBuf>,
    children: HashMap<PathBuf, OpenFolder>,
    /// A look for folders changed on disk is under way.
    checking_folders: bool,
    /// Folder sizes and git statuses from the index, by folder.
    folder_stats: HashMap<PathBuf, fffinder_core::FolderStats>,
    /// The folder dragged items are waiting over, and what opens it.
    spring_folder: Option<(transfer::SpringTarget, Task<()>)>,
    /// The name being edited in place.
    renaming: Option<inline_rename::InlineRename>,
    /// How wide the toolbar was last drawn, which decides what fits in it.
    toolbar_width: Pixels,
    /// What the toolbar last showed.
    toolbar_fit: toolbar::ToolbarFit,
    /// A box being dragged around items.
    marquee: Option<marquee::Marquee>,
    /// What the selected items add up to, and the selection's revision then.
    /// The status bar asks on every frame, and a `Cell` lets a method that
    /// only reads `self` keep the answer.
    selected_size_memo: Cell<Option<(u64, Option<u64>)>>,
    /// An edge being dragged: which, where the drag began, its width then.
    resizing: Option<(list::ResizeEdge, Pixels, f32)>,
    /// How wide the list's Name column was last drawn.
    name_column_shown: Pixels,
    /// Space left on the current folder's volume.
    free_space: Option<u64>,
    /// The window's tabs, when this browser is one of them.
    host: Option<WeakEntity<crate::workspace::Workspace>>,
    /// This is split view's second pane.
    split_pane: bool,
    /// What's in the Trash, while the Trash is showing.
    trashed: Vec<crate::trash_bin::Trashed>,
    /// Copies and moves under way, and the task redrawing their progress.
    transfers: Vec<transfer::Job>,
    transfers_task: Task<()>,
    /// Frames per second for the status bar, with `--fps`.
    fps: Option<fps::FpsMeter>,
    fps_task: Task<()>,

    icon_slider: Entity<SliderState>,
    dialog_sub: Option<Subscription>,
    /// The index rules open under a search location's row in Settings.
    root_rules: Option<root_rules::RootRules>,
    /// Draws Settings again when the index rules file was read.
    rules_file_sub: Option<Subscription>,
    picker: Option<PickerOptions>,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for Finder {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Finder {
    pub fn new(
        start: Location,
        query: Option<String>,
        picker: Option<PickerOptions>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let engine = cx.global::<AppState>().engine.clone();
        let settings = crate::settings::entity(cx);
        let nu_path = settings.read(cx).config().nu_path.clone();
        settings.update(cx, |settings, cx| settings.reread_file(cx));
        let config = settings.read(cx).config().clone();
        // A `nu_path` edited into the file by hand counts from here on, like
        // the rest of the file. `nu` is looked for again only then, because
        // tests and tools choose the one to use themselves.
        if config.nu_path != nu_path {
            look_for_nu(config.nu_path.as_deref(), cx);
        }
        crate::theme::set_ui_scale(config.ui_scale(), cx);
        let search_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Search")
                .clean_on_escape()
        });
        let nu_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(
                "Nushell pipeline over the selection, e.g.  where size > 1mb | sort-by modified",
            )
        });
        let filter_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("size > 10mb and modified > ((date now) - 1wk)")
                .clean_on_escape()
        });
        let icon_slider = cx.new(|_| {
            SliderState::new()
                .min(32.)
                .max(128.)
                .step(8.)
                .default_value(config.icon_size)
        });
        let subscriptions = vec![
            cx.subscribe(&icon_slider, |this, _, event: &SliderEvent, cx| {
                if let SliderEvent::Change(value) = event {
                    this.set_icon_size(value.start(), cx);
                }
            }),
            Self::subscribe_in_window(&search_input, window, cx, Self::on_search_event),
            Self::subscribe_in_window(&filter_input, window, cx, Self::on_filter_event),
            Self::subscribe_in_window(&nu_input, window, cx, |this, _, event, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    this.run_nu_pipeline(window, cx);
                }
            }),
            Self::observe_in_window(&settings, window, cx, Self::adopt_settings),
            cx.observe_window_appearance(window, |this, window, cx| {
                if this.config.appearance == fffinder_core::Appearance::System {
                    crate::theme::apply(this.config.appearance, Some(window), cx);
                    // Code previews are colored for light or dark.
                    this.forget_previews(cx);
                }
            }),
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    this.reload_locations(cx);
                    this.check_for_changes(cx);
                    this.check_rename_field(window, cx);
                }
            }),
            cx.on_focus_lost(window, Self::keyboard_lost),
            // Every browser dims what's cut, wherever the cut was made or ended.
            cx.observe_global::<crate::system::FileClipboard>(|_, cx| cx.notify()),
            // And every browser goes on with another `nu`, wherever it was
            // chosen.
            cx.observe_global::<AppState>(|this, cx| this.nu_changed(cx)),
        ];
        let favorites = config
            .favorites
            .iter()
            .map(|p| places::favorite_for(p))
            .collect();
        let recents_behind = Behind::as_of(engine.changes().1);
        let mut this = Finder {
            focus: cx.focus_handle(),
            files_focus: cx.focus_handle(),
            engine,
            history: History::new(start),
            listing: Vec::new(),
            listing_error: None,
            listing_stamp: None,
            loading: false,
            listing_task: Task::ready(()),
            left_behind: None,
            search_input,
            query: String::new(),
            scope: SearchScope::Computer,
            search_contents: false,
            results: Vec::new(),
            content_hits: HashMap::new(),
            search_stats: None,
            searching: false,
            search_waiting: false,
            search_task: Task::ready(()),
            search_abort: AbortOnDrop::default(),
            search_gen: 0,
            enter_results: None,
            new_search: false,
            before_search: None,
            select_in_results: None,
            results_behind: Behind::default(),
            recents_behind,
            recents_task: Task::ready(()),
            rows: Vec::new(),
            groups: Vec::new(),
            collapsed_groups: HashSet::new(),
            selection: Selection::default(),
            result_sort: SortOrder {
                key: SortKey::Relevance,
                ascending: true,
            },
            grid_cols: 1,
            list_scroll: UniformListScrollHandle::new(),
            list_sideways: ScrollHandle::new(),
            grid_scroll: gpui_kit::component::VirtualListScrollHandle::new(),
            icon_layout: None,
            strip_scroll: gpui_kit::component::VirtualListScrollHandle::new(),
            columns_scroll: ScrollHandle::new(),
            columns: Vec::new(),
            active_column: 0,
            content_height: ui(400.),
            previews: HashMap::new(),
            preview_tasks: HashMap::new(),
            preview_images: preview_images::PreviewImages::new(cx),
            pdf: None,
            quick_look_open: false,
            quick_look_mode: QuickLookMode::default(),
            explore: None,
            quick_look_focus: cx.focus_handle(),
            quick_look_window: None,
            quick_look_opening: false,
            item_menu_at: None,
            message_button_clicked: false,
            presses: views::Presses::default(),
            type_select: String::new(),
            type_select_at: None,
            nu_open: false,
            batch: None,
            filter_input,
            filter_open: false,
            filter: String::new(),
            filter_task: Task::ready(()),
            filter_debounce: Task::ready(()),
            filter_keep: None,
            filter_source: None,
            filter_error: None,
            filtering: false,
            unfiltered_len: 0,
            listed_len: 0,
            smart_folder_setup: None,
            terminals: None,
            terminals_task: Task::ready(()),
            nu_env: None,
            ls_colors: None,
            nu_env_error: None,
            nu_env_loading: false,
            nu_env_task: Task::ready(()),
            user_actions: Vec::new(),
            user_actions_error: None,
            user_actions_stamp: None,
            user_actions_task: Task::ready(()),
            nu_input,
            nu_result: None,
            nu_running: false,
            nu_task: Task::ready(()),
            favorites,
            // Read in the background below: naming a volume can wait on a
            // slow drive.
            locations: Vec::new(),
            tree: folder_tree::FolderTree::default(),
            tree_focus: cx.focus_handle(),
            sidebar_scroll: gpui_kit::component::VirtualListScrollHandle::new(),
            sidebar_sideways: ScrollHandle::new(),
            sidebar_layout: None,
            locations_task: Task::ready(()),
            index_status: Vec::new(),
            status_task: Task::ready(()),
            roots_task: Task::ready(()),
            search_settings_task: Task::ready(()),
            watch_task: Task::ready(()),
            settings,
            published: config.clone(),
            info: None,
            free_space: None,
            host: None,
            split_pane: false,
            expanded: HashSet::new(),
            children: HashMap::new(),
            checking_folders: false,
            folder_stats: HashMap::new(),
            spring_folder: None,
            renaming: None,
            // Wide until it's measured, so a first frame doesn't fold anything.
            toolbar_width: px(f32::MAX),
            toolbar_fit: toolbar::ToolbarFit::Everything,
            marquee: None,
            selected_size_memo: Cell::new(None),
            resizing: None,
            name_column_shown: Pixels::ZERO,
            trashed: Vec::new(),
            transfers: Vec::new(),
            transfers_task: Task::ready(()),
            fps: None,
            fps_task: Task::ready(()),
            icon_slider,
            dialog_sub: None,
            root_rules: None,
            rules_file_sub: None,
            picker,
            _subscriptions: subscriptions,
            config,
        };
        this.show_folder_view(cx);
        this.load_listing(Vec::new(), false, cx);
        this.tree_follow_location(cx);
        this.reload_locations(cx);
        this.poll_index_status(cx);
        this.watch_folder(cx);
        this.detect_terminals(cx);
        this.load_user_actions(cx);
        if cx.has_global::<ShowFps>() {
            this.start_fps_meter(cx);
        }
        if this.config.use_nu_environment {
            this.load_nu_env(cx);
        }
        if let Some(query) = query.filter(|q| !q.trim().is_empty()) {
            this.search_input
                .update(cx, |s, cx| s.set_value(query.clone(), window, cx));
            this.set_query(query, true, cx);
        }
        this
    }

    /// Subscribe to `emitter`'s events, with `on_event` run in `window`, the
    /// browser's own. `Context::subscribe_in` doesn't keep the window it's
    /// given: it runs the handler in whichever window last read the
    /// subscriber to draw a frame, and Quick Look's window reads its browser
    /// for the preview. A handler that moves the keyboard, as Return in the
    /// search field does, would move it there. And once that window has
    /// closed, no handler runs at all until the browser's own draws again.
    pub(super) fn subscribe_in_window<Emitter, Evt>(
        emitter: &Entity<Emitter>,
        window: &Window,
        cx: &mut Context<Self>,
        mut on_event: impl FnMut(&mut Self, &Entity<Emitter>, &Evt, &mut Window, &mut Context<Self>)
        + 'static,
    ) -> Subscription
    where
        Emitter: EventEmitter<Evt>,
        Evt: 'static,
    {
        let (finder, window) = (cx.entity().downgrade(), window.window_handle());
        App::subscribe(cx, emitter, move |emitter, event, cx| {
            Self::update_in_window(&finder, window, cx, |this, window, cx| {
                on_event(this, &emitter, event, window, cx)
            })
        })
    }

    /// Observe `observed`, with `on_notify` run in `window`, the browser's
    /// own: `Context::observe_in` looks its window up the same way.
    fn observe_in_window<T: 'static>(
        observed: &Entity<T>,
        window: &Window,
        cx: &mut Context<Self>,
        mut on_notify: impl FnMut(&mut Self, Entity<T>, &mut Window, &mut Context<Self>) + 'static,
    ) -> Subscription {
        let (finder, window) = (cx.entity().downgrade(), window.window_handle());
        App::observe(cx, observed, move |observed, cx| {
            Self::update_in_window(&finder, window, cx, |this, window, cx| {
                on_notify(this, observed, window, cx)
            })
        })
    }

    /// Run `f` on the browser in `window`, while both are still there.
    fn update_in_window(
        finder: &WeakEntity<Self>,
        window: AnyWindowHandle,
        cx: &mut App,
        f: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>),
    ) {
        let Some(finder) = finder.upgrade() else {
            return;
        };
        window
            .update(cx, |_, window, cx| {
                finder.update(cx, |this, cx| f(this, window, cx))
            })
            .ok();
    }

    // ----- small accessors ---------------------------------------------------

    #[doc(hidden)]
    pub fn rows_for_test(&self) -> &[Row] {
        &self.rows
    }

    /// A search has been asked for and hasn't answered yet.
    #[doc(hidden)]
    pub fn search_in_flight_for_test(&self) -> bool {
        self.searching
    }

    /// Stop reading the place the window shows before the read has
    /// answered, as a folder on a stalled network volume never does. It's
    /// read again at the next Refresh (tests).
    #[doc(hidden)]
    pub fn stall_listing_for_test(&mut self) {
        self.listing_task = Task::ready(());
    }

    /// The flag that stops the search last started, once it's set.
    #[doc(hidden)]
    pub fn search_abort_for_test(&self) -> Arc<AtomicBool> {
        self.search_abort.flag()
    }

    #[doc(hidden)]
    pub fn tree_selection_for_test(&self) -> Option<NodeKey> {
        self.tree.selected().cloned()
    }

    #[doc(hidden)]
    pub fn tree_focused_for_test(&self, window: &Window) -> bool {
        self.tree_focus.is_focused(window)
    }

    #[doc(hidden)]
    pub fn column_names_for_test(&self) -> Vec<Vec<String>> {
        self.columns
            .iter()
            .map(|c| c.entries.iter().map(|e| e.name.clone()).collect())
            .collect()
    }

    #[doc(hidden)]
    pub fn has_preview_for_test(&self, path: &Path) -> bool {
        self.previews.contains_key(path)
    }

    /// The image files the large previews hold, the one shown last at the
    /// end, each with its image once that has loaded.
    #[doc(hidden)]
    pub fn preview_images_for_test(&self, cx: &App) -> Vec<(PathBuf, Option<Arc<RenderImage>>)> {
        self.preview_images.read(cx).held()
    }

    /// Show these sidebar Locations instead of the machine's (tests).
    #[doc(hidden)]
    pub fn set_locations_for_test(&mut self, locations: Vec<Place>) {
        self.locations = locations;
        // A reread still running would replace them.
        self.locations_task = Task::ready(());
    }

    #[doc(hidden)]
    pub fn icon_size_for_test(&self) -> f32 {
        self.config.icon_size
    }

    pub fn search_scope(&self) -> SearchScope {
        self.scope
    }

    pub fn searches_contents(&self) -> bool {
        self.search_contents
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn nu_panel_open(&self) -> bool {
        self.nu_open
    }

    pub fn quick_look_is_open(&self) -> bool {
        self.quick_look_open
    }

    pub fn favorites(&self) -> &[Place] {
        &self.favorites
    }

    pub fn can_go_back(&self) -> bool {
        self.history.can_back(self.live_search().as_ref())
    }

    /// The window's settings as they are now.
    pub fn config(&self) -> &Config {
        &self.config
    }

    pub fn files_focus_handle(&self) -> FocusHandle {
        self.files_focus.clone()
    }

    pub fn location(&self) -> &Location {
        self.history.current()
    }

    pub fn current_folder(&self) -> Option<&Path> {
        self.history.current().folder()
    }

    pub fn is_searching(&self) -> bool {
        !self.query.is_empty()
    }

    /// The line the content search on screen found first in `path`: the
    /// one its row shows, and where its preview opens. `None` for an item
    /// that isn't one of that search's results.
    pub(super) fn content_hit(&self, path: &Path) -> Option<&ContentHit> {
        self.content_hits.get(path)
    }

    /// Items come from many folders (a search, Recents, sent results), so
    /// the list shows where each one is.
    pub fn shows_parent_column(&self) -> bool {
        self.is_searching() || self.current_folder().is_none()
    }

    /// The item Show in Enclosing Folder would show: the one selected item
    /// of a list whose items come from many folders. The Trash isn't one.
    /// What's in it is kept in a folder of the Trash's own, which isn't a
    /// place to browse.
    pub(super) fn enclosing_target(&self) -> Option<PathBuf> {
        if !self.shows_parent_column() || self.in_trash() {
            return None;
        }
        match self.selected_entries().as_slice() {
            [only] => Some(only.path.clone()),
            _ => None,
        }
    }

    /// Show `paths` as a results view; returns how many exist and which
    /// don't.
    pub fn show_results(
        &mut self,
        title: String,
        paths: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (usize, Vec<PathBuf>) {
        let (found, missing): (Vec<PathBuf>, Vec<PathBuf>) =
            paths.into_iter().partition(|p| p.exists());
        let shown = found.len();
        if shown > 0 {
            self.navigate(
                Location::Results {
                    title,
                    paths: Arc::new(found),
                },
                window,
                cx,
            );
        }
        (shown, missing)
    }

    /// Go to `path` (a folder, or a file's folder with the file selected)
    /// and search `query`, as `fff gui` and a second launch ask. With `here`,
    /// searches are only in that folder from then on.
    pub fn open_request(
        &mut self,
        path: Option<&Path>,
        query: Option<&str>,
        here: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(path) = path {
            if path.is_dir() {
                self.navigate(Location::Folder(path.to_path_buf()), window, cx);
            } else if path.exists() {
                self.reveal_in_place(path, window, cx);
            }
        }
        // After the window has gone there, so the folder is the one asked
        // for, and before the words, so they're searched once, in it. Words
        // that are already being searched are left alone by `set_query`, and
        // then it's the new scope that searches again.
        if here {
            self.search_here(cx);
        }
        if let Some(query) = query.filter(|q| !q.trim().is_empty()) {
            let query = query.to_string();
            self.search_input
                .update(cx, |s, cx| s.set_value(query.clone(), window, cx));
            self.set_query(query, true, cx);
        }
    }

    /// What `/v1/selection` reports: where the window is and its selected
    /// (or, with `all`, shown) items.
    pub fn selection_json(&self, all: bool) -> serde_json::Value {
        let location = if self.is_searching() {
            "search"
        } else {
            match self.history.current() {
                Location::Folder(_) => "folder",
                Location::Recents => "recents",
                Location::Results { .. } => "results",
                Location::Trash => "trash",
            }
        };
        let items: Vec<FileEntry> = if all {
            self.listed_entries()
        } else {
            self.selected_entries()
        };
        serde_json::json!({
            "location": location,
            "folder": self.current_folder(),
            "query": self.is_searching().then_some(&self.query),
            "items": items.iter().map(crate::server::item_json).collect::<Vec<_>>(),
        })
    }

    /// Search results always use the list in column mode, like Finder.
    pub fn effective_view(&self) -> ViewMode {
        match self.config.view_mode {
            ViewMode::Columns if self.is_searching() || self.current_folder().is_none() => {
                ViewMode::List
            }
            mode => mode,
        }
    }

    pub fn title(&self) -> String {
        if self.is_searching() {
            search_title(&self.query)
        } else {
            self.history.current().title()
        }
    }

    fn sort_order(&self) -> SortOrder {
        if self.is_searching() {
            return self.result_sort;
        }
        let sort = self.config.sort;
        // Everything in a folder is in the one folder, so a sort by folder
        // chosen in Recents means nothing there.
        let spans_folders = matches!(
            self.history.current(),
            Location::Recents | Location::Results { .. }
        );
        if sort.key == SortKey::Folder && !spans_folders {
            return SortOrder {
                key: SortKey::Name,
                ..sort
            };
        }
        sort
    }

    // ----- navigation --------------------------------------------------------

    pub fn navigate(&mut self, to: Location, window: &mut Window, cx: &mut Context<Self>) {
        let search = self.live_search();
        self.end_search(window, cx);
        if self.history.navigate(to, search) {
            self.location_changed(None, window, cx);
        }
    }

    fn location_changed(
        &mut self,
        select: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selection.clear();
        self.marquee = None;
        self.renaming = None;
        self.spring_folder = None;
        // A Return or Down Arrow still waiting to move into the items, say
        // for a filter to finish, was pressed for the place the window left.
        self.enter_results = None;
        // What a search would go back to when it ends was that place's too.
        self.before_search = None;
        // Recents, read now, has what the index knows as of now.
        self.recents_behind = Behind::as_of(self.engine.changes().1);
        self.recents_task = Task::ready(());
        self.show_folder_view(cx);
        self.columns.clear();
        self.active_column = 0;
        self.expanded.clear();
        self.children.clear();
        self.folder_stats.clear();
        // The offsets move at once, so a search that starts before the views
        // are next drawn goes back to this place's top when it ends, not to
        // where the last place was scrolled. The scrolls after them replace
        // one still waiting for an item of the place the window left.
        self.scroll_views_to_top();
        self.list_scroll.scroll_to_item(0, ScrollStrategy::Top);
        self.grid_scroll.scroll_to_item(0, ScrollStrategy::Top);
        if let Some(folder) = self.current_folder() {
            self.config.last_folder = Some(folder.to_path_buf());
            self.settings_changed(cx);
        }
        window.set_window_title(&self.history.current().title());
        self.leave_rows_behind(cx);
        self.load_listing(select.into_iter().collect(), false, cx);
        self.tree_follow_location(cx);
        cx.notify();
    }

    /// The window has left the place its rows are of. What was read there is
    /// forgotten at once, so that rows made again before the next place has
    /// answered, as when a search made meanwhile ends, aren't that place's.
    /// The rows themselves stay on screen for a moment, where they only show
    /// (see `left_behind`): a folder on a local disk answers within it, and
    /// its items take their place with no placeholders in between. A place
    /// that takes longer shows placeholders until it has answered.
    fn leave_rows_behind(&mut self, cx: &mut Context<Self>) {
        self.listing.clear();
        self.listing_error = None;
        self.trashed.clear();
        // Rows that a place before this one left behind have had part of
        // their moment already.
        if self.left_behind.is_some() {
            return;
        }
        self.left_behind = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(LEFT_BEHIND_STAY).await;
            this.update(cx, |this, cx| this.rebuild_rows(cx)).ok();
        }));
    }

    /// Whether the rows are those of the place the window left, which stay
    /// on screen while the place it went to is read (see `left_behind`).
    /// They aren't items of the place the window shows.
    pub(super) fn rows_left_behind(&self) -> bool {
        self.left_behind.is_some()
    }

    /// Items were renamed or moved, here, by a drop, or by Undo: the
    /// history and the folder tree follow the folders among them, and the
    /// window goes where its folder went rather than show it as missing.
    ///
    /// # Arguments
    ///
    /// * `pairs` - Where each item was, and where it is now
    /// * `window` - The browser's window
    /// * `cx` - The browser's context
    ///
    /// # Returns
    ///
    /// Whether the window's folder moved, in which case it's being listed
    /// again already
    pub(super) fn follow_moves(
        &mut self,
        pairs: &[(PathBuf, PathBuf)],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if pairs.is_empty() {
            return false;
        }
        let moves = Moves::new(pairs);
        self.tree_follow_moves(pairs, &moves, cx);
        if !self.history.follow(&moves) {
            return false;
        }
        self.location_changed(None, window, cx);
        true
    }

    pub fn go_back(&mut self, _: &GoBack, window: &mut Window, cx: &mut Context<Self>) {
        self.go_back_by(1, window, cx);
    }

    pub fn go_forward(&mut self, _: &GoForward, window: &mut Window, cx: &mut Context<Self>) {
        self.go_forward_by(1, window, cx);
    }

    /// Go back `steps` places at once, as the Back button's menu does. A
    /// search counts as a place of its own, after the one it was made in.
    pub(super) fn go_back_by(&mut self, steps: usize, window: &mut Window, cx: &mut Context<Self>) {
        let search = self.live_search();
        let Some(step) = self.history.back_by(steps, search) else {
            return;
        };
        // The folder gone into from here is selected, which after one step
        // is the folder the window just left. A search made here isn't
        // somewhere gone into.
        let entered = self.history.forward_list(step.search.as_ref()).next();
        let entered = entered.filter(|visit| visit.location != *self.history.current());
        let select = entered.and_then(|visit| visit.location.folder().map(Path::to_path_buf));
        self.show_step(step, select, window, cx);
    }

    /// Go forward `steps` places at once, as the Forward button's menu does.
    pub(super) fn go_forward_by(
        &mut self,
        steps: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let search = self.live_search();
        if let Some(step) = self.history.forward_by(steps, search) {
            self.show_step(step, None, window, cx);
        }
    }

    /// Show what Back or Forward led to: another place, a search the window
    /// left earlier, or both. The folder at `select` is selected there, among
    /// the place's items or the search's results.
    fn show_step(
        &mut self,
        step: Step,
        select: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The history has the search that's showing by now. It ends even
        // when another one follows, as words that stay the same would be
        // taken for the same search, and where it looks may differ.
        self.end_search(window, cx);
        let Some(search) = step.search else {
            if step.moved {
                self.location_changed(select, window, cx);
            }
            return;
        };
        if step.moved {
            self.location_changed(None, window, cx);
        }
        self.restore_search(search, window, cx);
        self.select_in_results = select;
    }

    pub fn go_up(&mut self, _: &GoUp, window: &mut Window, cx: &mut Context<Self>) {
        let Some(folder) = self.current_folder().map(Path::to_path_buf) else {
            return;
        };
        if let Some(parent) = folder.parent() {
            let search = self.live_search();
            self.end_search(window, cx);
            if self
                .history
                .navigate(Location::Folder(parent.to_path_buf()), search)
            {
                self.location_changed(Some(folder), window, cx);
            }
        }
    }

    fn go_home(&mut self, _: &GoHome, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(home) = dirs::home_dir() {
            self.navigate(Location::Folder(home), window, cx);
        }
    }

    fn go_recents(&mut self, _: &GoRecents, window: &mut Window, cx: &mut Context<Self>) {
        self.navigate(Location::Recents, window, cx);
    }

    fn go_trash(&mut self, _: &GoTrash, window: &mut Window, cx: &mut Context<Self>) {
        self.navigate(Location::Trash, window, cx);
    }

    /// Open a folder and select `item` in it.
    pub fn reveal_in_place(&mut self, item: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let Some(parent) = item.parent() else { return };
        let search = self.live_search();
        self.end_search(window, cx);
        self.history
            .navigate(Location::Folder(parent.to_path_buf()), search);
        self.location_changed(Some(item.to_path_buf()), window, cx);
    }

    /// Cmd+Return: open the folder of the one selected result, with the
    /// result selected in it.
    fn show_in_enclosing_folder(
        &mut self,
        _: &ShowInEnclosingFolder,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(item) = self.enclosing_target() else {
            return;
        };
        self.reveal_in_place(&item, window, cx);
        // A menu can send this while the search field has the keyboard, and
        // the search that ends here leaves it there, in an empty field.
        self.focus_files(window, cx);
    }

    // ----- listing -----------------------------------------------------------

    /// List the current location, then select the items at `select`.
    fn load_listing(&mut self, select: Vec<PathBuf>, quiet: bool, cx: &mut Context<Self>) {
        self.load_listing_unless(select, None, quiet, cx);
    }

    /// [`Self::load_listing`], quietly, for an item that was just renamed
    /// from `was` to `now`. It's selected under its new name, unless
    /// another item is selected by then. The press that ended the edit may
    /// have been on that item, to select it or to open its menu, and what a
    /// key or the menu does next goes to what is selected.
    fn load_listing_renamed(&mut self, was: &Path, now: PathBuf, cx: &mut Context<Self>) {
        self.load_listing_unless(vec![now], Some(was.to_path_buf()), true, cx);
    }

    /// [`Self::load_listing`]. With `renamed_from`, where the item at
    /// `select` was until it was renamed, the item is left unselected when
    /// another one is selected by then (see [`Self::selected_among_rows`])
    /// and is still listed.
    fn load_listing_unless(
        &mut self,
        select: Vec<PathBuf>,
        renamed_from: Option<PathBuf>,
        quiet: bool,
        cx: &mut Context<Self>,
    ) {
        let location = self.history.current().clone();
        let show_hidden = self.config.show_hidden;
        let last_opened = self.wants_last_opened();
        let engine = self.engine.clone();
        let bin = crate::trash_bin::bin(cx);
        if !quiet {
            self.loading = true;
        }
        self.listing_task = cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    match &location {
                        Location::Folder(dir) => {
                            // Stamped before the read, so an item added while
                            // it runs moves the time past the stamp, and the
                            // next look reads the folder again.
                            let stamp = dir_stamp(dir);
                            listing::list_dir(dir, show_hidden)
                                .map(|mut entries| {
                                    if last_opened {
                                        entries.iter_mut().for_each(FileEntry::read_last_opened);
                                    }
                                    (entries, stamp, Vec::new())
                                })
                                .map_err(|err| ListingError::new(err.to_string()))
                        }
                        Location::Recents => Ok((read_recents(&engine), None, Vec::new())),
                        Location::Results { paths, .. } => Ok((
                            paths.iter().filter_map(FileEntry::from_path).collect(),
                            None,
                            Vec::new(),
                        )),
                        Location::Trash => bin
                            .list()
                            .map(|items| {
                                let entries = items
                                    .iter()
                                    .filter_map(|item| {
                                        let mut entry = FileEntry::from_path(&item.path)?;
                                        entry.name = item.name();
                                        Some(entry)
                                    })
                                    .collect();
                                (entries, None, items)
                            })
                            .map_err(ListingError::from),
                    }
                })
                .await;
            this.update(cx, |this, cx| {
                this.loading = false;
                match result {
                    Ok((entries, stamp, trashed)) => {
                        this.listing = entries;
                        this.listing_error = None;
                        this.listing_stamp = stamp;
                        this.trashed = trashed;
                        if let Some(dir) = this.current_folder().map(Path::to_path_buf) {
                            this.load_folder_stats(dir, cx);
                        }
                        this.tree_saw_listing(cx);
                        this.load_free_space(cx);
                    }
                    Err(err) => {
                        this.listing.clear();
                        this.listing_error = Some(err);
                        this.listing_stamp = None;
                        this.trashed.clear();
                    }
                }
                // What else is selected is asked before the rows are made
                // again. The old name leaves the selection then, and in the
                // gallery, which always shows an item, the first one takes
                // its place: no choice of the user's.
                let others: HashSet<PathBuf> = match &renamed_from {
                    Some(was) => {
                        let selected = this.selected_among_rows().into_iter();
                        let others = selected.filter(|path| *path != was.as_path());
                        others.map(Path::to_path_buf).collect()
                    }
                    None => HashSet::new(),
                };
                this.rebuild_rows(cx);
                // One of them that is still listed keeps the selection. An
                // item inside a folder that was open in the list isn't: its
                // row was under the folder's old name, and the folder is
                // closed under its new one. Giving way to it would leave
                // nothing selected.
                let kept = |path: &&Path| others.contains(*path);
                let another = !others.is_empty() && this.selected_among_rows().iter().any(kept);
                if !another {
                    this.select_paths(&select, cx);
                }
                // For what stays selected too: its file may have come back
                // another size or date, and its preview is read again then.
                this.selection_changed(cx);
                cx.notify();
            })
            .ok();
        });
    }

    /// Select the rows showing `paths`, with the first scrolled into view;
    /// paths not shown are passed over. What follows from a new selection,
    /// as its preview does, is left to the caller.
    fn select_paths(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {
        let found: Vec<usize> = paths
            .iter()
            .filter_map(|path| self.rows.iter().position(|r| r.entry.path == *path))
            .collect();
        if let Some((&first, rest)) = found.split_first() {
            self.selection.select_only(first);
            for &ix in rest {
                self.selection.toggle(ix);
            }
            self.scroll_to(first);
            self.select_row_in_columns(first, cx);
        }
    }

    /// Reload quietly what changed on disk: the folder the window shows,
    /// folders open in place in the list, and the column view's panes.
    /// Their change times are read off the UI thread, so a stalled network
    /// volume can't freeze the window, and only a folder whose time moved is
    /// read again.
    fn check_for_changes(&mut self, cx: &mut Context<Self>) {
        self.check_tree_for_changes(cx);
        self.check_index_for_changes(cx);
        let actions = crate::user_actions::actions_path();
        if self.user_actions_stamp.is_some()
            && crate::user_actions::modified(&actions) != self.user_actions_stamp
        {
            self.load_user_actions(cx);
        }
        // A look that's slow, as on a network volume, isn't joined by more.
        if self.checking_folders {
            return;
        }
        let shown = self.folders_on_screen();
        if shown.is_empty() {
            return;
        }
        self.checking_folders = true;
        cx.spawn(async move |this, cx| {
            let changed = cx
                .background_spawn(async move { subfolders::changed(shown) })
                .await;
            this.update(cx, |this, cx| {
                this.checking_folders = false;
                this.reload_changed(changed, cx);
            })
            .ok();
        })
        .detach();
    }

    /// Bring a name search's results, or Recents, up to date with the files
    /// the index has seen come and go since the list was made. The index's
    /// watchers count what they see, so a look costs two numbers to compare,
    /// and nothing more happens while they stand still. When they've moved, a
    /// search first asks which files it was and whether they're any of its
    /// business, and only runs again, quietly, for those that are. A contents
    /// search is left to Refresh: it can run for seconds.
    fn check_index_for_changes(&mut self, cx: &mut Context<Self>) {
        let (listed, recent) = self.engine.changes();
        if self.is_searching() {
            // A search on its way answers for the index as it is by then,
            // and what comes after is weighed against its results.
            if self.search_contents || self.searching || self.results_behind.catching_up {
                return;
            }
            let seen = std::mem::replace(&mut self.results_behind.seen, listed);
            let mut news = false;
            if seen != listed {
                let request = SearchRequest {
                    query: self.query.clone(),
                    scope: self.searched_folder(),
                    kind: self.config.kind_filter,
                    ..Default::default()
                };
                // Looked up only for a file that went, or one that the
                // search could list, so made only then.
                let shown = std::cell::OnceCell::new();
                let lists = |path: &Path| {
                    shown
                        .get_or_init(|| paths_of(&self.results).collect::<HashSet<&Path>>())
                        .contains(path)
                };
                let files = self.engine.changes_for(&request, seen..listed, lists);
                // Files that are none of this search's business are let go.
                news = files.as_ref().is_none_or(|files| !files.is_empty());
                if news {
                    self.results_behind.fell_behind(files);
                    // A folder that a window took off the disk, or put back,
                    // is counted as a change to anything. The search runs
                    // again for it in every window, and comes out as it was
                    // wherever it lists nothing of the folder.
                    self.results_behind.excused |= self.engine.own_since(seen);
                }
            }
            self.results_behind.forgive_after_quiet(news);
            if self.results_behind.due(news) {
                let stale = self.results_behind.stale.take();
                self.start_search(false, stale, cx);
            }
        } else if matches!(self.history.current(), Location::Recents) {
            if self.loading || self.recents_behind.catching_up {
                return;
            }
            let seen = std::mem::replace(&mut self.recents_behind.seen, recent);
            let mut news = false;
            if seen != recent {
                // A file that is written to goes first and leaves the rest
                // as it is. So one that Recents has first already changes
                // nothing but its own size and date, however often it's
                // written to, and those wait for the next read. One it
                // doesn't have first is a single change, which isn't waited
                // for to end: a download can take long.
                let written = self.engine.only_written_since(seen);
                let first = self.listing.first().map(|entry| entry.path.as_path());
                news = written.is_none();
                if news || written.as_deref() != first {
                    self.recents_behind.fell_behind(None);
                }
            }
            self.recents_behind.forgive();
            if self.recents_behind.due(news) {
                self.reload_recents(cx);
            }
        }
    }

    /// Read Recents again for what the index reported, without a sign that
    /// it's being read, and show the list if it came out another one, or
    /// the same one with a file in it that has another size or date.
    fn reload_recents(&mut self, cx: &mut Context<Self>) {
        let engine = self.engine.clone();
        self.recents_behind.stale = None;
        self.recents_behind.catching_up = true;
        self.recents_task = cx.spawn(async move |this, cx| {
            let entries = cx
                .background_spawn(async move { read_recents(&engine) })
                .await;
            this.update(cx, |this, cx| {
                // A file written to again is where it was, first, with
                // another size and date for its row to show.
                let fresh = !this
                    .listing
                    .iter()
                    .map(as_listed)
                    .eq(entries.iter().map(as_listed));
                this.recents_behind.caught_up(fresh);
                if fresh {
                    this.listing = entries;
                    this.rebuild_rows(cx);
                    // The selected file may be the one that was written to.
                    this.selection_changed(cx);
                }
            })
            .ok();
        });
    }

    /// Each folder on screen, with its change time as of reading it.
    fn folders_on_screen(&self) -> Vec<(PathBuf, Option<SystemTime>)> {
        let mut shown = Vec::new();
        if !self.loading
            && let Some(dir) = self.current_folder()
        {
            shown.push((dir.to_path_buf(), self.listing_stamp));
        }
        if self.tree_mode() {
            shown.extend(
                self.expanded
                    .iter()
                    .filter_map(|dir| Some((dir.clone(), self.children.get(dir)?.stamp))),
            );
        }
        if self.effective_view() == ViewMode::Columns {
            shown.extend(
                self.columns
                    .iter()
                    .skip(1)
                    .map(|pane| (pane.dir.clone(), pane.stamp)),
            );
        }
        shown
    }

    /// Read each of `changed` again wherever it still shows.
    fn reload_changed(&mut self, changed: Vec<PathBuf>, cx: &mut Context<Self>) {
        for dir in changed {
            if !self.loading && self.current_folder() == Some(dir.as_path()) {
                self.load_listing(Vec::new(), true, cx);
            }
            if self.expanded.contains(&dir) && self.children.contains_key(&dir) {
                self.load_children(dir.clone(), cx);
            }
            if let Some(ix) = self.columns.iter().skip(1).position(|pane| pane.dir == dir) {
                self.load_column(ix + 1, dir, None, cx);
            }
        }
    }

    fn watch_folder(&mut self, cx: &mut Context<Self>) {
        self.watch_task = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(2)).await;
                if this
                    .update(cx, |this, cx| this.check_for_changes(cx))
                    .is_err()
                {
                    break;
                }
            }
        });
    }

    fn refresh(&mut self, _: &Refresh, _: &mut Window, cx: &mut Context<Self>) {
        self.previews.clear();
        // A filter can go by more than it is given of each item, the time
        // of day for one, so it runs again even for items that come back as
        // they were.
        self.filter_source = None;
        self.load_listing(Vec::new(), true, cx);
        if self.is_searching() {
            self.run_search(false, cx);
        }
        self.reload_columns(cx);
        self.reload_children(cx);
    }

    /// Reload the column view's panes after the first, which mirrors the rows.
    fn reload_columns(&mut self, cx: &mut Context<Self>) {
        self.reload_columns_selecting(&[], cx);
    }

    /// [`Self::reload_columns`], selecting the first of `select` that is in
    /// the folder of the column in use. In no other column: selecting in one
    /// makes it the column in use, and closes the columns after it. And in
    /// none while a search's results show in the columns' place, where the
    /// items are selected among the results. The first column's selection
    /// follows the rows'.
    fn reload_columns_selecting(&mut self, select: &[PathBuf], cx: &mut Context<Self>) {
        let in_use = (self.effective_view() == ViewMode::Columns).then_some(self.active_column);
        let dirs: Vec<PathBuf> = self.columns.iter().map(|c| c.dir.clone()).collect();
        for (ix, dir) in dirs.into_iter().enumerate().skip(1) {
            let select = select
                .iter()
                .find(|path| in_use == Some(ix) && path.parent() == Some(dir.as_path()))
                .cloned();
            self.load_column(ix, dir, select, cx);
        }
    }

    /// Rebuild the displayed rows from the listing or search results.
    pub fn rebuild_rows(&mut self, cx: &mut Context<Self>) {
        // Whatever the rows were, from here on they're made of what the
        // place the window shows has listed, or a search has found.
        self.left_behind = None;
        let old: Vec<PathBuf> = self.rows.iter().map(|r| r.entry.path.clone()).collect();
        let order = self.sort_order();
        let tree = self.tree_mode();
        let mut rows: Vec<Row> = if self.is_searching() {
            self.results.clone()
        } else if tree {
            let mut rows = Vec::with_capacity(self.listing.len());
            self.tree_rows(self.listing.clone(), 0, &mut rows);
            rows
        } else {
            // Items in the Trash show the folder they came from.
            let came_from: HashMap<&Path, String> = self
                .trashed
                .iter()
                .map(|t| (t.path.as_path(), trash::original_folder(t)))
                .collect();
            self.listing
                .iter()
                .map(|e| {
                    let detail = came_from.get(e.path.as_path()).cloned();
                    let mut entry = e.clone();
                    let git = self.decorate(&mut entry);
                    let mut row = Row::new(entry, Vec::new(), detail);
                    row.git = git.unwrap_or_default().into();
                    row
                })
                .collect()
        };
        // Recents and sent results keep their own order until a sort is
        // chosen. What a search finds there is sorted like any results.
        let keep_order = matches!(
            self.history.current(),
            Location::Recents | Location::Results { .. } | Location::Trash
        ) && order == SortOrder::default()
            && !self.is_searching();
        // The tree sorts each folder's items as it builds them.
        if order.key != SortKey::Relevance && !keep_order && !tree {
            let folders_first = self.config.folders_first;
            rows.sort_by(|a, b| {
                listing::folders_on_top(&a.entry, &b.entry, folders_first)
                    .then_with(|| listing::compare(&a.entry, &b.entry, order))
            });
        }
        self.unfiltered_len = rows.len();
        self.apply_filter_to(&mut rows, cx);
        self.listed_len = rows.len();
        if let Some(colors) = &self.ls_colors {
            for row in &mut rows {
                row.name_style = crate::nu_env::name_style(colors, &row.entry);
            }
        }
        let rows = self.group_rows(rows);
        let new: Vec<PathBuf> = rows.iter().map(|r| r.entry.path.clone()).collect();
        self.selection.remap(&old, &new);
        if let Some(marquee) = self.marquee.as_mut() {
            marquee.rows_changed(&old, &new);
        }
        self.rows = rows;
        if self.effective_view() == ViewMode::Columns {
            self.sync_root_column();
        }
        self.select_first_for_gallery(cx);
        self.enter_awaited_results(cx);
        cx.notify();
    }

    /// The gallery always shows an item, like Finder: pick the first one
    /// when nothing is selected.
    fn select_first_for_gallery(&mut self, cx: &mut Context<Self>) {
        if self.effective_view() == ViewMode::Gallery
            && self.selection.is_empty()
            && !self.rows.is_empty()
        {
            self.selection.select_only(0);
            self.scroll_to(0);
            self.selection_changed(cx);
        }
    }

    // ----- search ------------------------------------------------------------

    fn on_search_event(
        &mut self,
        state: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Change => {
                let field = state.read(cx);
                let (value, selection) = (field.value().to_string(), field.selected_range());
                // An edit calls off a key that waits to move into the
                // results, even one that leaves the words as they were, as a
                // space typed and deleted does. Edits move the caret; a
                // newline, which the field drops and still reports, doesn't.
                if matches!(&self.enter_results, Some((_, at_key)) if *at_key != selection) {
                    self.enter_results = None;
                }
                // Emptying the field ends the search, as `end_search` does.
                if value.trim().is_empty() {
                    self.leave_smart_folder(window, cx);
                }
                self.set_query(value, false, cx);
            }
            InputEvent::PressEnter { .. } => {
                self.move_into_results(window, cx);
            }
            InputEvent::Focus | InputEvent::Blur => {}
        }
    }

    /// Return and Down Arrow in the search field: give the files the
    /// keyboard, with the first one selected unless something already is.
    /// While the rows aren't yet the results for what's typed, the key waits
    /// for them instead of acting on a folder's rows or an earlier search's.
    /// False when there's nothing to move into and nothing on its way.
    pub(super) fn move_into_results(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.results_pending() {
            let selection = self.search_input.read(cx).selected_range();
            self.enter_results = Some((window.window_handle(), selection));
            // The results are wanted now, so a search still waiting for a
            // pause in typing starts. One that's running is left to finish:
            // starting it over would only take longer.
            if self.search_waiting {
                self.run_search(false, cx);
            }
            return true;
        }
        self.enter_results = None;
        // Rows the window left behind aren't this place's to move into.
        if self.rows.is_empty() || self.rows_left_behind() {
            return false;
        }
        self.enter_rows(window, cx);
        true
    }

    /// More rows are on their way for what's typed: a search or a filter is
    /// running, or the index is still being built and has found nothing yet.
    fn results_pending(&self) -> bool {
        let indexing = self.search_stats.as_ref().is_some_and(|s| s.indexing);
        self.searching || self.filtering || (indexing && self.rows.is_empty())
    }

    /// A search is running and hasn't answered yet, so the file area shows
    /// placeholders. Once it has, running again leaves the area as it is
    /// until the next answer, so typing on after "No Results" doesn't flash
    /// placeholders between that message and the next.
    fn awaits_first_results(&self) -> bool {
        self.searching && self.search_stats.is_none()
    }

    /// Give the files the keyboard, with the first one selected unless
    /// something already is.
    fn enter_rows(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_files(window, cx);
        if self.selection.is_empty() {
            self.selection.select_only(0);
            self.scroll_to(0);
            self.selection_changed(cx);
        }
        cx.notify();
    }

    /// The rows were rebuilt. A Return or Down Arrow that was waiting for
    /// the results moves into them, unless more are still on their way.
    fn enter_awaited_results(&mut self, cx: &mut Context<Self>) {
        let Some((window, _)) = self.enter_results.clone() else {
            return;
        };
        if self.results_pending() {
            return;
        }
        // The keyboard moves in a window, and rows are rebuilt where there
        // is none at hand, as when a search answers.
        let finder = cx.entity();
        cx.defer(move |cx| {
            window
                .update(cx, |_, window, cx| {
                    finder.update(cx, |this, cx| this.finish_enter(window, cx))
                })
                .ok();
        });
    }

    /// Move into the results for a Return or Down Arrow that waited for them.
    fn finish_enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // More may have been asked for since the rows were rebuilt.
        if self.results_pending() {
            return;
        }
        let Some((_, selection)) = self.enter_results.take() else {
            return;
        };
        // The key was pressed in the search field. If the keyboard has gone
        // elsewhere since (a clicked row, a dialog, another tab) it stays
        // there, and so it does in the field when the caret has moved.
        let field = self.search_input.read(cx);
        let waiting =
            field.focus_handle(cx).is_focused(window) && field.selected_range() == selection;
        if waiting && !self.rows.is_empty() {
            self.enter_rows(window, cx);
        }
    }

    pub fn set_query(&mut self, query: String, immediate: bool, cx: &mut Context<Self>) {
        let query = query.trim().to_string();
        if query == self.query {
            return;
        }
        // A key waiting to move into the results was pressed for the words
        // as they were, and so was Back, for a folder to select among them.
        self.enter_results = None;
        self.select_in_results = None;
        let was_searching = self.is_searching();
        self.query = query;
        if self.query.is_empty() {
            self.search_gen += 1;
            self.search_task = Task::ready(());
            self.search_abort = AbortOnDrop::default();
            self.results.clear();
            self.content_hits.clear();
            self.search_stats = None;
            self.searching = false;
            self.search_waiting = false;
            self.new_search = false;
            self.selection.clear();
            self.rebuild_rows(cx);
            self.return_to_before_search(cx);
            return;
        }
        if !was_searching {
            self.result_sort = SortOrder {
                key: SortKey::Relevance,
                ascending: true,
            };
            self.before_search = Some(BeforeSearch {
                selected: self
                    .selection
                    .indices()
                    .filter_map(|ix| self.rows.get(ix))
                    .map(|row| row.entry.path.clone())
                    .collect(),
                // Not the effective view: with words to search for, column
                // view already counts as the list.
                view: self.config.view_mode,
                list: self.list_scroll.offset(),
                grid: self.grid_scroll.offset(),
            });
            self.drop_stale_results(cx);
        }
        self.run_new_search(!immediate, cx);
    }

    /// The search ended: select what was selected when it began, and scroll
    /// back to where the window was. Rows that have gone since are skipped,
    /// and a list that got shorter is scrolled as far as it goes.
    fn return_to_before_search(&mut self, cx: &mut Context<Self>) {
        let Some(before) = self.before_search.take() else {
            return;
        };
        let selected: HashSet<&Path> = before.selected.iter().map(PathBuf::as_path).collect();
        let items: BTreeSet<usize> = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, row)| selected.contains(row.entry.path.as_path()))
            .map(|(ix, _)| ix)
            .collect();
        // With none of them left, the gallery keeps the item it just picked.
        if !items.is_empty() {
            self.selection.select_items(items);
            self.selection_changed(cx);
        }
        // Both go back, whichever is showing: the results put both at the
        // top, and the other one would be found there when it's next chosen.
        self.list_scroll.set_offset(before.list);
        self.grid_scroll.set_offset(before.grid);
        // The gallery's strip follows the selection. So does a view chosen
        // during the search, as it would had it been chosen in the folder:
        // where it was last scrolled to needn't show what's selected.
        if (before.view != self.config.view_mode || before.view == ViewMode::Gallery)
            && let Some(ix) = self.selection.cursor()
        {
            self.scroll_to(ix);
        }
    }

    /// The rows aren't results of the search about to run: they're a
    /// folder's items, or what the other of Name and Contents found. Until
    /// it answered they'd be drawn as its results, a folder under Match or a
    /// matching line under Folder, so they go and placeholders show.
    fn drop_stale_results(&mut self, cx: &mut Context<Self>) {
        self.results.clear();
        self.content_hits.clear();
        self.search_stats = None;
        self.selection.clear();
        self.rebuild_rows(cx);
    }

    fn end_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Before the words go, so the folder's rows come back under the
        // window's own filter, and what was selected in them is found again.
        self.leave_smart_folder(window, cx);
        if self.is_searching() {
            self.search_input
                .update(cx, |s, cx| s.set_value("", window, cx));
            self.set_query(String::new(), true, cx);
        }
    }

    /// The search that's showing, for the history to keep when the window
    /// leaves it.
    fn live_search(&self) -> Option<SavedSearch> {
        self.is_searching().then(|| SavedSearch {
            query: self.query.clone(),
            in_folder: self.scope == SearchScope::Folder,
            contents: self.search_contents,
            smart: self
                .smart_folder_setup
                .is_some()
                .then(|| (self.config.kind_filter, self.filter.clone())),
        })
    }

    /// Run a search the history kept, as it was: its words, where it looked,
    /// and whether in names or inside files. The field gets the words too,
    /// as Escape there takes an empty field to have no search to end. No
    /// search is showing when this is called.
    fn restore_search(&mut self, search: SavedSearch, window: &mut Window, cx: &mut Context<Self>) {
        let scope = if search.in_folder {
            SearchScope::Folder
        } else {
            SearchScope::Computer
        };
        match search.smart {
            // A Smart Folder's search comes back whole, and ends like one:
            // what it searches with lasts no longer than it does.
            Some((kind, filter)) => {
                self.enter_smart_folder(kind, scope, search.contents, filter, window, cx);
            }
            None => {
                self.scope = scope;
                self.search_contents = search.contents;
            }
        }
        self.search_input
            .update(cx, |s, cx| s.set_value(search.query.clone(), window, cx));
        self.set_query(search.query, true, cx);
        // The toolbar shows the scope, which may have changed.
        cx.notify();
    }

    /// Run the search after its words, scope, kind, or Name or Contents
    /// changed. What it finds isn't what was scrolled through and selected
    /// in, so its results start at the top with nothing selected.
    fn run_new_search(&mut self, debounce: bool, cx: &mut Context<Self>) {
        self.new_search = self.is_searching();
        self.run_search(debounce, cx);
    }

    /// The folder a search is of, when it isn't of every search location.
    fn searched_folder(&self) -> Option<PathBuf> {
        match self.scope {
            SearchScope::Computer => None,
            SearchScope::Folder => self.current_folder().map(Path::to_path_buf),
        }
    }

    /// Run the current query on the background executor; `debounce` waits
    /// 50 ms of typing inactivity first. Stale responses are ignored.
    pub fn run_search(&mut self, debounce: bool, cx: &mut Context<Self>) {
        self.start_search(debounce, None, cx);
    }

    /// [`Self::run_search`], or with `stale` the same search made again
    /// quietly, to catch up with what the index reported. Nothing on screen
    /// says that one is running, and its answer takes the place of the
    /// results only where those changes show in it. Where they don't, the
    /// results stay, and show an item that came back with another size or
    /// date as the answer has it (see [`show_as_found`]).
    fn start_search(&mut self, debounce: bool, stale: Option<Stale>, cx: &mut Context<Self>) {
        if self.query.is_empty() {
            return;
        }
        self.search_gen += 1;
        let generation = self.search_gen;
        // A content search still running for what was asked before would
        // keep its share of the search threads, and its hold on the index,
        // until it ended by itself.
        self.search_abort = AbortOnDrop::default();
        let abort = self.search_abort.flag();
        let engine = self.engine.clone();
        let engine_for_retry = self.engine.clone();
        let quiet = stale.is_some();
        // The answer is as the index is from here on, and a search asked for
        // is as good as new: it follows the index closely again.
        match quiet {
            true => self.results_behind.catching_up = true,
            false => self.results_behind = Behind::as_of(self.engine.changes().0),
        }
        let scope = self.searched_folder();
        let scope_for_retry = scope.clone();
        let query = self.query.clone();
        let contents = self.search_contents;
        // A filter applies after the search, so fetch more for it to work on.
        let limit = if self.filter.is_empty() {
            self.config.result_limit
        } else {
            filter::FILTER_SEARCH_LIMIT.max(self.config.result_limit)
        };
        let request = SearchRequest {
            query: query.clone(),
            scope: scope.clone(),
            kind: self.config.kind_filter,
            limit,
            show_hidden: self.config.show_hidden,
            files_only: false,
            sort: Some(self.result_sort),
            full_metadata: self.wants_result_metadata(),
            last_opened: self.wants_result_last_opened(),
        };
        self.searching = !quiet;
        self.search_waiting = debounce;
        // A quiet search changes nothing on screen until it has an answer
        // that does, so the window isn't drawn again for one that hasn't.
        if !quiet {
            cx.notify();
        }
        self.search_task = cx.spawn(async move |this, cx| {
            if debounce {
                cx.background_executor()
                    .timer(Duration::from_millis(50))
                    .await;
                this.update(cx, |this, _| {
                    if this.search_gen == generation {
                        this.search_waiting = false;
                    }
                })
                .ok();
            }
            let (rows, hits, stats, pending, followed) = cx
                .background_spawn(async move {
                    // Counted before the search, so an index that opens while
                    // it runs isn't missed.
                    let pending = engine.pending(scope.as_deref());
                    let mut followed = true;
                    let (rows, hits, stats) = if contents {
                        content_search(&engine, &query, scope, request.limit, &abort)
                    } else {
                        let response = engine.search(&request);
                        // The results stay current only while the indexes
                        // say when they change.
                        followed = engine.follow_changes();
                        let rows = response
                            .hits
                            .into_iter()
                            .map(|hit| {
                                let mut row = Row::new(hit.entry, hit.highlights, None);
                                row.git = hit.git_status.unwrap_or_default().into();
                                row
                            })
                            .collect();
                        let stats = SearchStats {
                            elapsed: response.elapsed,
                            truncated: response.truncated,
                            sort_chooses: response.sort_chooses,
                            indexing: response.indexing,
                            stopped: false,
                        };
                        (rows, HashMap::new(), stats)
                    };
                    (rows, hits, stats, pending, followed)
                })
                .await;
            let retry = this
                .update(cx, |this, cx| {
                    if this.search_gen != generation {
                        return false;
                    }
                    this.searching = false;
                    let retry = stats.indexing;
                    // Results from an index that was still being built give
                    // way to whatever it answers next, as they do for a
                    // search that was asked for: only an answer says that
                    // the index is built.
                    let partial = this.search_stats.as_ref().is_some_and(|s| s.indexing);
                    let fresh = partial
                        || stale
                            .as_ref()
                            .is_none_or(|stale| stale.shows_in(&this.results, &rows));
                    // An answer that isn't shown still says how the items
                    // on screen are now, and their rows take that from it.
                    // A file that was saved comes first among the matches
                    // that are as good as it, so the answer after a save is
                    // often the same items in another order: were only an
                    // answer that is shown to bring a new size and date,
                    // the file's row would keep the ones it had.
                    let updated = !fresh && show_as_found(&mut this.results, &rows);
                    if quiet {
                        // An index still being built hasn't had its say.
                        this.results_behind.caught_up(fresh || updated || retry);
                    }
                    if !fresh {
                        if updated {
                            this.rebuild_rows(cx);
                            // The selected item may be one that was saved.
                            this.selection_changed(cx);
                        }
                        return retry;
                    }
                    this.results = rows;
                    this.content_hits = hits;
                    this.search_stats = Some(stats);
                    // Only for the first answer to a new search. One that
                    // runs again leaves the selection and the scroll alone.
                    if std::mem::take(&mut this.new_search) {
                        this.selection.clear();
                        this.scroll_views_to_top();
                    }
                    this.rebuild_rows(cx);
                    // Back led to this search from a folder. If it's one of
                    // the results it's selected, as in a folder Back leads to.
                    if let Some(left) = this.select_in_results.take()
                        && let Some(ix) = this.rows.iter().position(|r| r.entry.path == left)
                    {
                        this.selection.select_only(ix);
                        this.scroll_to(ix);
                    }
                    this.selection_changed(cx);
                    retry
                })
                .unwrap_or(false);
            if retry {
                // Search again as soon as there's another index to look in:
                // a saved one opened, or a location finished indexing. Asking
                // takes each index's lock, which a scan may hold, so it's
                // asked off the UI thread. A newer search drops this task.
                let executor = cx.background_executor().clone();
                cx.background_spawn(async move {
                    while engine_for_retry.pending(scope_for_retry.as_deref()) >= pending.max(1) {
                        executor.timer(Duration::from_millis(25)).await;
                    }
                })
                .await;
                this.update(cx, |this, cx| {
                    if this.search_gen == generation {
                        // A quiet search stays quiet. This time it's made
                        // for the index that is ready, not for news of files.
                        this.results_behind.excused = quiet;
                        this.start_search(false, quiet.then_some(Stale::Everything), cx);
                    }
                })
                .ok();
            } else if !followed {
                // The answer came as soon as its index was built, which is
                // before the index can say when a file comes or goes. A
                // folder outside the search locations has only its searches
                // to ask it to.
                follow_once_watched(engine_for_retry, cx).await;
            }
        });
    }

    /// The results' sort changed, and the caller puts the rows on screen in
    /// the new order. Where the search says a sort may choose its list's
    /// items, the sort also says which ones the result limit lets in, so the
    /// search runs again. That isn't a new search: the rows keep their
    /// selection and their place. Any other list has the same items whatever
    /// the order: one the limit didn't cut holds every match, and one with
    /// loose matches in it stays the best matches. It is searched again only
    /// for a date it's now sorted by and wasn't read with. A contents search
    /// lists the files it comes to first, whatever the sort.
    ///
    /// # Arguments
    ///
    /// * `had` - What [`Self::result_reads`] said before the change
    /// * `cx` - The browser's context
    fn result_sort_changed(&mut self, had: (bool, bool), cx: &mut Context<Self>) {
        if self.search_contents {
            return;
        }
        // The answer on screen, unless a search is on its way to replace it.
        let answer = self.search_stats.as_ref().filter(|_| !self.searching);
        if answer.is_some_and(|stats| !stats.sort_chooses) {
            self.read_more_for_results(had, cx);
        } else {
            self.run_search(false, cx);
        }
    }

    pub fn set_scope(&mut self, scope: SearchScope, cx: &mut Context<Self>) {
        if self.scope != scope {
            self.scope = scope;
            self.run_new_search(false, cx);
            // The toolbar shows the scope even when nothing is searched.
            cx.notify();
        }
    }

    /// Turn on Search Only in This Folder, as `--here` asks. Like the
    /// toolbar's button, it does nothing where the window shows no folder.
    pub fn search_here(&mut self, cx: &mut Context<Self>) {
        if self.current_folder().is_some() {
            self.set_scope(SearchScope::Folder, cx);
        }
    }

    pub fn set_kind(&mut self, kind: KindFilter, cx: &mut Context<Self>) {
        if self.config.kind_filter != kind {
            self.config.kind_filter = kind;
            self.settings_changed(cx);
            self.run_new_search(false, cx);
        }
    }

    pub fn set_search_contents(&mut self, contents: bool, cx: &mut Context<Self>) {
        if self.search_contents != contents {
            self.search_contents = contents;
            // Outside a search the rows are a folder's, and stay.
            if self.is_searching() {
                self.drop_stale_results(cx);
            }
            self.run_new_search(false, cx);
        }
    }

    fn focus_search(&mut self, _: &FocusSearch, window: &mut Window, cx: &mut Context<Self>) {
        self.search_input.update(cx, |s, cx| {
            s.focus(window, cx);
            s.select_all(window, cx);
        });
    }

    // ----- index status -------------------------------------------------------

    fn poll_index_status(&mut self, cx: &mut Context<Self>) {
        // Reading the status takes each index's lock, which a scan may hold,
        // or a change to the index that waits for a content search to end,
        // so it's read off the UI thread.
        let engine = self.engine.clone();
        self.status_task = cx.spawn(async move |this, cx| {
            let status = cx
                .background_spawn({
                    let engine = engine.clone();
                    async move { engine.status() }
                })
                .await;
            this.update(cx, |this, cx| {
                this.index_status = status;
                cx.notify();
            })
            .ok();
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(400))
                    .await;
                let status = cx
                    .background_spawn({
                        let engine = engine.clone();
                        async move { engine.status() }
                    })
                    .await;
                let keep_going = this
                    .update(cx, |this, cx| {
                        let was_scanning = this.index_status.iter().any(|s| s.scanning);
                        this.index_status = status;
                        let scanning = this.index_status.iter().any(|s| s.scanning);
                        if was_scanning && !scanning {
                            // The index can now find terminals outside the app folders.
                            this.detect_terminals(cx);
                            if this.is_searching() {
                                this.run_search(false, cx);
                            }
                            if matches!(this.history.current(), Location::Recents) {
                                this.load_listing(Vec::new(), true, cx);
                            }
                            this.reload_folder_stats(cx);
                        }
                        cx.notify();
                        // Keep polling while fff-search finishes, so the
                        // footer stops saying so when it's done.
                        scanning || this.index_status.iter().any(|s| s.finishing)
                    })
                    .unwrap_or(false);
                if !keep_going {
                    break;
                }
            }
            // fff-search starts watching an index's folders when the index
            // is finished, which is about now and takes it a moment.
            follow_once_watched(engine, cx).await;
        });
    }

    /// What the index is doing now, as of the last status poll.
    pub fn index_activity(&self) -> Option<IndexActivity> {
        IndexActivity::of(&self.index_status)
    }

    /// Files found so far while some location is scanning.
    pub fn indexing_progress(&self) -> Option<usize> {
        match self.index_activity()? {
            IndexActivity::Scanning(n) => Some(n),
            IndexActivity::Finishing => None,
        }
    }

    pub fn indexed_files(&self) -> usize {
        self.index_status.iter().map(|s| s.indexed_files).sum()
    }

    pub fn set_search_roots(&mut self, roots: Vec<PathBuf>, cx: &mut Context<Self>) {
        // Rules open in Settings go with the row they were under.
        if self
            .root_rules_open()
            .is_some_and(|open| !roots.iter().any(|r| r == open))
        {
            self.root_rules = None;
        }
        self.config.search_roots = roots;
        self.settings_changed(cx);
        // While indexing waits for Full Disk Access, the new folders wait too.
        if !crate::disk_access::index_held(cx) {
            self.index_search_roots(cx);
        }
        cx.notify();
    }

    /// Index the folders in the search settings, off the UI thread.
    pub(super) fn index_search_roots(&mut self, cx: &mut Context<Self>) {
        let engine = self.engine.clone();
        let roots = self.config.search_roots.clone();
        self.roots_task = cx.spawn(async move |this, cx| {
            cx.background_spawn(async move { engine.set_roots(&roots) })
                .await;
            this.update(cx, |this, cx| this.poll_index_status(cx)).ok();
        });
    }

    /// Find apps by name from the app folders in "This Computer" searches,
    /// or stop.
    pub fn set_search_apps(&mut self, on: bool, cx: &mut Context<Self>) {
        self.config.search_apps = on;
        self.settings_changed(cx);
        self.engine.set_app_dirs(&self.config.app_dirs());
        if self.is_searching() {
            self.run_search(false, cx);
        }
        cx.notify();
    }

    /// Change fff-search's options (Settings › Search Engine). Options that
    /// shape the index rebuild it, off the UI thread; the search reruns.
    pub fn update_search_settings(
        &mut self,
        edit: impl FnOnce(&mut fffinder_core::SearchSettings),
        cx: &mut Context<Self>,
    ) {
        edit(&mut self.config.search);
        self.settings_changed(cx);
        let engine = self.engine.clone();
        let settings = self.config.search.clone();
        self.search_settings_task = cx.spawn(async move |this, cx| {
            cx.background_spawn(async move { engine.set_search_settings(settings) })
                .await;
            this.update(cx, |this, cx| {
                this.poll_index_status(cx);
                if this.is_searching() {
                    this.run_search(false, cx);
                }
            })
            .ok();
        });
        cx.notify();
    }

    /// The most results a search shows.
    pub fn set_result_limit(&mut self, limit: usize, cx: &mut Context<Self>) {
        self.config.result_limit = limit.max(1);
        self.settings_changed(cx);
        if self.is_searching() {
            self.run_search(false, cx);
        }
        cx.notify();
    }

    pub(super) fn rescan(&mut self, _: &Rescan, window: &mut Window, cx: &mut Context<Self>) {
        let engine = self.engine.clone();
        cx.background_spawn(async move { engine.rescan() }).detach();
        window.push_notification("Rescanning the search index…", cx);
        self.poll_index_status(cx);
    }

    // ----- selection ----------------------------------------------------------

    /// Close this window; a picker window cancels the pick.
    pub(super) fn close_window(&self, window: &mut Window) {
        if self.picker.is_some() {
            crate::picker::cancel();
        }
        window.remove_window();
    }

    pub fn focus_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.files_focus.focus(window, cx);
    }

    pub fn files_focused(&self, window: &Window) -> bool {
        self.files_focus.is_focused(window)
    }

    /// What had the keyboard is no longer drawn. Keys then go nowhere, the
    /// window's shortcuts included, until something is clicked. When it was
    /// a part of this browser, the files take the keyboard: the sidebar's
    /// tree, hidden or shown as a list, from here or from another window; a
    /// menu whose item or button went from under it; the field of a name
    /// being edited, when a key took the window to another folder.
    fn keyboard_lost(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Every browser in the window is told. For the one that had the
        // keyboard, the nearest thing still drawn around what went is the
        // browser itself, when a whole part of it went, or something in it.
        let Some(nearest) = window.focus_lost_restore_target(cx) else {
            return;
        };
        // A name still being edited ends in inline_rename.rs when its field
        // goes, where what was typed is kept or dropped and the keyboard
        // goes back. While the window is inactive the edit is left alone
        // there, and its field has the keyboard again once it is drawn again.
        if self.renaming.is_some() || !self.focus.contains(&nearest, window) {
            return;
        }
        self.focus_files(window, cx);
        // The frame being drawn found the files without the keyboard, and
        // moving it now asks for no other frame. Without one the selection
        // would go on looking inactive.
        window.defer(cx, |window, _| window.refresh());
    }

    /// A press on what takes no keys: a bar, the sidebar's list, the space
    /// around the controls. It would give the keyboard to the browser as a
    /// whole, where typed letters and the arrow keys go nowhere. The keyboard
    /// stays where it is instead, so a search field goes on taking letters,
    /// and the files their keys, after a click on the status bar or on a
    /// favorite. The files get it when the browser as a whole already has
    /// it, or something outside this browser does, like split view's other
    /// pane.
    fn keyboard_stays(&mut self, _: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // A part that takes the keyboard has taken it by now, and a button
        // that leaves it where it is has said so.
        if window.default_prevented() {
            return;
        }
        if self.focus.is_focused(window) || !self.focus.contains_focused(window, cx) {
            self.focus_files(window, cx);
        }
        window.prevent_default();
    }

    /// Mouse selection on row `ix` with Finder modifier semantics.
    pub fn click_row(
        &mut self,
        ix: usize,
        modifiers: Modifiers,
        click_count: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A name still being edited here was refused by this same press, which
        // was to leave the field. The selection stays with the item being named.
        if self.renaming.is_some() {
            return;
        }
        self.focus_files(window, cx);
        if click_count >= 2 {
            self.selection.select_only(ix);
            let folder = self.rows.get(ix).filter(|row| row.entry.is_navigable());
            match folder {
                // Cmd+double-click opens a folder in a tab of its own.
                Some(row) if modifiers.secondary(cx) && self.picker.is_none() => {
                    let location = Location::Folder(row.entry.path.clone());
                    self.open_in_new_tabs(vec![location], window, cx);
                }
                _ => self.open_rows(vec![ix], window, cx),
            }
            return;
        }
        if modifiers.secondary(cx) {
            self.selection.toggle(ix);
        } else if modifiers.shift {
            self.selection.extend_to(ix);
        } else {
            self.selection.select_only(ix);
        }
        self.selection_changed(cx);
        cx.notify();
    }

    /// Right-click selects the item unless it is already part of the selection.
    pub fn right_click_row(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.item_menu_at = Some(window.mouse_position());
        self.focus_files(window, cx);
        if !self.selection.contains(ix) {
            self.selection.select_only(ix);
            self.selection_changed(cx);
        }
        cx.notify();
    }

    /// True once for the right-click that opened an item's menu.
    pub fn take_item_menu_click(&mut self, position: Point<Pixels>) -> bool {
        self.item_menu_at.take() == Some(position)
    }

    /// A press in the empty part of a view: start a box, and unless Cmd or
    /// Shift is held to add to what's selected, clear the selection.
    pub(super) fn press_in_empty_space(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The rest of a double-click on something else, as on a row. Left
        // to go on, it would give the files the keyboard.
        if !self.presses.in_empty_space(event.click_count) {
            cx.stop_propagation();
            return;
        }
        // As with a click on a row: this press was refused, and only said why.
        if self.renaming.is_some() {
            return;
        }
        self.focus_files(window, cx);
        self.begin_marquee(event, cx);
        if !event.modifiers.secondary(cx) && !event.modifiers.shift {
            self.clear_selection(cx);
        }
    }

    pub fn clear_selection(&mut self, cx: &mut Context<Self>) {
        match self.effective_view() {
            ViewMode::Columns => self.deselect_in_column(),
            _ => self.selection.clear(),
        }
        self.selection_changed(cx);
        cx.notify();
    }

    /// Whether anything is selected in the view that's showing. In the
    /// column view that's the item selected in the column in use, which the
    /// selection the other views show needn't hold. With the first column
    /// in use that selection counts too: it can hold items no column shows
    /// selected, as after Select All or a change of view, and the status
    /// bar counts them.
    fn has_selection(&self) -> bool {
        match self.effective_view() {
            ViewMode::Columns => {
                self.column_selection().is_some()
                    || (self.active_column == 0 && !self.selection.is_empty())
            }
            _ => !self.selection.is_empty(),
        }
    }

    fn selection_changed(&mut self, cx: &mut Context<Self>) {
        let wants_preview = matches!(self.effective_view(), ViewMode::Gallery | ViewMode::Columns)
            || self.quick_look_open
            || self.shows_preview_pane();
        if wants_preview && let Some(entry) = self.primary_entry() {
            self.ensure_preview(&entry, cx);
            // Quick Look's window follows clicks in the browser.
            if self.quick_look_open {
                self.ensure_pdf(&entry, cx);
                self.ensure_explore(cx);
            }
        }
    }

    /// How much the selected items add up to, as far as their sizes are known.
    /// `None` when none of them has a known size.
    pub(super) fn selected_size(&self) -> Option<u64> {
        if self.effective_view() == ViewMode::Columns {
            return self.column_selection().and_then(|entry| entry.size);
        }
        let revision = self.selection.revision();
        if let Some((worked_out_for, size)) = self.selected_size_memo.get()
            && worked_out_for == revision
        {
            return size;
        }
        let size = self
            .selection
            .indices()
            .filter_map(|ix| self.rows.get(ix)?.entry.size)
            .reduce(u64::saturating_add);
        self.selected_size_memo.set(Some((revision, size)));
        size
    }

    /// The selected folders, in display order.
    pub(super) fn selected_folders(&self) -> Vec<PathBuf> {
        self.selected_entries()
            .into_iter()
            .filter(FileEntry::is_navigable)
            .map(|entry| entry.path)
            .collect()
    }

    /// The entries the window lists, in display order. Rows it left behind
    /// aren't among them: they're another place's.
    fn listed_entries(&self) -> Vec<FileEntry> {
        if self.rows_left_behind() {
            return Vec::new();
        }
        self.rows.iter().map(|r| r.entry.clone()).collect()
    }

    /// Selected entries, in display order.
    pub fn selected_entries(&self) -> Vec<FileEntry> {
        if self.effective_view() == ViewMode::Columns {
            return self.column_selection().into_iter().collect();
        }
        self.selection
            .indices()
            .filter_map(|ix| self.rows.get(ix).map(|r| r.entry.clone()))
            .collect()
    }

    /// The items selected among the rows. In the column view the rows are
    /// the first column's, and what counts is the item selected there while
    /// it is the column in use: only then does the window select in it by
    /// itself (see [`Self::select_row_in_columns`]), and the other views'
    /// selection can hold items that no column shows selected.
    fn selected_among_rows(&self) -> Vec<&Path> {
        if self.effective_view() == ViewMode::Columns {
            let first = self.columns.first().filter(|_| self.active_column == 0);
            let selected = first.and_then(|pane| pane.entries.get(pane.selected?));
            let path = selected.map(|entry| entry.path.as_path());
            return path.into_iter().collect();
        }
        self.selection
            .indices()
            .filter_map(|ix| self.rows.get(ix))
            .map(|row| row.entry.path.as_path())
            .collect()
    }

    /// The focused item: the cursor, or the first selected item.
    pub fn primary_entry(&self) -> Option<FileEntry> {
        if self.effective_view() == ViewMode::Columns {
            return self.column_selection();
        }
        self.selection
            .cursor()
            .filter(|ix| self.selection.contains(*ix))
            .or_else(|| self.selection.indices().next())
            .and_then(|ix| self.rows.get(ix))
            .map(|r| r.entry.clone())
    }

    fn move_selection(
        &mut self,
        dx: isize,
        dy: isize,
        extend: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.rows_left_behind() {
            return;
        }
        let view = self.effective_view();
        if view == ViewMode::Columns {
            self.move_in_columns(dx, dy, window, cx);
            return;
        }
        if dy == 0 && !extend && self.tree_key(dx, cx) {
            return;
        }
        let delta = match view {
            // Up and Down keep the column, across group headers.
            ViewMode::Icons => match self.selection.cursor() {
                Some(ix) if dy != 0 => self
                    .icon_step(ix, dy > 0)
                    .map_or(0, |to| to as isize - ix as isize),
                _ => dx + dy * self.grid_cols.max(1) as isize,
            },
            ViewMode::Gallery => dx + dy,
            _ => dy,
        };
        if delta == 0 {
            return;
        }
        self.selection.move_by(delta, extend, self.rows.len());
        if let Some(ix) = self.selection.cursor() {
            self.scroll_to(ix);
        }
        self.selection_changed(cx);
        cx.notify();
    }

    /// Home and End: go to the first or last item, or extend the selection
    /// to it. In columns, the same within the active column.
    fn move_to_end(
        &mut self,
        last: bool,
        extend: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.rows_left_behind() {
            return;
        }
        if self.effective_view() == ViewMode::Columns {
            let col = self.active_column;
            let end = self
                .columns
                .get(col)
                .and_then(|pane| pane.entries.len().checked_sub(1));
            if let Some(end) = end {
                self.select_in_column(col, if last { end } else { 0 }, window, cx);
            }
            return;
        }
        let Some(end) = self.rows.len().checked_sub(1) else {
            return;
        };
        let ix = if last { end } else { 0 };
        if extend {
            self.selection.extend_to(ix);
        } else {
            self.selection.select_only(ix);
        }
        self.scroll_to(ix);
        self.selection_changed(cx);
        cx.notify();
    }

    /// Page Up and Page Down: move the selection a screenful of items, or
    /// extend it that far. The gallery's strip has no pages to speak of.
    pub(super) fn move_by_page(
        &mut self,
        direction: isize,
        extend: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.rows_left_behind() {
            return;
        }
        let height = f32::from(self.content_height) / crate::theme::ui_scale();
        let lines = |line: f32| ((height / line).floor() as isize).max(1);
        let delta = match self.effective_view() {
            ViewMode::Gallery => return,
            ViewMode::Columns => {
                self.move_in_columns(0, direction * lines(views::COLUMN_ROW), window, cx);
                return;
            }
            ViewMode::List => lines(views::LIST_ROW),
            ViewMode::Icons => {
                let (_, tile_height) = views::tile_size(self.config.icon_size);
                lines(tile_height) * self.grid_cols.max(1) as isize
            }
        };
        self.selection
            .move_by(direction * delta, extend, self.rows.len());
        if let Some(ix) = self.selection.cursor() {
            self.scroll_to(ix);
        }
        self.selection_changed(cx);
        cx.notify();
    }

    pub fn scroll_to(&self, ix: usize) {
        match self.effective_view() {
            ViewMode::Icons => self
                .grid_scroll
                .scroll_to_item(self.icon_line_index(ix), ScrollStrategy::Nearest),
            ViewMode::Gallery => self.strip_scroll.scroll_to_item(ix, ScrollStrategy::Center),
            ViewMode::List => self
                .list_scroll
                .scroll_to_item(self.list_line_of(ix), ScrollStrategy::Nearest),
            // Each column scrolls itself. A scroll asked of the list would
            // wait until the list is next drawn, and then move a search's
            // results.
            ViewMode::Columns => {}
        }
    }

    /// Put the list and the icon view at the top, for rows that aren't the
    /// ones they were scrolled through. The offsets move at once. A scroll
    /// to the first item would wait until each view is next drawn, and that
    /// can be after a search has ended and put a folder's place back.
    fn scroll_views_to_top(&self) {
        let top = point(Pixels::ZERO, Pixels::ZERO);
        self.list_scroll.set_offset(top);
        self.grid_scroll.set_offset(top);
    }

    /// The letters typed so far for type-to-select, with `text` added: those
    /// typed within a second of each other, in lowercase.
    fn typed_prefix(&mut self, text: &str, cx: &App) -> String {
        let now = cx.background_executor().now();
        if self
            .type_select_at
            .is_none_or(|at| now.saturating_duration_since(at) > Duration::from_secs(1))
        {
            self.type_select.clear();
        }
        self.type_select.push_str(text);
        self.type_select_at = Some(now);
        self.type_select.to_lowercase()
    }

    /// Finder's type-to-select: letters typed within a second of each other
    /// form a prefix, and the first item starting with it is selected (or
    /// the next one after it, alphabetically, when none does).
    pub fn type_to_select(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let prefix = self.typed_prefix(text, cx);
        // The letters still count, for the ones typed after them when the
        // place the window went to has been read.
        if self.rows_left_behind() {
            return;
        }
        let pick = |names: Vec<String>| -> Option<usize> {
            let lower: Vec<String> = names.iter().map(|n| n.to_lowercase()).collect();
            lower
                .iter()
                .position(|n| n.starts_with(&prefix))
                .or_else(|| {
                    lower
                        .iter()
                        .enumerate()
                        .filter(|(_, n)| n.as_str() > prefix.as_str())
                        .min_by(|a, b| a.1.cmp(b.1))
                        .map(|(ix, _)| ix)
                })
                .or_else(|| names.len().checked_sub(1))
        };
        if self.effective_view() == ViewMode::Columns {
            let col = self.active_column;
            let Some(pane) = self.columns.get(col) else {
                return;
            };
            if let Some(ix) = pick(pane.entries.iter().map(|e| e.name.clone()).collect()) {
                self.select_in_column(col, ix, window, cx);
            }
            return;
        }
        if let Some(ix) = pick(self.rows.iter().map(|r| r.entry.name.clone()).collect()) {
            self.selection.select_only(ix);
            self.scroll_to(ix);
            self.selection_changed(cx);
            cx.notify();
        }
    }

    fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        if self.rows_left_behind() {
            return;
        }
        self.selection.select_all(self.rows.len());
        cx.notify();
    }

    fn escape(&mut self, _: &Escape, window: &mut Window, cx: &mut Context<Self>) {
        if crate::system::forget_cut(cx) {
            return;
        }
        if self.has_selection() {
            self.clear_selection(cx);
        } else if self.is_searching() {
            self.end_search(window, cx);
        } else if self.picker.is_some() {
            crate::picker::cancel();
        }
    }

    // ----- opening ------------------------------------------------------------

    fn open_selected(&mut self, _: &OpenSelected, window: &mut Window, cx: &mut Context<Self>) {
        if self.picker.is_some() {
            self.choose(&Choose, window, cx);
            return;
        }
        if self.effective_view() == ViewMode::Columns {
            if let Some(entry) = self.column_selection() {
                self.open_entries(vec![entry], window, cx);
            }
            return;
        }
        let rows: Vec<usize> = self.selection.indices().collect();
        self.open_rows(rows, window, cx);
    }

    pub fn open_rows(&mut self, rows: Vec<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let entries: Vec<FileEntry> = rows
            .into_iter()
            .filter_map(|ix| self.rows.get(ix).map(|r| r.entry.clone()))
            .collect();
        if self.picker.is_some() {
            // Double-click a folder to browse it; anything else is the choice.
            if let [only] = entries.as_slice()
                && only.is_navigable()
            {
                self.navigate(Location::Folder(only.path.clone()), window, cx);
                return;
            }
            self.choose(&Choose, window, cx);
            return;
        }
        self.open_entries(entries, window, cx);
    }

    /// Folders navigate; files and apps open with the system default (or an
    /// editor, for text files no app claims).
    pub fn open_entries(
        &mut self,
        entries: Vec<FileEntry>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let query = self.is_searching().then(|| self.query.clone());
        if let Some(folder) = entries.iter().find(|e| e.is_navigable()) {
            self.navigate(Location::Folder(folder.path.clone()), window, cx);
            return;
        }
        // Archives unpack beside themselves, as Finder's Archive Utility does.
        let (archives, files): (Vec<PathBuf>, Vec<PathBuf>) = entries
            .iter()
            .map(|e| e.path.clone())
            .partition(|p| make::is_archive(p));
        self.extract_archives(archives, window, cx);
        self.open_files(files, window, cx);
        let engine = self.engine.clone();
        let paths: Vec<PathBuf> = entries.into_iter().map(|e| e.path).collect();
        cx.background_spawn(async move {
            for path in paths {
                engine.track_open(&path, query.as_deref());
            }
        })
        .detach();
    }

    pub(super) fn choose(&mut self, _: &Choose, _: &mut Window, _: &mut Context<Self>) {
        let Some(picker) = self.picker else { return };
        let mut paths: Vec<PathBuf> = self
            .selected_entries()
            .into_iter()
            .map(|e| e.path)
            .collect();
        if paths.is_empty() {
            return;
        }
        if !picker.multiple {
            paths.truncate(1);
        }
        crate::picker::choose(&paths);
    }

    // ----- view state -----------------------------------------------------------

    /// Show the view and sort last chosen in the folder being opened. A folder
    /// with none keeps the view this browser is showing.
    fn show_folder_view(&mut self, cx: &App) {
        if !self.config.remember_folder_views {
            return;
        }
        let Location::Folder(dir) = self.history.current() else {
            return;
        };
        let Some((view, sort)) = self.settings.read(cx).folder_view(dir) else {
            return;
        };
        if view != ViewMode::Gallery {
            self.forget_pdf_surface(pdf::Surface::Gallery);
        }
        self.config.view_mode = view;
        self.config.sort = sort;
        // Opening a folder isn't choosing anything, so there's nothing to publish.
        self.published.view_mode = view;
        self.published.sort = sort;
    }

    /// A view or sort was chosen: this folder opens with it from now on.
    fn remember_folder_view(&mut self, cx: &mut Context<Self>) {
        if !self.config.remember_folder_views || self.split_pane || self.is_searching() {
            return;
        }
        let Location::Folder(dir) = self.history.current() else {
            return;
        };
        let (dir, view, sort) = (dir.clone(), self.config.view_mode, self.config.sort);
        self.settings.update(cx, |settings, cx| {
            settings.remember_folder_view(dir, view, sort, cx)
        });
    }

    /// Settings: remember what's chosen in each folder, or stop.
    ///
    /// # Arguments
    ///
    /// * `on` - Whether each folder opens with the view and sort chosen in it
    pub fn set_remember_folder_views(&mut self, on: bool, cx: &mut Context<Self>) {
        self.config.remember_folder_views = on;
        self.settings_changed(cx);
        cx.notify();
    }

    pub fn set_view_mode(&mut self, mode: ViewMode, cx: &mut Context<Self>) {
        if self.config.view_mode == mode {
            // It may only have been inherited from the last folder; choosing
            // it means this folder opens with it from now on.
            self.remember_folder_view(cx);
            return;
        }
        self.config.view_mode = mode;
        if mode != ViewMode::Gallery {
            self.forget_pdf_surface(pdf::Surface::Gallery);
        }
        // Only the list shows open folders' items.
        self.rebuild_rows(cx);
        if mode == ViewMode::Columns {
            self.columns.clear();
            self.sync_root_column();
        }
        if let Some(ix) = self.selection.cursor() {
            self.scroll_to(ix);
        }
        self.select_first_for_gallery(cx);
        self.selection_changed(cx);
        self.settings_changed(cx);
        self.remember_folder_view(cx);
        cx.notify();
    }

    pub fn set_sort(&mut self, key: SortKey, cx: &mut Context<Self>) {
        let current = self.sort_order();
        // Relevance has no direction to turn around. Chosen again, it is
        // the sort the results already have, and no change to search again
        // for.
        if key == SortKey::Relevance && current.key == key {
            return;
        }
        let order = if current.key == key {
            SortOrder {
                key,
                ascending: !current.ascending,
            }
        } else {
            SortOrder {
                key,
                ascending: !matches!(key, SortKey::Modified | SortKey::Size),
            }
        };
        if self.is_searching() {
            let read_for_results = self.result_reads();
            self.result_sort = order;
            self.result_sort_changed(read_for_results, cx);
        } else {
            self.config.sort = order;
            self.settings_changed(cx);
            self.remember_folder_view(cx);
            if key == SortKey::LastOpened {
                // Last-opened dates are only read when something needs them.
                self.load_listing(Vec::new(), true, cx);
            }
            // The column view's further columns are sorted as they're read.
            self.reload_columns(cx);
        }
        self.rebuild_rows(cx);
    }

    pub fn set_ascending(&mut self, ascending: bool, cx: &mut Context<Self>) {
        if self.is_searching() {
            // The direction the results already have is no change to search
            // again for.
            if self.result_sort.ascending != ascending {
                self.result_sort.ascending = ascending;
                self.result_sort_changed(self.result_reads(), cx);
            }
        } else {
            self.config.sort.ascending = ascending;
            self.settings_changed(cx);
            self.remember_folder_view(cx);
            self.reload_columns(cx);
        }
        self.rebuild_rows(cx);
    }

    pub fn current_sort(&self) -> SortOrder {
        self.sort_order()
    }

    fn toggle_hidden(&mut self, _: &ToggleHidden, _: &mut Window, cx: &mut Context<Self>) {
        self.set_show_hidden(!self.config.show_hidden, cx);
    }

    pub fn set_show_hidden(&mut self, show: bool, cx: &mut Context<Self>) {
        if self.config.show_hidden == show {
            return;
        }
        self.config.show_hidden = show;
        self.settings_changed(cx);
        self.show_hidden_changed(cx);
    }

    /// Hidden files came or went: list everything again.
    fn show_hidden_changed(&mut self, cx: &mut Context<Self>) {
        self.load_listing(Vec::new(), true, cx);
        self.reload_columns(cx);
        self.reload_children(cx);
        if self.is_searching() {
            self.run_search(false, cx);
        }
        cx.notify();
    }

    pub(super) fn toggle_sidebar(
        &mut self,
        _: &ToggleSidebar,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.config.show_sidebar = !self.config.show_sidebar;
        self.settings_changed(cx);
        cx.notify();
    }

    pub fn set_icon_size(&mut self, size: f32, cx: &mut Context<Self>) {
        self.config.icon_size = size.clamp(32., 128.);
        self.settings_changed(cx);
        cx.notify();
    }

    /// Change the preview text size; `None` goes back to the default.
    pub fn set_preview_font_size(&mut self, size: Option<f32>, cx: &mut Context<Self>) {
        use fffinder_core::config::{DEFAULT_PREVIEW_FONT_SIZE, FONT_SIZE_RANGE, in_range};
        let size = size.unwrap_or(DEFAULT_PREVIEW_FONT_SIZE);
        self.config.preview_font_size = in_range(size, FONT_SIZE_RANGE, DEFAULT_PREVIEW_FONT_SIZE);
        self.settings_changed(cx);
        cx.notify();
    }

    /// Change the Nushell panel's text size; `None` goes back to the default.
    pub fn set_nu_font_size(&mut self, size: Option<f32>, cx: &mut Context<Self>) {
        use fffinder_core::config::{DEFAULT_NU_FONT_SIZE, FONT_SIZE_RANGE, in_range};
        let size = size.unwrap_or(DEFAULT_NU_FONT_SIZE);
        self.config.nu_font_size = in_range(size, FONT_SIZE_RANGE, DEFAULT_NU_FONT_SIZE);
        self.settings_changed(cx);
        cx.notify();
    }

    /// Scale all text and controls (Settings › Text size); `None` resets it.
    pub fn set_ui_scale(&mut self, scale: Option<f32>, cx: &mut Context<Self>) {
        use fffinder_core::config::{UI_SCALE_RANGE, in_range};
        // Whole tenths, so steps land on 90%, 100%, 110%, …
        let scale = (in_range(scale.unwrap_or(1.0), UI_SCALE_RANGE, 1.0) * 10.).round() / 10.;
        self.config.ui_scale = scale;
        crate::theme::set_ui_scale(scale, cx);
        self.settings_changed(cx);
        cx.notify();
    }

    /// Scale everything 10% bigger (`steps` > 0) or smaller.
    pub fn step_ui_scale(&mut self, steps: f32, cx: &mut Context<Self>) {
        let scale = self.config.ui_scale() + steps * 0.1;
        self.set_ui_scale(Some(scale), cx);
    }

    /// Make the Nushell panel's text one point bigger (`steps` > 0) or smaller.
    pub fn step_nu_font_size(&mut self, steps: f32, cx: &mut Context<Self>) {
        let size = self.config.nu_font_size() + steps;
        self.set_nu_font_size(Some(size), cx);
    }

    /// Make the preview text one point bigger (`steps` > 0) or smaller.
    pub fn step_preview_font_size(&mut self, steps: f32, cx: &mut Context<Self>) {
        let size = self.config.preview_font_size() + steps;
        self.set_preview_font_size(Some(size), cx);
    }

    fn toggle_appearance(
        &mut self,
        _: &ToggleAppearance,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use fffinder_core::Appearance;
        self.config.appearance = if cx.theme().is_dark() {
            Appearance::Light
        } else {
            Appearance::Dark
        };
        crate::theme::apply(self.config.appearance, Some(window), cx);
        self.forget_previews(cx);
        self.settings_changed(cx);
    }

    pub fn set_appearance(
        &mut self,
        appearance: fffinder_core::Appearance,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.config.appearance = appearance;
        crate::theme::apply(appearance, Some(window), cx);
        self.forget_previews(cx);
        self.settings_changed(cx);
        cx.notify();
    }

    /// A setting changed in this browser: publish it, for the other browsers
    /// and the settings file.
    pub fn settings_changed(&mut self, cx: &mut Context<Self>) {
        // Split view's second pane has its own view and sidebar.
        if self.split_pane {
            self.published.show_sidebar = self.config.show_sidebar;
        }
        if self.config == self.published {
            return;
        }
        let shared_only = self.split_pane;
        let (before, after) = (&self.published, &self.config);
        self.settings.update(cx, |settings, cx| {
            settings.take_changes(before, after, shared_only, cx)
        });
        self.published.clone_from(&self.config);
    }

    /// Another browser changed a shared setting: show it here too.
    fn adopt_settings(
        &mut self,
        settings: Entity<crate::settings::Settings>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let before = self.config.clone();
        let read_for_results = self.result_reads();
        let shared = settings.read(cx).config();
        self.config.copy_shared_from(shared);
        self.published.copy_shared_from(shared);
        if self.split_pane {
            self.config.show_sidebar = before.show_sidebar;
            self.published.show_sidebar = before.show_sidebar;
        }
        if self.config == before {
            return;
        }
        if self.config.favorites != before.favorites {
            self.favorites = self
                .config
                .favorites
                .iter()
                .map(|path| places::favorite_for(path))
                .collect();
        }
        if self.config.appearance != before.appearance {
            crate::theme::apply(self.config.appearance, Some(window), cx);
            self.forget_previews(cx);
        }
        if self.config.ui_scale != before.ui_scale {
            crate::theme::set_ui_scale(self.config.ui_scale(), cx);
        }
        if self.config.use_nu_environment != before.use_nu_environment {
            self.apply_nu_environment(cx);
        }
        if self.config.sidebar_mode != before.sidebar_mode
            || self.config.expand_to_open_folder != before.expand_to_open_folder
        {
            self.sidebar_mode_changed(cx);
        }
        let shows = |config: &Config, column: ListColumn| {
            config.list_columns.iter().any(|c| c.column == column)
        };
        // Last-opened dates and git statuses are only read while they're shown.
        let new_data = [ListColumn::LastOpened, ListColumn::Git]
            .into_iter()
            .any(|column| shows(&self.config, column) && !shows(&before, column));
        if self.config.show_hidden != before.show_hidden {
            self.show_hidden_changed(cx);
        } else if new_data || self.config.folder_sizes != before.folder_sizes {
            self.load_listing(Vec::new(), true, cx);
            self.reload_children(cx);
            self.reload_folder_stats(cx);
        } else if self.config.folders_first != before.folders_first {
            self.folders_first_changed(cx);
        }
        self.read_more_for_results(read_for_results, cx);
        cx.notify();
    }

    // ----- favorites ------------------------------------------------------------

    pub fn add_favorite(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if !self.config.favorites.contains(&path) {
            self.favorites.push(places::favorite_for(&path));
            self.config.favorites.push(path);
            self.settings_changed(cx);
            cx.notify();
        }
    }

    /// Put the favorite at `from` where the one at `to` is.
    pub(super) fn move_favorite(&mut self, from: &Path, to: &Path, cx: &mut Context<Self>) {
        let favorites = &mut self.config.favorites;
        let (Some(from), Some(to)) = (
            favorites.iter().position(|path| path == from),
            favorites.iter().position(|path| path == to),
        ) else {
            return;
        };
        let moved = favorites.remove(from);
        favorites.insert(to, moved);
        let moved = self.favorites.remove(from);
        self.favorites.insert(to, moved);
        self.settings_changed(cx);
        cx.notify();
    }

    pub fn remove_favorite(&mut self, path: &Path, cx: &mut Context<Self>) {
        self.config.favorites.retain(|p| p != path);
        self.favorites.retain(|p| p.path != path);
        self.settings_changed(cx);
        cx.notify();
    }

    // ----- clipboard, reveal, trash, nushell ------------------------------------

    fn copy_path(&mut self, _: &CopyPath, window: &mut Window, cx: &mut Context<Self>) {
        let paths: Vec<PathBuf> = self
            .selected_entries()
            .into_iter()
            .map(|e| e.path)
            .collect();
        self.copy_path_text(&paths, window, cx);
    }

    /// Put the paths themselves on the clipboard as text, one per line.
    ///
    /// # Arguments
    ///
    /// * `paths` - The items; none does nothing
    /// * `window` - Where to say they were copied
    /// * `cx` - The browser's context
    pub(super) fn copy_path_text(
        &mut self,
        paths: &[PathBuf],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if paths.is_empty() {
            return;
        }
        let count = paths.len();
        let text: Vec<String> = paths.iter().map(|p| p.display().to_string()).collect();
        cx.write_to_clipboard(ClipboardItem::new_string(text.join("\n")));
        window.push_notification(
            if count == 1 {
                "Copied path".to_string()
            } else {
                format!("Copied {count} paths")
            },
            cx,
        );
    }

    fn copy_as_nuon(&mut self, _: &CopyAsNuon, window: &mut Window, cx: &mut Context<Self>) {
        let paths: Vec<PathBuf> = self
            .selected_entries()
            .into_iter()
            .map(|e| e.path)
            .collect();
        if paths.is_empty() {
            return;
        }
        cx.write_to_clipboard(ClipboardItem::new_string(nushell::to_nuon(&paths)));
        window.push_notification("Copied as a Nushell value", cx);
    }

    fn reveal(&mut self, _: &RevealInFileManager, _: &mut Window, cx: &mut Context<Self>) {
        for entry in self.selected_entries() {
            crate::system::reveal(&entry.path, cx);
        }
    }

    fn open_in_nushell(&mut self, _: &OpenInNushell, window: &mut Window, cx: &mut Context<Self>) {
        let dir = match self.primary_entry() {
            Some(e) if e.is_dir => Some(e.path),
            Some(e) => e.parent().map(Path::to_path_buf),
            None => self.current_folder().map(Path::to_path_buf),
        }
        .or_else(dirs::home_dir);
        if let Some(dir) = dir {
            self.open_terminal_at(&dir, window, cx);
        }
    }

    pub fn open_terminal_at(&mut self, dir: &Path, window: &mut Window, cx: &mut Context<Self>) {
        self.open_in_terminal(dir, InTerminal::Nu, window, cx);
    }

    /// Open the chosen terminal in `dir`, running `nu` or another program.
    pub(super) fn open_in_terminal(
        &mut self,
        dir: &Path,
        job: InTerminal,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use gpui_kit::component::notification::NotificationType;
        let nu = cx.global::<AppState>().nu.clone();
        if matches!(job, InTerminal::Nu) && nu.is_none() {
            window.push_notification(
                (
                    NotificationType::Warning,
                    "Nushell (nu) was not found. Set its path in Settings.",
                ),
                cx,
            );
            return;
        }
        let Some(found) = self.terminals.clone() else {
            // Still detecting: finish that, then open.
            let engine = self.engine.clone();
            let dir = dir.to_path_buf();
            self.terminals_task = cx.spawn_in(window, async move |this, cx| {
                let found = cx
                    .background_spawn(async move { terminals::detect(Some(&engine)) })
                    .await;
                this.update_in(cx, |this, window, cx| {
                    this.terminals = Some(found);
                    this.open_in_terminal(&dir, job, window, cx);
                })
                .ok();
            });
            return;
        };
        let setting = self.config.terminal_setting();
        let nu = nu.unwrap_or_else(|| PathBuf::from("nu"));
        let custom = setting
            .command
            .as_deref()
            .filter(|_| setting.app.as_deref() == Some(CUSTOM))
            .and_then(|command| match &job {
                InTerminal::Nu => terminals::custom_plan(command, &nu, dir),
                InTerminal::Command { program, args } => {
                    terminals::custom_plan_command(command, program, args, dir)
                }
            });
        let env_terminal = std::env::var("TERMINAL").ok();
        let (plan, warning) = match custom {
            Some(plan) => (plan, None),
            None => match terminals::resolve(&found, &setting, env_terminal.as_deref()) {
                Some((terminal, warning)) => (
                    match &job {
                        InTerminal::Nu => terminal.plan(&nu, dir),
                        InTerminal::Command { program, args } => {
                            terminal.plan_command(program, args, dir)
                        }
                    },
                    warning,
                ),
                None => {
                    window.push_notification(
                        (
                            NotificationType::Warning,
                            "No terminal was found. Choose a command in Settings.",
                        ),
                        cx,
                    );
                    return;
                }
            },
        };
        if let Some(warning) = warning {
            window.push_notification((NotificationType::Warning, warning), cx);
        }
        let launched = crate::system::launch(plan, cx);
        cx.spawn_in(window, async move |_, cx| {
            if let Err(err) = launched.await {
                cx.update(|window, cx| {
                    window.push_notification(
                        (
                            NotificationType::Error,
                            format!("Could not open a terminal: {err}"),
                        ),
                        cx,
                    )
                })
                .ok();
            }
        })
        .detach();
    }

    /// Look for installed terminals in the background.
    pub fn detect_terminals(&mut self, cx: &mut Context<Self>) {
        if let Some(fixed) = cx.global::<AppState>().terminals.clone() {
            self.terminals = Some(fixed);
            cx.notify();
            return;
        }
        let engine = self.engine.clone();
        self.terminals_task = cx.spawn(async move |this, cx| {
            let found = cx
                .background_spawn(async move { terminals::detect(Some(&engine)) })
                .await;
            this.update(cx, |this, cx| {
                this.terminals = Some(found);
                cx.notify();
            })
            .ok();
        });
    }

    pub fn terminals(&self) -> Option<&[Terminal]> {
        self.terminals.as_deref()
    }

    /// Choose the terminal by id, [`CUSTOM`], or `None` for automatic.
    pub fn set_terminal_app(&mut self, app: Option<String>, cx: &mut Context<Self>) {
        let mut setting = self.config.terminal_setting();
        setting.app = app;
        self.config.set_terminal_setting(setting);
        self.settings_changed(cx);
        cx.notify();
    }

    pub fn set_terminal_command(&mut self, command: String, cx: &mut Context<Self>) {
        let mut setting = self.config.terminal_setting();
        setting.command = (!command.trim().is_empty()).then_some(command);
        self.config.set_terminal_setting(setting);
        self.settings_changed(cx);
        cx.notify();
    }

    /// The terminal setting for this system.
    pub fn terminal_setting(&self) -> TerminalSetting {
        self.config.terminal_setting()
    }

    /// Choose the `nu` to use by its path, or with `None` have it looked
    /// for. Every browser uses what's found at once.
    pub fn set_nu_path(&mut self, path: Option<PathBuf>, cx: &mut Context<Self>) {
        self.config.nu_path = path;
        self.settings_changed(cx);
        look_for_nu(self.config.nu_path.as_deref(), cx);
        // Settings says which `nu` is in use, in every window it's open in.
        cx.refresh_windows();
    }

    /// Another `nu` is in use, or none is any more: read again what was read
    /// with the old one, and take away what can't be.
    fn nu_changed(&mut self, cx: &mut Context<Self>) {
        self.user_actions.clear();
        self.user_actions_error = None;
        self.user_actions_stamp = None;
        self.user_actions_task = Task::ready(());
        self.load_user_actions(cx);
        if self.config.use_nu_environment {
            self.nu_env = None;
            self.ls_colors = None;
            self.nu_env_loading = false;
            self.nu_env_task = Task::ready(());
            self.load_nu_env(cx);
        }
        // Scripts and structured files are previewed and explored with `nu`.
        // A preview still being read with the old one would be kept as that
        // one made it, so it's dropped too.
        self.explore = None;
        self.forget_previews(cx);
        // A filter runs again, as if it had just been typed.
        self.filter_keep = None;
        self.filter_source = None;
        self.filter_error = None;
        self.filtering = false;
        self.filter_task = Task::ready(());
        self.rebuild_rows(cx);
    }

    pub(super) fn toggle_nu_panel(
        &mut self,
        _: &ToggleNuPanel,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.nu_open = !self.nu_open;
        if self.nu_open {
            self.nu_input.update(cx, |s, cx| s.focus(window, cx));
        } else {
            self.focus_files(window, cx);
        }
        cx.notify();
    }

    /// Read actions.nu (writing the starters first if it's missing).
    pub fn load_user_actions(&mut self, cx: &mut Context<Self>) {
        let Some(nu) = cx.global::<AppState>().nu.clone() else {
            return;
        };
        let path = crate::user_actions::actions_path();
        self.user_actions_task = cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    crate::user_actions::ensure_starters(&path).map_err(|e| e.to_string())?;
                    let stamp = crate::user_actions::modified(&path);
                    crate::user_actions::discover(&nu, &path).map(|found| (found, stamp))
                })
                .await;
            this.update(cx, |this, cx| {
                match result {
                    Ok((found, stamp)) => {
                        this.user_actions = found;
                        this.user_actions_error = None;
                        this.user_actions_stamp = stamp;
                    }
                    Err(err) => {
                        this.user_actions_error = Some(err);
                        this.user_actions_stamp =
                            crate::user_actions::modified(&crate::user_actions::actions_path());
                    }
                }
                cx.notify();
            })
            .ok();
        });
    }

    pub fn user_actions(&self) -> &[crate::user_actions::UserAction] {
        &self.user_actions
    }

    pub fn user_actions_error(&self) -> Option<&str> {
        self.user_actions_error.as_deref()
    }

    /// Run an action with the selection (or everything shown) as `$in`; its
    /// result shows in the Nushell panel.
    pub fn run_user_action(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(action) = self.user_actions.get(ix).cloned() else {
            return;
        };
        let text = crate::user_actions::invocation(&crate::user_actions::actions_path(), &action);
        self.open_nu_with(&text, window, cx);
    }

    /// Open actions.nu to edit it, in the user's editor when that's on.
    pub fn edit_user_actions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let path = crate::user_actions::actions_path();
        let _ = crate::user_actions::ensure_starters(&path);
        self.open_in_editor(vec![path], window, cx);
    }

    /// Open the pipeline panel with `pipeline` filled in and run it.
    pub fn open_nu_with(&mut self, pipeline: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.nu_open = true;
        let pipeline = pipeline.to_string();
        self.nu_input
            .update(cx, |s, cx| s.set_value(pipeline, window, cx));
        self.run_nu_pipeline(window, cx);
    }

    /// Empty the pipeline and drop its result (or stop waiting for one), so
    /// the panel shows its examples again.
    pub fn clear_nu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.nu_task = Task::ready(());
        self.nu_running = false;
        self.nu_result = None;
        self.nu_input.update(cx, |s, cx| {
            s.set_value("", window, cx);
            s.focus(window, cx);
        });
        cx.notify();
    }

    /// The pipeline in the Nushell panel's field.
    pub fn nu_pipeline(&self, cx: &App) -> String {
        self.nu_input.read(cx).value().to_string()
    }

    pub fn nu_busy(&self) -> bool {
        self.nu_running
    }

    pub fn set_sidebar_visible(&mut self, visible: bool, cx: &mut Context<Self>) {
        self.config.show_sidebar = visible;
        cx.notify();
    }

    pub fn run_nu_pipeline(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let pipeline = self.nu_input.read(cx).value().trim().to_string();
        if pipeline.is_empty() {
            return;
        }
        let Some(nu) = cx.global::<AppState>().nu.clone() else {
            self.nu_result = Some(NuRun {
                output: nushell::NuOutput::Empty,
                error: Some(
                    "Nushell (nu) was not found on PATH. Set its location in Settings.".into(),
                ),
                elapsed: Duration::ZERO,
            });
            cx.notify();
            return;
        };
        // The selection, or everything shown when nothing is selected.
        let mut input = self.selected_entries();
        if input.is_empty() {
            input = self.listed_entries();
        }
        let cwd = self
            .current_folder()
            .map(Path::to_path_buf)
            .or_else(dirs::home_dir)
            .unwrap_or_else(|| PathBuf::from("."));
        self.nu_running = true;
        cx.notify();
        self.nu_task = cx.spawn(async move |this, cx| {
            let run = cx
                .background_spawn(
                    async move { nushell::run_pipeline(&nu, &pipeline, &input, &cwd) },
                )
                .await;
            this.update(cx, |this, cx| {
                this.nu_running = false;
                this.nu_result = Some(run);
                cx.notify();
            })
            .ok();
        });
    }

    fn new_folder(&mut self, _: &NewFolder, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dir) = self.current_folder().map(Path::to_path_buf) else {
            return;
        };
        if let Some(path) = self.make_untitled_folder(&dir, window, cx) {
            self.end_search(window, cx);
            self.add_and_rename(path, window, cx);
        }
    }

    /// Make "untitled folder" (or "untitled folder 2", and so on) in `dir`,
    /// for Undo to take away again.
    ///
    /// # Arguments
    ///
    /// * `dir` - The folder to make it in
    /// * `window` - Where to say why it couldn't be made
    /// * `cx` - The browser's context
    ///
    /// # Returns
    ///
    /// The new folder, or `None` when it wasn't made
    pub(super) fn make_untitled_folder(
        &mut self,
        dir: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<PathBuf> {
        if self.wait_for_undo(window, cx) {
            return None;
        }
        let mut name = "untitled folder".to_string();
        let mut n = 2;
        // `symlink_metadata`, not `exists`, so a broken link counts as taken.
        while dir.join(&name).symlink_metadata().is_ok() {
            name = format!("untitled folder {n}");
            n += 1;
        }
        let path = dir.join(&name);
        match std::fs::create_dir(&path) {
            Ok(()) => {
                crate::undo::record(
                    "New Folder",
                    crate::undo::Change::Created(vec![path.clone()]),
                    cx,
                );
                Some(path)
            }
            Err(err) => {
                window.push_notification(
                    (
                        gpui_kit::component::notification::NotificationType::Error,
                        format!("Could not create a folder: {err}"),
                    ),
                    cx,
                );
                None
            }
        }
    }

    fn rename(&mut self, _: &Rename, window: &mut Window, cx: &mut Context<Self>) {
        let selected = self.selected_entries();
        if selected.len() > 1 {
            self.open_batch_rename(selected, window, cx);
        } else if let Some(entry) = self.primary_entry() {
            self.begin_rename(entry.path, window, cx);
        }
    }

    // ----- columns ----------------------------------------------------------------

    /// Column 0 mirrors the current folder's rows.
    fn sync_root_column(&mut self) {
        let Some(dir) = self.current_folder().map(Path::to_path_buf) else {
            return;
        };
        let entries: Vec<FileEntry> = self.rows.iter().map(|r| r.entry.clone()).collect();
        match self.columns.first_mut() {
            Some(first) if first.dir == dir => {
                let selected_path = first
                    .selected
                    .and_then(|ix| first.entries.get(ix))
                    .map(|e| e.path.clone());
                let was_selected = selected_path.is_some();
                first.selected =
                    selected_path.and_then(|p| entries.iter().position(|e| e.path == p));
                first.entries = entries;
                // The columns after this one show what's in its selected
                // item, and go with it when it's no longer listed. A filter
                // that's still running hasn't said what it keeps of these
                // rows: until it does they're cut by what it kept of the
                // last ones, and the item may be missing only for now.
                if was_selected && first.selected.is_none() && !self.filtering {
                    self.columns.truncate(1);
                    self.active_column = 0;
                }
            }
            _ => {
                self.columns = vec![ColumnPane {
                    dir,
                    entries,
                    selected: None,
                    scroll: UniformListScrollHandle::new(),
                    width: self.config.column_view_width(),
                    stamp: None,
                }];
                self.active_column = 0;
            }
        }
    }

    pub fn column_selection(&self) -> Option<FileEntry> {
        let col = self.columns.get(self.active_column)?;
        col.selected.and_then(|ix| col.entries.get(ix)).cloned()
    }

    /// Let go of the item selected in the column in use. The columns after
    /// it showed what was in the item, and close. The first column's item
    /// is the one the other views show selected, so they let go of it too.
    fn deselect_in_column(&mut self) {
        let col = self.active_column;
        if let Some(pane) = self.columns.get_mut(col) {
            pane.selected = None;
            self.columns.truncate(col + 1);
        }
        if col == 0 {
            self.selection.clear();
        }
    }

    /// Select `ix` in column `col`; folders open a new column to the right.
    pub fn select_in_column(
        &mut self,
        col: usize,
        ix: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus_files(window, cx);
        if self.select_in_column_quiet(col, ix, cx) && col == 0 {
            self.selection.select_only(ix);
        }
    }

    /// [`Self::select_in_column`] for an item the window selects by itself,
    /// as it does the one just renamed. The keyboard stays where it is,
    /// which may be in a name being edited or in Quick Look, and so does the
    /// selection the other views show, which can hold more than one item.
    ///
    /// # Returns
    ///
    /// Whether the column has such an item
    fn select_in_column_quiet(&mut self, col: usize, ix: usize, cx: &mut Context<Self>) -> bool {
        let Some(pane) = self.columns.get_mut(col) else {
            return false;
        };
        let Some(entry) = pane.entries.get(ix).cloned() else {
            return false;
        };
        pane.selected = Some(ix);
        pane.scroll.scroll_to_item(ix, ScrollStrategy::Nearest);
        self.active_column = col;
        self.columns.truncate(col + 1);
        if entry.is_navigable() {
            let width = self.config.column_view_width();
            self.columns.push(ColumnPane {
                dir: entry.path.clone(),
                entries: Vec::new(),
                selected: None,
                scroll: UniformListScrollHandle::new(),
                width,
                stamp: None,
            });
            self.load_column(col + 1, entry.path.clone(), None, cx);
        } else {
            self.ensure_preview(&entry, cx);
        }
        let columns = self.columns.len();
        self.columns_scroll
            .scroll_to_item(columns.saturating_sub(1));
        cx.notify();
        true
    }

    /// Row `ix` was selected by the window itself, as the item just renamed
    /// or pasted is, and the folder Back came from. In the column view it's
    /// selected in the first column too, which lists the rows, unless it
    /// already is. Only while that column is the one in use: selecting there
    /// closes the columns after it.
    fn select_row_in_columns(&mut self, ix: usize, cx: &mut Context<Self>) {
        let first_in_use = self.effective_view() == ViewMode::Columns && self.active_column == 0;
        let first = self.columns.first();
        if first_in_use && first.is_some_and(|pane| pane.selected != Some(ix)) {
            self.select_in_column_quiet(0, ix, cx);
        }
    }

    /// An item was renamed from `was` to `now`. A column after the first
    /// that lists its folder would show the old name until the folder is
    /// next looked at for changes, so it's read again at once, and the item
    /// stays selected there if it was, unless something else has been
    /// selected by then. The first column follows the rows.
    fn renamed_in_columns(&mut self, was: &Path, now: PathBuf, cx: &mut Context<Self>) {
        let Some(dir) = was.parent() else {
            return;
        };
        let mut panes = self.columns.iter().enumerate().skip(1);
        if let Some((col, pane)) = panes.find(|(_, pane)| pane.dir == dir) {
            let selected = pane.selected.and_then(|ix| pane.entries.get(ix));
            let select = selected.is_some_and(|entry| entry.path == was);
            self.load_column_unless(col, dir.to_path_buf(), select.then_some(now), true, cx);
        }
    }

    /// Read the folder at `dir` for column `col`, and select the item at
    /// `select` there when it's listed. An item that was selected stays
    /// selected wherever it's listed now: items may have come or gone before
    /// it since, and the sort may have changed.
    fn load_column(
        &mut self,
        col: usize,
        dir: PathBuf,
        select: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        self.load_column_unless(col, dir, select, false, cx);
    }

    /// [`Self::load_column`]. With `gives_way`, as for an item just renamed
    /// (see [`Self::load_listing_renamed`]), the item at `select` is left
    /// unselected when another item has been selected in the column in the
    /// meantime, or a column before it has become the one in use.
    fn load_column_unless(
        &mut self,
        col: usize,
        dir: PathBuf,
        select: Option<PathBuf>,
        gives_way: bool,
        cx: &mut Context<Self>,
    ) {
        let show_hidden = self.config.show_hidden;
        let sort = self.config.sort;
        let folders_first = self.config.folders_first;
        cx.spawn(async move |this, cx| {
            let (entries, stamp) = cx
                .background_spawn({
                    let dir = dir.clone();
                    async move {
                        // Stamped first, as for the window's listing.
                        let stamp = dir_stamp(&dir);
                        let mut entries = listing::list_dir(&dir, show_hidden).unwrap_or_default();
                        listing::sort_entries(&mut entries, sort, folders_first);
                        (entries, stamp)
                    }
                })
                .await;
            this.update(cx, |this, cx| {
                if let Some(pane) = this.columns.get_mut(col)
                    && pane.dir == dir
                {
                    // What's selected as of now: it may have changed while
                    // the folder was read.
                    let selected_path = pane
                        .selected
                        .and_then(|ix| pane.entries.get(ix))
                        .map(|entry| entry.path.clone());
                    let position =
                        |path: &PathBuf| entries.iter().position(|entry| entry.path == *path);
                    let kept = selected_path.as_ref().and_then(position);
                    let wanted = select.as_ref().and_then(position);
                    let wanted = if gives_way {
                        // Not when another item is selected here by now,
                        // nor when a column before this one has become
                        // the one in use, which selecting here would
                        // undo. A column after it shows what was in the
                        // item under its old name, and is opened again
                        // for the new one.
                        wanted.filter(|_| kept.is_none() && this.active_column >= col)
                    } else {
                        wanted.filter(|ix| kept != Some(*ix))
                    };
                    pane.selected = kept;
                    pane.entries = entries;
                    pane.stamp = stamp;
                    if let Some(ix) = wanted {
                        this.select_in_column_quiet(col, ix, cx);
                    } else if selected_path.is_some() && kept.is_none() {
                        // The columns after this one showed what was in the
                        // selected item, which is no longer listed.
                        this.columns.truncate(col + 1);
                        this.active_column = this.active_column.min(col);
                    }
                    // The item that's previewed is the active pane's, and
                    // its preview is read again if it came back changed. A
                    // pane that fills in for a folder just selected is never
                    // the active one, and asking then would read a preview
                    // of that folder, which the column view doesn't show.
                    if col == this.active_column {
                        this.selection_changed(cx);
                    }
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn move_in_columns(
        &mut self,
        dx: isize,
        dy: isize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let col = self.active_column;
        let Some(pane) = self.columns.get(col) else {
            return;
        };
        if dy != 0 {
            let len = pane.entries.len();
            if len == 0 {
                return;
            }
            let next = match pane.selected {
                Some(cur) => (cur as isize + dy).clamp(0, len as isize - 1) as usize,
                None if dy < 0 => len - 1,
                None => 0,
            };
            self.select_in_column(col, next, window, cx);
        } else if dx > 0 {
            if let Some(next) = self.columns.get(col + 1)
                && !next.entries.is_empty()
            {
                self.select_in_column(col + 1, 0, window, cx);
            }
        } else if dx < 0 && col > 0 {
            self.active_column = col - 1;
            self.columns.truncate(col + 1);
            if let Some(next) = self.columns.get_mut(col) {
                next.selected = None;
            }
            cx.notify();
        }
    }
}

/// How long the rows of the place the window left stay on screen while the
/// place it went to is read. A folder on a local disk answers well within
/// it, and placeholders that showed for less would only flicker.
const LEFT_BEHIND_STAY: Duration = Duration::from_millis(150);

/// How often a window asks the indexes to report their changes after they
/// are finished, 400 ms apart: for half a minute.
const FOLLOW_TRIES: usize = 75;

/// Have the indexes report their changes once fff-search watches their
/// folders, which it starts a moment after an index is finished. From then
/// on an index can say when a file comes or goes, which is what keeps
/// results and Recents current, so it's asked to until it does. An index
/// that never comes to watch is given up on.
async fn follow_once_watched(engine: Arc<Engine>, cx: &AsyncApp) {
    for _ in 0..FOLLOW_TRIES {
        let followed = cx
            .background_spawn({
                let engine = engine.clone();
                async move { engine.follow_changes() }
            })
            .await;
        if followed {
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(400))
            .await;
    }
}

/// Read Recents from the index once it's ready, and have the index report
/// its changes from here on, which is how Recents hears of the next ones.
fn read_recents(engine: &Engine) -> Vec<FileEntry> {
    engine.wait_ready(Duration::from_secs(60));
    engine.follow_changes();
    engine.recents(500)
}

/// Content search: one row per matching file, showing the first matching line,
/// and that line by file, for the file's preview to open at.
/// It ends early, with part of the rows, once `abort` is set.
fn content_search(
    engine: &Engine,
    query: &str,
    scope: Option<PathBuf>,
    limit: usize,
    abort: &Arc<AtomicBool>,
) -> (Vec<Row>, HashMap<PathBuf, ContentHit>, SearchStats) {
    let request = GrepRequest {
        patterns: vec![query.to_string()],
        scope,
        // The engine counts its limit in matching lines, and a row shows
        // only a file's first one. With one line kept for a file, the limit
        // counts files. One file more than fits is asked for, to learn
        // whether any was left out.
        limit: limit + 1,
        per_file: 1,
        trim: true,
        ..Default::default()
    };
    let response = engine.grep_cancellable(&request, Some(abort));
    let mut seen = HashSet::new();
    let mut rows = Vec::new();
    let mut lines = HashMap::new();
    // Two things tell that files were left out, and each misses a case. The
    // engine says so when it stopped with files unsearched, which it didn't
    // if the file too many was the last one there is. And that file doesn't
    // show as one too many when another that was found makes no row, having
    // gone since it was looked inside.
    let mut truncated = response.more;
    for hit in response.hits {
        if !seen.insert(hit.path.clone()) {
            continue;
        }
        if let Some(entry) = FileEntry::from_path(&hit.path) {
            if rows.len() >= limit {
                truncated = true;
                break;
            }
            let (line, text) = (hit.line, hit.text.trim().to_string());
            rows.push(Row::new(entry, Vec::new(), Some(format!("{line}: {text}"))));
            lines.insert(hit.path, ContentHit { line, text });
        }
    }
    let stats = SearchStats {
        elapsed: response.elapsed,
        truncated,
        // A contents search lists the files it comes to first.
        sort_chooses: false,
        indexing: response.indexing,
        stopped: response.stopped,
    };
    (rows, lines, stats)
}

impl Render for Finder {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.rename_frame_started();
        self.check_filter_field(window, cx);
        let (background, foreground, font) = {
            let theme = cx.theme();
            (
                theme.background,
                theme.foreground,
                theme.font_family.clone(),
            )
        };
        let show_sidebar = self.config.show_sidebar;
        div()
            .id("finder")
            .key_context(FINDER)
            .track_focus(&self.focus)
            .size_full()
            .bg(background)
            .text_color(foreground)
            .text_size(ui(13.))
            .font_family(font)
            // Open, Quick Look and Select All are bound to keys only inside the
            // file views, but menus can send them from anywhere in the window.
            .on_action(cx.listener(Self::open_selected))
            .on_action(cx.listener(Self::quick_look))
            .on_action(cx.listener(Self::quick_look_explore))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::go_back))
            .on_action(cx.listener(Self::go_forward))
            .on_action(cx.listener(Self::go_up))
            .on_action(cx.listener(Self::go_home))
            .on_action(cx.listener(Self::go_recents))
            .on_action(cx.listener(Self::go_trash))
            .on_action(cx.listener(Self::get_info))
            .on_action(cx.listener(Self::toggle_folders_first))
            .on_action(cx.listener(Self::toggle_groups))
            .on_action(cx.listener(Self::connect_to_server))
            .on_action(cx.listener(Self::new_file))
            .on_action(cx.listener(Self::duplicate))
            .on_action(cx.listener(Self::make_alias))
            .on_action(cx.listener(Self::make_symlink))
            .on_action(cx.listener(Self::compress))
            .on_action(cx.listener(Self::extract))
            .on_action(cx.listener(Self::undo_file_operation))
            .on_action(cx.listener(Self::redo_file_operation))
            .on_action(cx.listener(Self::next_pdf_page))
            .on_action(cx.listener(Self::previous_pdf_page))
            .on_action(cx.listener(Self::preview_bigger))
            .on_action(cx.listener(Self::preview_smaller))
            .on_action(cx.listener(Self::preview_reset))
            .on_action(cx.listener(Self::put_back))
            .on_action(cx.listener(Self::delete_immediately))
            .on_action(cx.listener(Self::empty_trash))
            .on_action(cx.listener(Self::focus_search))
            .on_action(cx.listener(Self::refresh))
            .on_action(cx.listener(Self::toggle_hidden))
            .on_action(cx.listener(Self::toggle_sidebar))
            .on_action(cx.listener(|this, _: &SidebarAsList, _, cx| {
                this.set_sidebar_mode(SidebarMode::List, cx)
            }))
            .on_action(cx.listener(|this, _: &SidebarAsTree, _, cx| {
                this.set_sidebar_mode(SidebarMode::Tree, cx)
            }))
            .on_action(cx.listener(Self::toggle_preview_pane))
            .on_action(cx.listener(Self::toggle_appearance))
            .on_action(cx.listener(Self::copy_path))
            .on_action(cx.listener(Self::cut_files))
            .on_action(cx.listener(Self::copy_files))
            .on_action(cx.listener(Self::paste_files))
            .on_action(cx.listener(Self::move_items_here))
            .on_action(cx.listener(Self::copy_as_nuon))
            .on_action(cx.listener(Self::reveal))
            .on_action(cx.listener(Self::show_in_enclosing_folder))
            .on_action(cx.listener(Self::open_in_nushell))
            .on_action(cx.listener(Self::toggle_nu_panel))
            .on_action(cx.listener(Self::new_folder))
            .on_action(cx.listener(Self::rename))
            .on_action(cx.listener(Self::move_to_trash))
            .on_action(cx.listener(Self::rescan))
            .on_action(cx.listener(Self::choose))
            .on_action(cx.listener(Self::show_settings))
            .on_action(cx.listener(Self::go_to_folder))
            .on_action(cx.listener(Self::search_help))
            .on_action(cx.listener(Self::toggle_filter))
            .on_action(cx.listener(Self::save_search))
            .on_action(cx.listener(|this, _: &OpenInEditor, window, cx| {
                let paths = this
                    .selected_entries()
                    .into_iter()
                    .map(|e| e.path)
                    .collect();
                this.open_in_editor(paths, window, cx);
            }))
            .on_action(
                cx.listener(|this, _: &CloseWindow, window, cx| {
                    this.close_tab_or_window(window, cx)
                }),
            )
            .on_action(cx.listener(Self::new_tab))
            .on_action(cx.listener(Self::show_next_tab))
            .on_action(cx.listener(Self::show_previous_tab))
            .on_action(cx.listener(Self::move_tab_to_new_window))
            .on_action(cx.listener(Self::toggle_split_view))
            .on_action(cx.listener(Self::copy_to_other_pane))
            .on_action(cx.listener(Self::move_to_other_pane))
            .on_action(
                cx.listener(|this, _: &ViewIcons, _, cx| this.set_view_mode(ViewMode::Icons, cx)),
            )
            .on_action(
                cx.listener(|this, _: &ViewList, _, cx| this.set_view_mode(ViewMode::List, cx)),
            )
            .on_action(
                cx.listener(|this, _: &ViewColumns, _, cx| {
                    this.set_view_mode(ViewMode::Columns, cx)
                }),
            )
            .on_action(
                cx.listener(|this, _: &ViewGallery, _, cx| {
                    this.set_view_mode(ViewMode::Gallery, cx)
                }),
            )
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Back),
                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                    this.go_back(&GoBack, window, cx)
                }),
            )
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Forward),
                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                    this.go_forward(&GoForward, window, cx)
                }),
            )
            .on_any_mouse_down(cx.listener(Self::keyboard_stays))
            // Watched from here so a drag goes on wherever the mouse wanders.
            .on_drag_move(
                cx.listener(|this, event: &DragMoveEvent<list::ResizeDrag>, _, cx| {
                    let edge = event.drag(cx).0;
                    this.resize_edge(edge, event.event.position.x, cx);
                }),
            )
            .relative()
            // First, so that it hears of a press before anything in the
            // browser can keep the press to itself.
            .child(self.press_capture(cx))
            .child(
                h_flex()
                    .size_full()
                    .items_start()
                    .when(show_sidebar, |this| {
                        this.child(self.render_sidebar(window, cx))
                    })
                    .child(
                        v_flex()
                            .flex_1()
                            .h_full()
                            .min_w_0()
                            .child(self.render_toolbar(window, cx))
                            .children(self.render_tab_bar(cx))
                            .when(self.in_trash(), |this| {
                                this.child(self.render_trash_bar(cx))
                            })
                            .when(self.is_searching(), |this| {
                                this.child(self.render_scope_bar(window, cx))
                            })
                            .when(self.filter_bar_open(), |this| {
                                this.child(self.render_filter_bar(cx))
                            })
                            .child(self.render_content(window, cx))
                            .when(self.nu_open, |this| {
                                this.child(self.render_nu_panel(window, cx))
                            })
                            .when(self.transfers_running(), |this| {
                                this.child(self.render_transfers(cx))
                            })
                            .child(self.render_path_bar(window, cx))
                            .child(self.render_status_bar(window, cx)),
                    ),
            )
            .when(show_sidebar, |this| {
                this.child(self.sidebar_handle(window, cx).test_support())
            })
            .when(self.marquee.is_some(), |this| {
                this.child(self.marquee_capture(cx))
            })
            .when(self.resizing.is_some(), |this| {
                this.child(self.resize_capture(cx))
            })
    }
}

impl Finder {
    /// The file area: key context for arrows/Space/Return, plus the active view.
    fn render_content(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = self.effective_view();
        let body = if let Some(err) = self.listing_error.clone().filter(|_| !self.is_searching()) {
            let title = match self.history.current() {
                Location::Trash => "Can’t show the Trash",
                _ => "Can’t open this folder",
            };
            self.render_message(title, &err.message, cx)
                .when(err.needs_access, |this| {
                    this.child(
                        gpui_kit::component::button::Button::new("trash-disk-access")
                            .mt(ui(10.))
                            .label("Open System Settings")
                            .on_click(|_, _, cx| {
                                crate::system::open_url(crate::disk_access::SETTINGS_URL, cx)
                            }),
                    )
                })
                .into_any_element()
        } else if self.shows_nothing()
            && !self.loading
            && !self.awaits_first_results()
            // A filter that is still running may keep some of the items it
            // was given, so placeholders show until it ends. One that was
            // given none has none to keep.
            && !(self.filtering && self.unfiltered_len > 0)
        {
            let stats = self.search_stats.as_ref();
            let scope_folder = self
                .searched_folder()
                .map(|folder| fffinder_core::entry::display_name(&folder));
            let message = empty_message(&EmptyInput {
                location: self.history.current(),
                searching: self.is_searching(),
                contents: self.search_contents,
                scope_folder: scope_folder.as_deref(),
                kind: self.config.kind_filter,
                indexed: self.indexing_progress(),
                partial: stats.is_some_and(|s| s.indexing),
                looking: self.searching && self.search_contents,
                // With rows a filter hides, the search did find something.
                stopped: stats.is_some_and(|s| s.stopped) && self.results.is_empty(),
                capped: stats.is_some_and(|s| s.truncated),
                filtered: !self.filter.is_empty() && self.filter_error.is_none(),
                unfiltered: self.unfiltered_len,
            });
            let buttons: Vec<_> = message
                .actions
                .iter()
                .map(|&action| self.empty_action_button(action, cx))
                .collect();
            self.render_message(&message.title, &message.detail, cx)
                .when(!buttons.is_empty(), |this| {
                    this.child(
                        h_flex()
                            // A second line in a narrow pane keeps both
                            // buttons in view.
                            .flex_wrap()
                            .justify_center()
                            .max_w_full()
                            .gap(ui(8.))
                            .mt(ui(10.))
                            // The buttons aren't empty space: a right-click
                            // on one opens no menu.
                            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                            .children(buttons),
                    )
                })
                // With nothing listed, the rest of the file area is empty
                // space.
                .context_menu({
                    let view = cx.entity();
                    move |menu, window, cx| menus::background_menu(&view, menu, window, cx)
                })
                .into_any_element()
        } else if view == ViewMode::Columns {
            self.render_columns(window, cx).into_any_element()
        } else if self.shows_nothing() {
            self.render_skeleton(view, cx).into_any_element()
        } else {
            match view {
                ViewMode::Icons => self.render_icons(window, cx).into_any_element(),
                ViewMode::List => self.render_list(window, cx).into_any_element(),
                ViewMode::Gallery => self.render_gallery(window, cx).into_any_element(),
                ViewMode::Columns => unreachable!(),
            }
        };
        let entity = cx.entity();
        div()
            .id("content")
            .test_support()
            // While a name is being edited, the file views' keys are its text.
            .key_context(if self.renaming.is_some() {
                FILES_RENAMING
            } else if self.has_split_view(cx) {
                FILES
            } else {
                FILES_ONE_PANE
            })
            .track_focus(&self.files_focus)
            .flex_1()
            .min_h_0()
            .w_full()
            .relative()
            // Rows the window left behind only show. A press on one, on a
            // group's header among them, or beside them goes no further: it
            // selects and opens nothing, starts no drag and no box, and
            // opens no menu. The mouse's Back and Forward buttons aren't
            // presses on the rows, and go on to the window.
            .capture_any_mouse_down(cx.listener(|this, event: &MouseDownEvent, _, cx| {
                let navigates = matches!(event.button, MouseButton::Navigate(_));
                if this.rows_left_behind() && !navigates {
                    cx.stop_propagation();
                }
            }))
            // An item marks the right press that opens its menu, and the
            // empty-space menu stays closed for a press with that mark. A
            // mark left by an earlier press says nothing of this one, which
            // may be on empty space at the same point: the item was opened
            // or removed since, or the list has moved under the pointer.
            .capture_any_mouse_down(cx.listener(|this, event: &MouseDownEvent, _, _| {
                if event.button == MouseButton::Right {
                    this.item_menu_at = None;
                }
            }))
            // A double-click on a button under the message presses it once.
            // Its second press is no click on what has come to where the
            // button was. On an item or in empty space the views would leave
            // it alone themselves, but not on the next button or on a
            // group's header, so it is stopped here, whatever it lands on.
            // Only that press is stopped, and the views count it as one
            // they left alone: the press after it is a click again, or a
            // double-click on what has come under the mouse would open
            // nothing until the mouse rested or moved.
            .capture_any_mouse_down(cx.listener(|this, event: &MouseDownEvent, _, cx| {
                if event.button != MouseButton::Left || !this.message_button_clicked {
                    return;
                }
                this.message_button_clicked = false;
                if event.click_count >= 2 {
                    this.presses.left_alone();
                    cx.stop_propagation();
                }
            }))
            .on_action(cx.listener(Self::escape))
            .on_action(cx.listener(|this, _: &MoveUp, window, cx| {
                this.move_selection(0, -1, false, window, cx)
            }))
            .on_action(cx.listener(|this, _: &MoveDown, window, cx| {
                this.move_selection(0, 1, false, window, cx)
            }))
            .on_action(cx.listener(|this, _: &MoveLeft, window, cx| {
                this.move_selection(-1, 0, false, window, cx)
            }))
            .on_action(cx.listener(|this, _: &MoveRight, window, cx| {
                this.move_selection(1, 0, false, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ExtendUp, window, cx| {
                this.move_selection(0, -1, true, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ExtendDown, window, cx| {
                this.move_selection(0, 1, true, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ExtendLeft, window, cx| {
                this.move_selection(-1, 0, true, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ExtendRight, window, cx| {
                this.move_selection(1, 0, true, window, cx)
            }))
            .on_action(cx.listener(|this, _: &MoveHome, window, cx| {
                this.move_to_end(false, false, window, cx)
            }))
            .on_action(cx.listener(|this, _: &MoveEnd, window, cx| {
                this.move_to_end(true, false, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ExtendHome, window, cx| {
                this.move_to_end(false, true, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ExtendEnd, window, cx| {
                this.move_to_end(true, true, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ExtendPageUp, window, cx| {
                this.move_by_page(-1, true, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ExtendPageDown, window, cx| {
                this.move_by_page(1, true, window, cx)
            }))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let keys = &event.keystroke;
                let m = keys.modifiers;
                if m.control || m.platform || m.alt || m.function || this.renaming.is_some() {
                    return;
                }
                if let Some(text) = keys.key_char.as_deref()
                    && !text.is_empty()
                    && !text.chars().any(char::is_control)
                    && (text != " " || !this.type_select.is_empty())
                {
                    this.type_to_select(text, window, cx);
                    cx.stop_propagation();
                }
            }))
            // Files from other apps are copied into the folder; with no
            // folder showing, a dropped folder opens instead.
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                if let Some(dest) = this.drop_folder() {
                    this.drop_files(paths.paths().to_vec(), dest, false, window, cx);
                } else if let Some(path) = paths.paths().first() {
                    if path.is_dir() {
                        this.navigate(Location::Folder(path.clone()), window, cx);
                    } else {
                        this.reveal_in_place(&path.clone(), window, cx);
                    }
                }
            }))
            .on_drop(
                cx.listener(|this, files: &views::DraggedFiles, window, cx| {
                    if let Some(dest) = this.drop_folder() {
                        this.drop_files(files.0.clone(), dest, true, window, cx);
                    }
                }),
            )
            .on_prepaint(move |bounds, _, cx| {
                entity.update(cx, |this, _| this.content_height = bounds.size.height);
            })
            .map(|this| match self.render_preview_pane(cx) {
                Some(pane) => this.child(
                    h_flex()
                        .size_full()
                        .child(div().flex_1().min_w_0().h_full().child(body))
                        .child(pane),
                ),
                None => this.child(body),
            })
    }

    /// The folder that files dropped on the view go into: the one shown,
    /// when it isn't search results.
    fn drop_folder(&self) -> Option<PathBuf> {
        self.current_folder()
            .filter(|_| !self.is_searching())
            .map(Path::to_path_buf)
    }

    fn render_message(&self, title: &str, detail: &str, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        v_flex()
            .size_full()
            // Clear of the edges of a pane narrower than the text, where
            // the title takes more than one line too.
            .px(ui(12.))
            .items_center()
            .justify_center()
            .gap_1()
            .child(
                div()
                    .id("message-title")
                    .aria_label(SharedString::from(title.to_string()))
                    .text_center()
                    .text_size(ui(17.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.muted_foreground)
                    .child(title.to_string())
                    .test_support(),
            )
            .child(
                div()
                    .id("message-detail")
                    .aria_label(SharedString::from(detail.to_string()))
                    .max_w(ui(420.))
                    .text_center()
                    .text_size(ui(12.))
                    .text_color(theme.muted_foreground)
                    .child(detail.to_string())
                    .test_support(),
            )
    }

    /// A button under the file area's message, for one way out of it.
    fn empty_action_button(
        &self,
        action: EmptyAction,
        cx: &Context<Self>,
    ) -> gpui_kit::component::button::Button {
        let (id, label) = match action {
            EmptyAction::RemoveFilter => ("empty-remove-filter", "Remove Filter"),
            EmptyAction::SearchComputer => ("empty-widen-scope", "Search This Computer"),
            EmptyAction::AnyKind => ("empty-any-kind", "Search Any Kind"),
        };
        gpui_kit::component::button::Button::new(id)
            .small()
            // In a pane narrower than its label, the label is cut short.
            .max_w_full()
            .label(label)
            // In the file area Return and Space are the files' keys, Open
            // and Quick Look, so they wouldn't press a button that had the
            // keyboard. Tab passes it by.
            .tab_stop(false)
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.run_empty_action(action, window, cx)
            }))
    }

    /// Do what a button under the file area's message offers.
    fn run_empty_action(
        &mut self,
        action: EmptyAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.message_button_clicked = true;
        match action {
            EmptyAction::RemoveFilter => {
                // Which gives the files the keyboard, as the filter bar's
                // own button does.
                self.close_filter(window, cx);
                return;
            }
            EmptyAction::SearchComputer => self.set_scope(SearchScope::Computer, cx),
            EmptyAction::AnyKind => self.set_kind(KindFilter::Any, cx),
        }
        // The other two do what a click in the scope bar does, and like it
        // they leave the keyboard where it is, so the search field goes on
        // taking letters. The files get it where the scope bar gives it to
        // them, and when it is on the button itself: the button goes once
        // the search finds something.
        if self.files_focus.contains_focused(window, cx)
            || self.focus.is_focused(window)
            || !self.focus.contains_focused(window, cx)
        {
            self.focus_files(window, cx);
        }
    }
}

/// A way out of an empty file area, offered as a button under its message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EmptyAction {
    /// Take the Nushell filter off.
    RemoveFilter,
    /// Search every search location instead of one folder.
    SearchComputer,
    /// Search for items of any kind instead of one.
    AnyKind,
}

/// What the file area says when it has nothing to list.
struct EmptyMessage {
    title: String,
    /// The line under the title.
    detail: String,
    /// The buttons under both.
    actions: Vec<EmptyAction>,
}

/// What decides the message of an empty file area.
struct EmptyInput<'a> {
    /// Where the window is.
    location: &'a Location,
    /// Words are being searched for. The fields down to `capped` are about
    /// that search.
    searching: bool,
    /// It looks inside files, not at names.
    contents: bool,
    /// The name of the one folder it looks in, when it isn't This Computer.
    scope_folder: Option<&'a str>,
    /// The kind chosen in the scope bar.
    kind: KindFilter,
    /// The files indexed so far, while a search location is being indexed.
    indexed: Option<usize>,
    /// The last answer came from an index still being built.
    partial: bool,
    /// A contents search is running.
    looking: bool,
    /// The time limit ended the last search with nothing found.
    stopped: bool,
    /// More items match than the last search listed.
    capped: bool,
    /// A Nushell filter is on, and no item passed it.
    filtered: bool,
    /// How many items there are before the filter.
    unfiltered: usize,
}

/// What the file area says when it has nothing to list: why, and the ways
/// out that are worth a button.
fn empty_message(input: &EmptyInput) -> EmptyMessage {
    let plain = |title: &str, detail: &str| EmptyMessage {
        title: title.to_string(),
        detail: detail.to_string(),
        actions: Vec::new(),
    };
    // With items the filter hides, neither the place nor the search is
    // without any, whatever else is true of them.
    if input.filtered && input.unfiltered > 0 {
        let hidden = match input.unfiltered {
            1 => "1 item is hidden by the filter.".to_string(),
            n => format!("{} items are hidden by the filter.", group_digits(n)),
        };
        return EmptyMessage {
            title: "No Items Pass the Filter".to_string(),
            // The filter was given only part of what the search matches.
            detail: if input.capped {
                format!("{hidden} {}", bars::MORE_THAN_FILTERED)
            } else {
                hidden
            },
            actions: vec![EmptyAction::RemoveFilter],
        };
    }
    if !input.searching {
        return match input.location {
            Location::Recents => plain("No Recent Files", "Files you change appear here."),
            Location::Trash => plain(
                "The Trash Is Empty",
                "Items you move to the Trash appear here.",
            ),
            // What was sent to the window is no folder. It lists each item
            // for as long as the item is where it was.
            Location::Results { .. } => {
                plain("No Items", "The items listed here can no longer be found.")
            }
            Location::Folder(_) => plain("No Items", "This folder is empty."),
        };
    }
    // What an index held while it was still being built is no "No Results":
    // the search runs again as the index fills.
    match input.indexed {
        Some(n) => plain(
            "Indexing…",
            &format!(
                "{} files indexed so far. Results appear when indexing finishes.",
                group_digits(n)
            ),
        ),
        // Without a count: the index being built is a folder's own, outside
        // the search locations, or the locations were last looked at before
        // their indexing began or as it ended.
        None if input.partial => plain("Indexing…", "Results appear when indexing finishes."),
        // Looking inside files can take seconds, too long to leave "No
        // Results" up for words it wasn't about. A name search answers
        // before another message could be read.
        None if input.looking => plain("Searching…", "Looking inside files for a match."),
        // A search the time limit ended hasn't looked inside every file, so
        // it can't say that none has the words.
        None if input.stopped => plain(
            "Nothing Found Before the Time Limit",
            "The search stopped before it had looked inside every file. Search a smaller \
             folder, or raise the time limit in Settings › Search engine.",
        ),
        // Nor can a search that was cut short at its limit, when nothing it
        // came to before that can be listed. A filter is given more results
        // than Results shown allows, so raising that wouldn't help it.
        None if input.capped => plain(
            "The Search Was Cut Short",
            if input.filtered {
                "The search stopped at the result limit before it came to an item it can \
                 list. Narrow the search."
            } else {
                "The search stopped at the result limit before it came to an item it can \
                 list. Narrow the search, or raise Results shown in Settings › Search engine."
            },
        ),
        None => no_results(input),
    }
}

/// "No Results", with what kept the search from looking further and a
/// button to lift each such limit.
fn no_results(input: &EmptyInput) -> EmptyMessage {
    // A contents search looks inside files of every kind.
    let kind = Some(input.kind).filter(|kind| *kind != KindFilter::Any && !input.contents);
    let limits = match (input.scope_folder, kind) {
        (Some(folder), Some(kind)) => Some(format!(
            "The search looked only in “{folder}”, and only for items of the kind {}.",
            kind.label()
        )),
        (Some(folder), None) => Some(format!("The search looked only in “{folder}”.")),
        (None, Some(kind)) => Some(format!(
            "The search looked only for items of the kind {}.",
            kind.label()
        )),
        (None, None) => None,
    };
    let detail = if input.contents {
        format!(
            "{} Files over the size set in Settings › Search engine aren’t looked inside.",
            limits
                .as_deref()
                .unwrap_or("Try different words or another search location.")
        )
    } else {
        limits.unwrap_or_else(|| "Try a different name or search location.".to_string())
    };
    let mut actions = Vec::new();
    if input.scope_folder.is_some() {
        actions.push(EmptyAction::SearchComputer);
    }
    if kind.is_some() {
        actions.push(EmptyAction::AnyKind);
    }
    EmptyMessage {
        title: "No Results".to_string(),
        detail,
        actions,
    }
}

/// 1234567 → "1,234,567".
pub fn group_digits(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    // Not `super::*`: GPUI's `test` attribute would replace the standard one.
    use super::{
        AbortOnDrop, EmptyAction, EmptyInput, IndexActivity, ListingError, content_search,
        empty_message,
    };
    use crate::model::Location;
    use crate::trash_bin::TrashError;
    use fffinder_core::{Engine, EngineOptions, KindFilter, RootStatus};
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    #[test]
    fn only_a_trash_kept_out_by_macos_asks_for_full_disk_access() {
        let denied = ListingError::from(TrashError::NeedsFullDiskAccess);
        assert!(denied.needs_access);
        assert_eq!(denied.message, TrashError::NeedsFullDiskAccess.to_string());
        assert!(!ListingError::from(TrashError::NoHome).needs_access);
        assert!(!ListingError::new("Permission denied".into()).needs_access);
    }

    #[test]
    fn a_search_is_told_to_stop_when_its_handle_is_dropped_or_replaced() {
        let handle = AbortOnDrop::default();
        let flag = handle.flag();
        assert!(!flag.load(Ordering::Relaxed));
        drop(handle);
        assert!(flag.load(Ordering::Relaxed));

        let mut handle = AbortOnDrop::default();
        let first = handle.flag();
        handle = AbortOnDrop::default();
        assert!(
            first.load(Ordering::Relaxed),
            "the next search took its place"
        );
        assert!(!handle.flag().load(Ordering::Relaxed));
    }

    #[test]
    fn a_content_search_ends_early_once_its_flag_is_set() {
        let dir =
            std::env::temp_dir().join(format!("fffinder-content-stop-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for n in 0..200 {
            std::fs::write(dir.join(format!("{n}.txt")), "needle\n").unwrap();
        }
        let engine = Engine::new(EngineOptions {
            roots: vec![dir.clone()],
            app_dirs: Vec::new(),
            db_dir: None,
            watch: false,
            search: Default::default(),
        });
        assert!(engine.wait_ready(Duration::from_secs(10)));
        let abort = Arc::new(AtomicBool::new(false));
        let (rows, _, _) = content_search(&engine, "needle", None, 500, &abort);
        assert_eq!(rows.len(), 200);

        abort.store(true, Ordering::Relaxed);
        let (rows, _, _) = content_search(&engine, "needle", None, 500, &abort);
        assert!(rows.len() < 50, "{} rows", rows.len());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_content_search_tells_the_line_each_file_matched_first() {
        let dir =
            std::env::temp_dir().join(format!("fffinder-content-line-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("notes.txt"),
            "one\ntwo\n  the needle\nfour\nneedle again\n",
        )
        .unwrap();
        std::fs::write(dir.join("other.txt"), "nothing to find\n").unwrap();
        let engine = Engine::new(EngineOptions {
            roots: vec![dir.clone()],
            app_dirs: Vec::new(),
            db_dir: None,
            watch: false,
            search: Default::default(),
        });
        assert!(engine.wait_ready(Duration::from_secs(10)));
        let abort = Arc::new(AtomicBool::new(false));
        let (rows, lines, _) = content_search(&engine, "needle", None, 500, &abort);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].detail.as_ref(), "3: the needle");
        let hit = &lines[&rows[0].entry.path];
        assert_eq!(
            (hit.line, hit.text.as_str()),
            (3, "the needle"),
            "the line the row shows"
        );
        assert_eq!(lines.len(), 1, "only files that are listed");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_content_search_says_when_one_file_didnt_fit() {
        let dir =
            std::env::temp_dir().join(format!("fffinder-content-limit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for n in 0..11 {
            std::fs::write(dir.join(format!("{n}.txt")), "needle\nneedle\n").unwrap();
        }
        let engine = Engine::new(EngineOptions {
            roots: vec![dir.clone()],
            app_dirs: Vec::new(),
            db_dir: None,
            watch: false,
            search: Default::default(),
        });
        assert!(engine.wait_ready(Duration::from_secs(10)));
        let abort = Arc::new(AtomicBool::new(false));
        let (rows, _, stats) = content_search(&engine, "needle", None, 11, &abort);
        assert_eq!(rows.len(), 11);
        assert!(!stats.truncated, "all eleven are listed");

        // The file that doesn't fit is the last one there is. The engine has
        // then looked inside every file, and only the file itself tells.
        let (rows, _, stats) = content_search(&engine, "needle", None, 10, &abort);
        assert_eq!(rows.len(), 10);
        assert!(stats.truncated);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_content_search_that_lists_fewer_files_than_match_says_so() {
        let dir =
            std::env::temp_dir().join(format!("fffinder-content-more-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // The engine looks inside newer files first, and fifty of them have
        // the word outside the folder. A search of the folder looks inside
        // its own files and no others, though its name has a space in it,
        // so what a limit of two leaves out is one of them.
        let folder = dir.join("my folder");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::create_dir_all(dir.join("elsewhere")).unwrap();
        let hour_ago = std::time::SystemTime::now() - Duration::from_secs(3600);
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
        let abort = Arc::new(AtomicBool::new(false));
        let (rows, _, stats) = content_search(&engine, "needle", Some(folder.clone()), 2, &abort);
        assert_eq!(rows.len(), 2);
        assert!(
            stats.truncated,
            "2 of the folder's 3 files and no word of more"
        );

        // With room for them, the folder's files are all listed.
        let (rows, _, stats) = content_search(&engine, "needle", Some(folder), 10, &abort);
        assert_eq!(rows.len(), 3);
        assert!(!stats.truncated);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// What the message is made from when a search by name, in This
    /// Computer and for any kind, has answered with nothing.
    fn name_search(location: &Location) -> EmptyInput<'_> {
        EmptyInput {
            location,
            searching: true,
            contents: false,
            scope_folder: None,
            kind: KindFilter::Any,
            indexed: None,
            partial: false,
            looking: false,
            stopped: false,
            capped: false,
            filtered: false,
            unfiltered: 0,
        }
    }

    #[test]
    fn a_search_the_time_limit_ended_doesnt_say_no_results() {
        let folder = Location::Folder(PathBuf::from("/r"));
        let said = |indexed, partial, looking, stopped| {
            empty_message(&EmptyInput {
                contents: true,
                indexed,
                partial,
                looking,
                stopped,
                ..name_search(&folder)
            })
        };
        let title =
            |indexed, partial, looking, stopped| said(indexed, partial, looking, stopped).title;
        assert_eq!(title(None, false, false, false), "No Results");
        assert_eq!(
            title(None, false, false, true),
            "Nothing Found Before the Time Limit"
        );
        let detail = said(None, false, false, true).detail;
        assert!(detail.contains("time limit"), "{detail}");

        // While the search runs again, or an index is being built, the
        // message is about that.
        assert_eq!(title(None, false, true, true), "Searching…");
        assert_eq!(title(None, true, false, true), "Indexing…");
        assert_eq!(title(Some(12), false, false, true), "Indexing…");
    }

    #[test]
    fn a_filter_that_hides_every_item_isnt_an_empty_folder_or_no_results() {
        let folder = Location::Folder(PathBuf::from("/r"));
        // In a folder, and in a search that found something.
        for searching in [false, true] {
            let said = empty_message(&EmptyInput {
                searching,
                filtered: true,
                unfiltered: 1234,
                ..name_search(&folder)
            });
            assert_eq!(said.title, "No Items Pass the Filter");
            assert_eq!(said.detail, "1,234 items are hidden by the filter.");
            assert_eq!(said.actions, [EmptyAction::RemoveFilter]);
        }
        let one = empty_message(&EmptyInput {
            filtered: true,
            unfiltered: 1,
            ..name_search(&Location::Trash)
        });
        assert_eq!(one.detail, "1 item is hidden by the filter.");

        // The filter is given only so many of a search's results, and the
        // ones it wasn't given may pass.
        let part = empty_message(&EmptyInput {
            filtered: true,
            unfiltered: 5000,
            capped: true,
            ..name_search(&folder)
        });
        assert_eq!(part.title, "No Items Pass the Filter");
        assert_eq!(
            part.detail,
            "5,000 items are hidden by the filter. More items match than the filter was given. \
             Narrow the search."
        );

        // It is what the filter hides that counts, whatever else is true of
        // the search just then.
        let busy = empty_message(&EmptyInput {
            contents: true,
            indexed: Some(12),
            partial: true,
            looking: true,
            filtered: true,
            unfiltered: 3,
            ..name_search(&folder)
        });
        assert_eq!(busy.title, "No Items Pass the Filter");

        // With no items to hide, the filter isn't why there are none.
        let empty = |searching| {
            empty_message(&EmptyInput {
                searching,
                filtered: true,
                ..name_search(&folder)
            })
        };
        assert_eq!(empty(false).title, "No Items");
        assert_eq!(empty(true).title, "No Results");
        assert!(empty(false).actions.is_empty() && empty(true).actions.is_empty());
    }

    #[test]
    fn an_empty_place_says_which_it_is_and_offers_nothing() {
        let folder = Location::Folder(PathBuf::from("/r"));
        let sent = Location::Results {
            title: "Sent".into(),
            paths: Arc::new(vec![PathBuf::from("/r/gone.txt")]),
        };
        for (location, title, detail) in [
            (&folder, "No Items", "This folder is empty."),
            (
                &sent,
                "No Items",
                "The items listed here can no longer be found.",
            ),
            (
                &Location::Recents,
                "No Recent Files",
                "Files you change appear here.",
            ),
            (
                &Location::Trash,
                "The Trash Is Empty",
                "Items you move to the Trash appear here.",
            ),
        ] {
            // What the next search would be limited to, and an index that
            // is being built, are nothing to a place without items.
            let said = empty_message(&EmptyInput {
                searching: false,
                scope_folder: Some("r"),
                kind: KindFilter::Image,
                indexed: Some(12),
                ..name_search(location)
            });
            assert_eq!((said.title.as_str(), said.detail.as_str()), (title, detail));
            assert!(said.actions.is_empty(), "{:?}", said.actions);
        }
    }

    #[test]
    fn no_results_says_where_the_search_looked_and_offers_to_look_further() {
        let folder = Location::Folder(PathBuf::from("/r/Projects"));
        let anywhere = empty_message(&name_search(&folder));
        assert_eq!(anywhere.title, "No Results");
        assert_eq!(anywhere.detail, "Try a different name or search location.");
        assert!(anywhere.actions.is_empty(), "{:?}", anywhere.actions);

        let in_folder = empty_message(&EmptyInput {
            scope_folder: Some("Projects"),
            ..name_search(&folder)
        });
        assert_eq!(in_folder.title, "No Results");
        assert_eq!(in_folder.detail, "The search looked only in “Projects”.");
        assert_eq!(in_folder.actions, [EmptyAction::SearchComputer]);

        let of_kind = empty_message(&EmptyInput {
            kind: KindFilter::Image,
            ..name_search(&folder)
        });
        assert_eq!(
            of_kind.detail,
            "The search looked only for items of the kind Image."
        );
        assert_eq!(of_kind.actions, [EmptyAction::AnyKind]);

        let both = empty_message(&EmptyInput {
            scope_folder: Some("Projects"),
            kind: KindFilter::Image,
            ..name_search(&folder)
        });
        assert_eq!(
            both.detail,
            "The search looked only in “Projects”, and only for items of the kind Image."
        );
        assert_eq!(
            both.actions,
            [EmptyAction::SearchComputer, EmptyAction::AnyKind]
        );

        // A contents search looks inside files of every kind, so the kind
        // the menu was left at is neither named nor offered.
        let inside = |scope_folder| {
            empty_message(&EmptyInput {
                contents: true,
                scope_folder,
                kind: KindFilter::Image,
                ..name_search(&folder)
            })
        };
        let (scoped, unscoped) = (inside(Some("Projects")), inside(None));
        assert_eq!(scoped.title, "No Results");
        assert_eq!(
            scoped.detail,
            "The search looked only in “Projects”. Files over the size set in Settings › \
             Search engine aren’t looked inside."
        );
        assert_eq!(scoped.actions, [EmptyAction::SearchComputer]);
        assert_eq!(
            unscoped.detail,
            "Try different words or another search location. Files over the size set in \
             Settings › Search engine aren’t looked inside."
        );
        assert!(unscoped.actions.is_empty(), "{:?}", unscoped.actions);
    }

    #[test]
    fn a_search_cut_short_with_nothing_listed_doesnt_say_no_results() {
        let folder = Location::Folder(PathBuf::from("/r"));
        let cut = |filtered| {
            empty_message(&EmptyInput {
                contents: true,
                capped: true,
                filtered,
                ..name_search(&folder)
            })
        };
        assert_eq!(cut(false).title, "The Search Was Cut Short");
        assert!(
            cut(false).detail.contains("raise Results shown"),
            "{}",
            cut(false).detail
        );
        // A filter is given more results than Results shown allows.
        assert_eq!(cut(true).title, "The Search Was Cut Short");
        assert!(
            cut(true).detail.ends_with("Narrow the search."),
            "{}",
            cut(true).detail
        );

        // Only "No Results" has buttons: the others aren't the last word
        // on a search, or say what to do instead. Each comes before the
        // ones after it.
        let limited = EmptyInput {
            scope_folder: Some("r"),
            kind: KindFilter::Image,
            ..name_search(&folder)
        };
        for (title, said) in [
            (
                "Indexing…",
                empty_message(&EmptyInput {
                    indexed: Some(12),
                    partial: true,
                    looking: true,
                    stopped: true,
                    capped: true,
                    ..limited
                }),
            ),
            (
                "Indexing…",
                empty_message(&EmptyInput {
                    partial: true,
                    looking: true,
                    stopped: true,
                    capped: true,
                    ..limited
                }),
            ),
            (
                "Searching…",
                empty_message(&EmptyInput {
                    looking: true,
                    stopped: true,
                    capped: true,
                    ..limited
                }),
            ),
            (
                "Nothing Found Before the Time Limit",
                empty_message(&EmptyInput {
                    stopped: true,
                    capped: true,
                    ..limited
                }),
            ),
            (
                "The Search Was Cut Short",
                empty_message(&EmptyInput {
                    capped: true,
                    ..limited
                }),
            ),
        ] {
            assert_eq!(said.title, title);
            assert!(said.actions.is_empty(), "{title}: {:?}", said.actions);
        }
    }

    fn root(scanning: bool, finishing: bool, files: usize) -> RootStatus {
        RootStatus {
            path: PathBuf::from("/r"),
            scanning,
            finishing,
            indexed_files: files,
            indexed_dirs: 0,
            git_repo: false,
        }
    }

    #[test]
    fn index_activity_prefers_scanning() {
        let scanning = [root(true, false, 5), root(false, true, 7)];
        assert_eq!(
            IndexActivity::of(&scanning),
            Some(IndexActivity::Scanning(12))
        );
        let finishing = [root(false, false, 5), root(false, true, 7)];
        assert_eq!(
            IndexActivity::of(&finishing),
            Some(IndexActivity::Finishing)
        );
        assert_eq!(IndexActivity::of(&[root(false, false, 5)]), None);
        assert_eq!(IndexActivity::of(&[]), None);
    }
}
