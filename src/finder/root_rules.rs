//! Settings › Search locations: the index rules of one search location, which
//! open under its row. They are edited there and reach the index only with
//! Apply, because every change has the whole location scanned again.

use super::Finder;
use crate::theme::ui;
use fffinder_core::index_rules::index_rules_path;
use fffinder_core::{Engine, IndexRules};
use gpui_kit::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::component::notification::NotificationType;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, IconName, Selectable as _, Sizable as _, WindowExt as _,
    h_flex, v_flex,
};
use gpui_kit::*;
use std::path::{Path, PathBuf};

/// The rules of the location whose row is open in Settings, as edited there.
pub(super) struct RootRules {
    root: PathBuf,
    /// One rule a line.
    lines: Entity<TextareaState>,
    index_hidden_and_ignored: bool,
    follow_ignore_files: bool,
    /// The rules the location's index goes by. Apply has work to do while
    /// the edited ones differ from them.
    applied: IndexRules,
    /// Whether the location is in a git repository, once the disk has said.
    in_repository: Option<bool>,
    applying: bool,
    /// Asks the disk; a row opened later replaces it.
    _repository_task: Task<()>,
    _edits: Subscription,
}

impl RootRules {
    /// The rules as edited. A line's spaces at either end are dropped, since
    /// one in front would keep the line from matching anything, and so are
    /// empty lines and the one character an index refuses.
    fn edited(&self, cx: &App) -> IndexRules {
        let text = self.lines.read(cx).value();
        IndexRules {
            rules: text
                .lines()
                .map(|line| line.replace('\0', "").trim().to_string())
                .filter(|line| !line.is_empty())
                .collect(),
            index_hidden_and_ignored: self.index_hidden_and_ignored,
            follow_ignore_files: self.follow_ignore_files,
        }
    }
}

impl Finder {
    /// Settings opens with every location's rules closed, and with the rules
    /// file read again, so the rules it shows are the ones in the file.
    pub(super) fn settings_opened(&mut self, cx: &mut Context<Self>) {
        self.root_rules = None;
        let settings = self.settings.clone();
        settings.update(cx, |settings, cx| settings.look_at_index_rules(cx));
        // Whether the file could be read is known a moment later.
        self.rules_file_sub = Some(cx.observe(&settings, |_, _, cx| cx.notify()));
    }

    /// Open the index rules of a search location under its row in Settings,
    /// or close them when they are open. One location's rules are open at a
    /// time, and closing them drops what wasn't applied.
    ///
    /// # Arguments
    ///
    /// * `root` - The location's path
    /// * `window` - The window Settings is in
    /// * `cx` - The browser's context
    pub(super) fn toggle_root_rules(
        &mut self,
        root: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let open = self.root_rules.take();
        cx.notify();
        if open.is_some_and(|open| open.root == root) {
            return;
        }
        let applied = self.engine.index_rules().of(root);
        let lines = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(3, 8)
                .placeholder(format!("e.g. {}", example_rule()))
                .default_value(applied.rules.join("\n"))
        });
        // Apply has something to do from the first change on.
        let edits = cx.subscribe(&lines, |_, _, event: &InputEvent, cx| {
            if let InputEvent::Change = event {
                cx.notify();
            }
        });
        let asked = root.to_path_buf();
        let repository_task = cx.spawn(async move |this, cx| {
            let folder = asked.clone();
            let in_repository = cx
                .background_spawn(async move { Engine::in_repository(&folder) })
                .await;
            this.update(cx, |this, cx| {
                if let Some(open) = this.root_rules.as_mut().filter(|open| open.root == asked) {
                    open.in_repository = Some(in_repository);
                    cx.notify();
                }
            })
            .ok();
        });
        self.root_rules = Some(RootRules {
            root: root.to_path_buf(),
            lines,
            index_hidden_and_ignored: applied.index_hidden_and_ignored,
            follow_ignore_files: applied.follow_ignore_files,
            applied,
            in_repository: None,
            applying: false,
            _repository_task: repository_task,
            _edits: edits,
        });
    }

    /// Give the location whose rules are open the rules as edited: they are
    /// written to the rules file and its index is started again, off the
    /// window's thread. The row says so while the new scan runs, and a
    /// search on screen runs again when the engine reports it.
    ///
    /// # Arguments
    ///
    /// * `window` - The window Settings is in
    /// * `cx` - The browser's context
    pub(super) fn apply_root_rules(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.root_rules.as_mut() else {
            return;
        };
        let rules = open.edited(cx);
        if open.applying || rules == open.applied {
            return;
        }
        open.applying = true;
        let root = open.root.clone();
        let applying = self.settings.update(cx, |settings, cx| {
            settings.set_index_rules(root.clone(), rules.clone(), cx)
        });
        // What follows Apply is owed whatever happens to the open rules: they
        // may be closed, or Settings may, before the file is written.
        cx.spawn_in(window, async move |this, cx| {
            let applied = applying.recv().await;
            this.update_in(cx, |this, window, cx| {
                let file = super::tildify(&index_rules_path());
                let problem = match &applied {
                    Ok(Ok(None)) => None,
                    Ok(Ok(Some(kept))) => Some(format!(
                        "{file} couldn’t be read, so it was kept as {} and a new one was written.",
                        kept.file_name().unwrap_or_default().to_string_lossy()
                    )),
                    Ok(Err(err)) => Some(format!(
                        "The index rules weren’t applied: {file} couldn’t be written ({err})."
                    )),
                    Err(_) => Some("The index rules weren’t applied.".to_string()),
                };
                if let Some(problem) = problem {
                    window.push_notification((NotificationType::Warning, problem), cx);
                }
                if let Some(open) = this.root_rules.as_mut().filter(|open| open.root == root) {
                    open.applying = false;
                    if matches!(applied, Ok(Ok(_))) {
                        open.applied = rules;
                    }
                }
                // The row counts the new scan's files from here on.
                this.poll_index_status(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// The location whose index rules are open in Settings, with the rules
    /// as edited there, applied or not.
    ///
    /// # Arguments
    ///
    /// * `cx` - The app, which holds the field's text
    ///
    /// # Returns
    ///
    /// `None` while no location's rules are open
    pub fn open_index_rules(&self, cx: &App) -> Option<(PathBuf, IndexRules)> {
        let open = self.root_rules.as_ref()?;
        Some((open.root.clone(), open.edited(cx)))
    }

    /// The location whose rules are open in Settings, if any.
    pub(super) fn root_rules_open(&self) -> Option<&Path> {
        self.root_rules.as_ref().map(|open| open.root.as_path())
    }
}

/// The button on a location's row that opens its index rules under the row
/// and closes them again.
///
/// # Arguments
///
/// * `ix` - The row's place in the list, which names the button
/// * `root` - The location's path
/// * `open` - Whether its rules are open now
/// * `view` - The browser, for the button to change
/// * `window` - The window Settings is in
///
/// # Returns
///
/// The button, `("root-rules", ix)`
pub(super) fn opener(
    ix: usize,
    root: &Path,
    open: bool,
    view: &Entity<Finder>,
    window: &mut Window,
) -> impl IntoElement {
    let root = root.to_path_buf();
    Button::new(("root-rules", ix))
        .ghost()
        .xsmall()
        .icon(match open {
            true => IconName::ChevronDown,
            false => IconName::ChevronRight,
        })
        .selected(open)
        .tooltip("Index rules: what this folder’s index holds")
        .on_click(window.listener_for(
            view,
            move |this: &mut Finder, _: &ClickEvent, window, cx| {
                this.toggle_root_rules(&root, window, cx)
            },
        ))
}

/// What the index of a location holds while it has no rules, which depends
/// on whether the location is in a git repository.
fn without_rules(in_repository: bool) -> &'static str {
    if in_repository {
        "This folder is in a git repository. Without rules, its index holds hidden files too, \
         and leaves out what .gitignore and .ignore files in it exclude."
    } else if cfg!(target_os = "macos") {
        "This folder is not in a git repository. Without rules, its index leaves out hidden \
         files and folders, folders such as node_modules and Library/Caches, and what \
         .gitignore and .ignore files in it exclude."
    } else {
        "This folder is not in a git repository. Without rules, its index leaves out hidden \
         files and folders, folders such as node_modules and target/debug, and what \
         .gitignore and .ignore files in it exclude."
    }
}

/// What to know of the rules of a location that is inside another one,
/// `outer`: they do nothing while the outer location's index holds its files.
fn inside_another(outer: &Path) -> String {
    format!(
        "This folder is inside {}, which is a search location too. That folder’s index holds \
         this one’s files, by that folder’s rules. Rules set here do nothing until this folder \
         is indexed by itself.",
        super::tildify(outer)
    )
}

/// A rule that brings back a folder the index skips on this system.
fn example_rule() -> &'static str {
    if cfg!(target_os = "macos") {
        "!Library/Preferences"
    } else {
        "!node_modules"
    }
}

/// The index rules that are open under a location's row: the lines, the two
/// switches, what the index holds without them, and Apply.
///
/// # Arguments
///
/// * `finder` - The browser Settings belongs to
/// * `view` - The same browser, for the controls to change
/// * `window` - The window Settings is in
/// * `cx` - The app, which holds the field's text
///
/// # Returns
///
/// The controls, or `None` while no location's rules are open
pub(super) fn controls(
    finder: &Finder,
    view: &Entity<Finder>,
    window: &mut Window,
    cx: &App,
) -> Option<impl IntoElement + use<>> {
    let open = finder.root_rules.as_ref()?;
    let theme = cx.theme();
    let muted = theme.muted_foreground;
    let detail = |text: SharedString| div().text_size(ui(11.)).text_color(muted).child(text);
    // Until the disk has said, the index's own word is the best there is. It
    // says no for an index that holds hidden and ignored files.
    let status = finder.index_status.iter().find(|s| s.path == open.root);
    let in_repository = open
        .in_repository
        .unwrap_or_else(|| status.is_some_and(|s| s.git_repo));
    // A location inside another has no index of its own: the outer one's
    // holds its files. The indexes there are tell, where the list of
    // locations wouldn't: an outer folder that is gone indexes nothing.
    let outer = finder
        .index_status
        .iter()
        .find(|s| s.path != open.root && open.root.starts_with(&s.path));
    let without: SharedString = match outer {
        Some(outer) => inside_another(&outer.path).into(),
        None => without_rules(in_repository).into(),
    };
    let changed = open.edited(cx) != open.applied;
    let state: SharedString = match (open.applying, changed) {
        (true, _) => "Applying…".into(),
        (false, true) => "Changed, not applied yet. Apply scans this folder again.".into(),
        (false, false) => "Rules take effect with Apply, which scans this folder again.".into(),
    };
    let hint = format!(
        "A line leaves a folder or file out, as a line of a .gitignore does. A line that \
         starts with ! brings back one the index skips, as {} does. Hidden files and folders \
         come back only with the switch below.",
        example_rule()
    );
    let switch =
        |id: &'static str, label: &'static str, on: bool, set: fn(&mut RootRules, bool)| {
            Switch::new(id)
                .small()
                .label(label)
                .checked(on)
                .on_change(
                    window.listener_for(view, move |this: &mut Finder, on: &bool, _, cx| {
                        if let Some(open) = this.root_rules.as_mut() {
                            set(open, *on);
                            cx.notify();
                        }
                    }),
                )
        };
    let controls = v_flex()
        .id("root-rules-open")
        .px(ui(10.))
        .pb(ui(10.))
        .gap(ui(8.))
        .child(
            div()
                .id("root-rules-git")
                .text_size(ui(11.))
                .text_color(muted)
                .aria_label(without.clone())
                .child(without)
                .test_support(),
        )
        .child(
            v_flex()
                .gap(ui(4.))
                .child(div().text_size(ui(12.)).child("Rules, one a line"))
                .child(
                    div()
                        .id("root-rules-input")
                        .child(
                            Textarea::new(&open.lines)
                                .small()
                                .font_family(theme.mono_font_family.clone()),
                        )
                        .test_support(),
                )
                .child(detail(hint.into())),
        )
        .child(
            v_flex()
                .gap(ui(4.))
                .child(switch(
                    "root-rules-hidden",
                    "Index hidden and ignored files",
                    open.index_hidden_and_ignored,
                    |open, on| open.index_hidden_and_ignored = on,
                ))
                .child(detail(
                    "Hidden files, files a .gitignore leaves out, and the folders the index \
                     skips by itself all come in, so the index can get much larger. The Git \
                     column and the git: filters stop working for this folder."
                        .into(),
                )),
        )
        .child(
            v_flex()
                .gap(ui(4.))
                .child(switch(
                    "root-rules-ignore-files",
                    "Follow .ignore files",
                    open.follow_ignore_files,
                    |open, on| open.follow_ignore_files = on,
                ))
                .child(detail(
                    "Leave out what .ignore files in this folder exclude.".into(),
                )),
        )
        .child(
            h_flex()
                .gap(ui(12.))
                .child(
                    div()
                        .id("root-rules-state")
                        .flex_1()
                        .text_size(ui(11.))
                        .text_color(muted)
                        .aria_label(state.clone())
                        .child(state)
                        .test_support(),
                )
                .child(
                    Button::new("root-rules-apply")
                        .small()
                        .label("Apply")
                        .disabled(open.applying || !changed)
                        .on_click(window.listener_for(
                            view,
                            |this: &mut Finder, _: &ClickEvent, window, cx| {
                                this.apply_root_rules(window, cx)
                            },
                        )),
                ),
        )
        .test_support();
    Some(controls)
}

/// The line Settings shows while the rules file is there and can't be read,
/// in place of rules it would otherwise show as if there were none.
///
/// # Arguments
///
/// * `finder` - The browser Settings belongs to
/// * `cx` - The app, which holds the settings
///
/// # Returns
///
/// The line, or `None` while the file can be read or isn't there
pub(super) fn unreadable_file(finder: &Finder, cx: &App) -> Option<impl IntoElement + use<>> {
    if !finder.settings.read(cx).index_rules_unreadable() {
        return None;
    }
    let text = SharedString::from(format!(
        "{} can’t be read, so the rules in it aren’t in use. Apply on a folder’s index rules \
         keeps it as index_rules.bad.json and writes a new file.",
        super::tildify(&index_rules_path())
    ));
    let line = div()
        .id("rules-file-unreadable")
        .text_size(ui(11.))
        .text_color(cx.theme().danger)
        .aria_label(text.clone())
        .child(text)
        .test_support();
    Some(line)
}
