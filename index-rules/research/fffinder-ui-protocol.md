# Change map: Settings, the socket protocol, the Nushell module and the documentation

Research for `briefs/index-rules-per-location.json`, read-only, 30 Dec 2026, on the owner's Mac. Reader: `read:fffinder-ui-protocol`. Nothing here was built or run.

## Key facts

- **The SEARCH LOCATIONS section is built inline in Finder::show_settings; a location row's only control is its remove button, with a tuple ID.**
  - Basis: read-in-source. Evidence: src/finder/dialogs.rs:364-397; line 385: `Button::new(("remove-root", ix))`
- **A location row and its path and count texts carry no element ID and no test_support, so tests cannot read them; only the buttons are addressable.**
  - Basis: read-in-source. Evidence: src/finder/dialogs.rs:375-383 (h_flex row, `div().flex_1().truncate().text_size(ui(12.)).child(super::tildify(root))`, no `.id(` on either)
- **The section's other element IDs are add-root, add-disk, reset-roots, rescan, search-apps and, in the footer, settings-done.**
  - Basis: read-in-source. Evidence: src/finder/dialogs.rs:452 (add-root), 459 (add-disk), 468 (reset-roots), 476 (rescan), 421 (search-apps), 615 (settings-done)
- **Index Entire Disk and Reset replace the whole list of locations, so per-location rules would be discarded by either.**
  - Basis: read-in-source. Evidence: src/finder/dialogs.rs:464 `this.set_search_roots(vec![disk_root.clone()], cx)`; :470 `this.set_search_roots(config::default_search_roots(), cx);`
- **Settings is 600 points wide; only the dialog body scrolls, the footer with Done does not; height is capped at the viewport minus 32 px.**
  - Basis: read-in-source. Evidence: src/finder/dialogs.rs:437 `.w(ui(600.))`; gpui-component-1.1.0/src/dialog/dialog.rs:715 (margin = spacing lg), :744 `max_height = (view_size.height - margin * 2. - layer_offset)`, :917-919 `.overflow_y_scrollbar()`, :928-935 footer outside the body; gpui-base-1.1.0/src/theme_tokens.rs:146-157 `lg: px(16.)`
- **The app has no multi-line text field and no row that opens in Settings; the only text field in Settings is the custom terminal command, revealed with `.when(custom, ...)`.**
  - Basis: read-in-source. Evidence: src/finder/dialogs.rs:1371-1385 (`Input::new(input).id("terminal-input")`); every field is a single-line `InputState::new` (dialogs.rs:333, 686, 787, 922; mod.rs:793, 798, 803); a grep of src/ for Textarea, auto_grow, Collapsible and Popover found nothing
- **The UI kit has a multi-line Textarea with fixed rows or auto-grow, but Textarea has no id method, so a test needs a wrapper element with an ID.**
  - Basis: read-in-source. Evidence: gpui-component-1.1.0/src/input/textarea.rs:12-14, 70; gpui-base-1.1.0/src/input/base/state.rs:16812 `pub fn rows`, :16846 `pub fn auto_grow`; `pub fn id` exists only at gpui-component-1.1.0/src/input/input.rs:324; kit test wraps it at gpui-kit-1.1.0/tests/integration/input/textarea.rs:1446
- **In a multi-line field Return inserts a line; Cmd/Ctrl+Return inserts nothing and emits PressEnter with secondary true; Escape propagates.**
  - Basis: read-in-source. Evidence: gpui-base-1.1.0/src/input/base/state.rs:2661-2662 `self.is_multi_line() && !action.secondary && (!self.submit_on_enter || action.shift)`; :2752-2761; :2817 `cx.propagate();`
- **Tab in a multi-line field indents in the plain layout and propagates in the auto-grow layout, so auto_grow should let Tab move on to the next control.**
  - Basis: inferred. Evidence: gpui-base-1.1.0/src/input/base/state.rs:240 (`tab` bound to IndentInline); gpui-base-1.1.0/src/input/editor/indent.rs:80-85 (is_indentable is PlainText or CodeEditor), :319-322 (propagate when not indentable). The focus-moves-on conclusion was not run.
- **A dialog opens with the keyboard on its first tab stop, which in Settings is the first location's remove button today.**
  - Basis: read-in-source. Evidence: gpui-component-1.1.0/src/root.rs:488-516 (schedule_initial_focus); fffinder-notes/merge-0.6.0/HANDOVER.md:43-46
- **A test click requires the target to be visible and hits the centre of its bounds, so a control pushed below the dialog's fold fails the test.**
  - Basis: read-in-source. Evidence: gpui-kit-1.1.0/src/test.rs:152-157 (`assert!(target.visible(), ...)`), :171-173 (`target.bounds().center()`)
- **At 110% text size a settings test already has to scroll 60 px before clicking a low control; several other tests click controls below SEARCH LOCATIONS with no scroll.**
  - Basis: read-in-source. Evidence: tests/controls.rs:3345-3347 (`// At this size the row can start below the dialog's edge.` then `ui.scroll("ui-text-bigger", point(px(0.), px(-60.)));`); unscrolled clicks at tests/controls.rs:3370-3394, 3450-3480, 3539, 3633-3644, 5686-5688; tests/settings.rs:153-154, 185-186; tests/finder.rs:2771-2780
- **set_search_roots stores the list, publishes the setting, and applies it to the engine off the window's thread unless indexing is held for Full Disk Access.**
  - Basis: read-in-source. Evidence: src/finder/mod.rs:2679-2687 and :2690-2698 (`cx.background_spawn(async move { engine.set_roots(&roots) })`)
- **Engine::set_roots keeps an existing index whenever the path is unchanged, so a rules change rebuilds nothing until that comparison also covers the rules.**
  - Basis: read-in-source. Evidence: crates/fffinder-core/src/engine.rs:853-856 `if let Some(existing) = indexes.roots.iter().find(|r| &r.path == root) { keep.push(existing.clone()); continue; }`
- **Only GET /v1/status lists search locations; no route adds, removes or changes one, and temporary indexes are not listed.**
  - Basis: read-in-source. Evidence: src/server/mod.rs:295-319 (route table: status, find, files, dirs, search, watch, selection, show, open), :343-364 (status roots), :28-45 (UiRequest: Selection, Show, Open); crates/fffinder-core/src/engine.rs:964-970 (status covers roots only)
- **In the Nushell module only `fff status` lists locations, passing the server's roots through; no command adds or removes a location.**
  - Basis: read-in-source. Evidence: nu/fff.nu:279-283; the fifteen exported commands are at lines 127, 160, 179, 211, 227, 240, 280, 287, 317, 336, 348, 359, 370, 382, 396
- **The manual's section says no setting changes what the index holds and names two of the fourteen macOS folders of the built-in list.**
  - Basis: read-in-source. Evidence: docs/manual.md:394 `fff-search decides what goes into the index, and no setting changes it:`; :398 names `~/Library/Caches` and `~/Library/Application Support`; fff-search-0.12.1/src/ignore.rs:25-52 has fourteen macOS entries
- **Four more texts state the same rule and become untrue or misleading: a manual sentence, a README line, the Search Syntax footer and the Index Entire Disk tooltip.**
  - Basis: read-in-source. Evidence: docs/manual.md:316; README.md:106; src/finder/dialogs.rs:1135 `Hidden files are only indexed inside git repositories.`; src/finder/dialogs.rs:462 `Search everything; the first scan takes longer and uses more memory`
- **The built-in folder list is private to fff-search, so fffinder cannot read it and any list in the manual or in Settings is a hand copy.**
  - Basis: read-in-source. Evidence: fff-search-0.12.1/src/ignore.rs:5 `pub(crate) const IGNORED_DIRS: &[&str] = &[`
- **Today's walker skips built-in folders at any depth; the zlob walker passes the same entries as gitignore-style rules, where an entry with a slash may match only at the top of the location.**
  - Basis: inferred. Evidence: fff-search-0.12.1/src/ignore.rs:72 `let pattern = format!("!**/{dir}/");`; fff-search-0.12.1/src/walk/zlob.rs:58-73 (IGNORED_DIRS chained with extra_ignore into `builder.extra_ignore(&rules)`). The anchoring consequence is from gitignore semantics, not from zlob's source or a run.
- **With git turned off for a location the walker drops the hidden-file skip and the built-in list, and git discovery returns nothing, so the engine's git_repo would read false even for a repository.**
  - Basis: read-in-source. Evidence: fff-search-0.12.1/src/walk/zlob.rs:36-47, 59-63; fff-search-0.12.1/src/file_picker.rs:2345-2352 (`if disabled { return None; }`); crates/fffinder-core/src/engine.rs:284 `git_repo: p.has_git_repo()`
- **A search_roots edit made by hand while fffinder runs is shown in Settings but not applied to the engine; only nu_path is re-applied after the file is reread.**
  - Basis: read-in-source. Evidence: src/finder/mod.rs:782-790 (reread_file, then only `look_for_nu`); :3591-3649 (adopt_settings has no branch for search_roots, search_apps or search)
- **Recents takes a fixed number of top files per location and only then drops anything under a Library or dot folder, so indexing those folders can crowd real documents out.**
  - Basis: inferred. Evidence: crates/fffinder-core/src/engine.rs:1746-1749 (`limit: (limit * 4).max(4_000)`), :1757-1760, :2983-2985 (`part.starts_with('.') || part == "Library"`). The crowding-out is the conclusion of the unbuilt brief fffinder-notes/briefs/recents-walk-index.json, not a run.
- **An older fffinder cannot parse a settings.json whose search_roots holds an object: it falls back to defaults for every setting and its first save moves the file aside.**
  - Basis: read-in-source. Evidence: crates/fffinder-core/src/config.rs:683 `let mut config: Config = serde_json::from_str(&text).ok()?;`, :668-670 (`unwrap_or_default`), :854-866 and :873-891 (set aside as settings.bad.json)
- **docs.rs 'latest' shows fff-search 0.12.1, the pinned version; zlob is not a default feature; upstream's README says of extra rules: "A `!` prefix re-includes a path."**
  - Basis: read-on-web. Evidence: https://docs.rs/fff-search/latest/fff_search/ ; https://docs.rs/crate/fff-search/0.12.1/features ; https://raw.githubusercontent.com/dmtrKovalenko/fff/main/README.md (the same passage says ignored parent folders must be re-included too and that these rules apply before on-disk ignore rules)

## Where the write-up is wrong or incomplete

- Plan item 4 says the fff commands and /v1 routes 'that list or add locations follow'. Nothing adds, removes or sets a search location over the socket or in nu/fff.nu, and nothing lists temporary indexes. Only GET /v1/status (and `fff status`) lists locations; /v1/files and /v1/dirs name each row's root (src/server/mod.rs:295-319, 343-364; nu/fff.nu:279-283). Setting rules from scripts would be a new route plus a new UiRequest, not a follow-on.
- The write-up's file list leaves out files the change touches: src/finder/mod.rs (set_search_roots and neighbours at 2679-2698, the RootStatus literal in a test at 5732), src/lib.rs:83-91, src/server/mod.rs, README.md:106, examples/drive.rs:28, examples/screenshot.rs:126, examples/terminals.rs:35, tests/common/mod.rs:168 and 232, tests/folder_tree.rs:977-1003, tests/server.rs:46, tests/nu_module.rs:198.
- The write-up names only 'What the index skips' as the text to correct. The same rule is also stated at docs/manual.md:316 and :273, README.md:106, the Search Syntax footer (src/finder/dialogs.rs:1135) and the Index Entire Disk tooltip (dialogs.rs:462, 'Search everything', already untrue today because / is not a git repository).
- The write-up asks for a disable_git switch 'that says what it does for that location'. Once that switch is on the dialog cannot tell a repository from a plain folder: RootStatus.git_repo comes from has_git_repo() (engine.rs:284) and discovery is skipped when git is disabled (fff-search file_picker.rs:2345-2352). The wording needs another source or must hold for both cases.
- The write-up presents `!` as the way to bring back what the index skips. The hidden-file skip is a walker flag separate from the rules (fff-search walk/zlob.rs:45-47), so a rule probably cannot bring back hidden files; upstream's README says ignored parent folders must be re-included too and that these rules apply before on-disk ignore rules, so a rule may not bring back what a .gitignore excludes. For hidden files the owner's goal needs the switch, not a rule. None of this has been run.
- The write-up treats `!Library/Preferences` as relative to the location's root without noting the consequence for the owner's own example of /Users as a location: if zlob anchors a rule that contains a slash (gitignore semantics, not verified), the built-in `Library/Caches` no longer matches /Users/<name>/Library/Caches, and the rule to bring a folder back has to be written from the top of that location. Today's walker matches the built-in folders at any depth (fff-search ignore.rs:72).
- 'Changing a location's rules rebuilds that location's index only' needs an engine change the write-up does not name: Engine::set_roots keeps an index whenever the path is unchanged (engine.rs:853-856), so as written a rules change would rebuild nothing.
- The write-up gives Zig 0.17.1 as the requirement without a prebuilt zlob library. The pinned crate disagrees with itself: its README.md:6 says 0.17.1 or newer, its lib.rs:9 (and so docs.rs) says 0.16.0.
- The write-up says to check which version docs.rs 'latest' shows because of a newer pre-release. Read on 30 Dec 2026: 'latest' shows 0.12.1, the pinned version.
- Not mentioned in the write-up and found while reading: Recents can be crowded out by indexed Library files (engine.rs:1746-1760, 2983-2985); a hand-edited search_roots is not re-applied to the engine while the app runs (mod.rs:782-790, 3591-3649); a location nested in another is dropped by normalize_roots (engine.rs:4325-4327), so its rules would do nothing; Index Entire Disk and Reset replace the list (dialogs.rs:464, 470); `!` means exclude in the search syntax (manual.md:367) and include in a rule; the built-in list is pub(crate), so the manual's copy cannot be checked against the library.

## Open questions

- For the owner: should a location's rules be settable from Nushell or the socket, or is seeing them in `fff status` enough for a first version? Setting them needs a new POST route and a new UiRequest.
- For the owner: handover decision 1 (Return or Space right after opening Settings removes the first location). The row redesign changes the dialog's first tab stop and touches the same lines as the pending patch in fffinder-notes/merge-0.6.0/for-the-owner/. Decide it before or together with this work.
- Which settings.json shape: objects mixed into search_roots (an older fffinder then drops to defaults and sets the file aside) or a separate map keyed by path (an older fffinder then silently drops the rules at its next save)?
- How do the rules apply: an explicit Apply button plus Cmd+Return (recommended), on leaving the field, or on closing Settings? The manual's 'Changes apply and save right away' (manual.md:1013) changes with the answer, and Escape in the field closes Settings and would discard typed rules.
- Does the zlob walker anchor a rule that contains a slash at the top of the location, and so the built-in entries such as Library/Caches too? This decides the hint text, the manual's folder list and what a /Users location does. It has to be run.
- Can a `!` rule bring back a hidden folder or a file a .gitignore excludes? The hint must not promise it until it has been run.
- Which rules does a temporary index (a folder outside every location) get, and should a search limited to a folder that its location's index skips say so in No Results? The owner ruled out a temporary index for that case.
- Where does the full built-in folder list show in Settings: a wrapped muted paragraph in the opened row, or only in the manual? A tooltip does not wrap.
- Do nested locations (a folder inside another location, which the engine drops) get options, a note saying they are searched as part of the outer one, or neither?
- Should Index Entire Disk and Reset keep, drop or ask about per-location rules?
- How does a refused or invalid rule reach the row? Today a location the engine cannot start is only logged (engine.rs:864) and its row shows nothing.
- Does the guide's 'Do not edit CHANGELOG.md' still hold on a single feature branch? Its reason was parallel lanes, and CHANGELOG.md already has the branch's entries under [Unreleased]. And should the commit keep the guide's Claude-Session trailer, which names the old cloud session?
- How much room is left under each Settings control in the test window at 100% and 110% after the 0.6.0 merge? The earlier figures in the notes predate GPUI Kit 1.1 and were not re-measured.

## Risks

- Settings height: any always-visible addition to the section pushes Search Engine, Nushell and text-size controls down. Nine tests click those without scrolling, and at 110% one already needs a 60 px scroll (tests/controls.rs:3345-3347). A collapsed-by-default design avoids this; even a second line in the section hint eats into the margin.
- The multi-line field is the first in the app and was not tried in a dialog: Tab may be trapped unless auto-grow is used, Escape closes Settings, the wheel may stop at the field inside the scrolling body, and multi-line paste in --term is untested.
- Applying rules on every change, as the terminal field does, would restart a scan of the whole location per keystroke and could index all of ~/Library from a half-typed `!Library/`.
- A second dialog over Settings (way B) collides with the test harness, whose dialog helpers assume one dialog with the IDs dialog and close (tests/common/mod.rs:358-360).
- `!` means exclude in the search field and bring back in a rule. Without an explicit hint users will read it the wrong way round.
- Index Entire Disk with the first switch on would walk / with no hidden-file skip and no built-in list. On macOS that plausibly includes /System/Volumes/Data, mounted volumes and /dev; inferred, not checked.
- Recents may come up short or empty once Library folders are indexed, because it takes a fixed number of candidates before dropping Library and dot folders (engine.rs:1746-1760, 2983-2985).
- Search results get noisier with everything indexed: a result is hidden by Show Hidden Files only when its own name starts with a dot (engine.rs:2657, 2670), so files inside hidden folders show regardless.
- With git turned off for a location, the Git column, git: searches and ranking by recent commits stop there, and /v1/status reports git_repo false for a repository. Scripts that read git_repo will see a change.
- An older fffinder reading the new settings.json either loses every setting to defaults and sets the file aside, or silently drops the rules on its next save, depending on the shape chosen.
- The manual's and any in-app copy of the built-in folder list can go stale on a fff-search upgrade, since the list is private to the library.
- Changing the type of search_roots or the signatures of set_search_roots, Engine::set_roots, EngineOptions.roots or RootStatus touches examples, the harness and four test files; only one platform compiles locally, and CI runs clippy with -D warnings on three.
- `fff files` and /v1/files have no default cap on rows; with everything indexed they can return millions.
- Re-included macOS folders such as Library/Messages and Library/Containers are protected; without Full Disk Access they read as empty or make macOS ask.
- The example tools cannot click tuple IDs from --do steps, and examples/screenshot.rs loads the real settings, so a picture of the new row can show the owner's own folders unless FFFINDER_CONFIG_DIR points at a scratch folder.
- A hand-edited location or rule in settings.json is shown in Settings but not applied to the index until the next launch or the next change made in Settings, so the dialog could show rules the index does not use.

---

## The full digest

# Change map: Settings, socket, Nushell module and documentation for "index rules per search location"

Read at `the code checkout`, commit `9ee5c9d`, clean tree (rechecked after a pause). Nothing was built, run or written. Paths without a root are relative to that folder. `KIT` = `gpui-component-1.1.0/src`, `BASE` = `gpui-base-1.1.0/src`, `FFF` = `fff-search-0.12.1/src`, all under `~/.cargo/registry/src/index.crates.io-*/`. Every statement was read in the named file unless it says "inferred".

## What matters most

- The whole section is inline in one function, `Finder::show_settings` (`src/finder/dialogs.rs:323-618`). A location row has one control, its remove button. The app has no multi-line text field and no row that opens anywhere, so both are new vocabulary.
- Recommended UI: the row opens in place, one row at a time. The two switches apply at once; the rules field applies on an Apply button. Closed, it adds no height, so the tests that click lower controls keep working.
- On the socket, only `GET /v1/status` lists search locations. No route and no `fff` command adds, removes or changes one, and none lists temporary indexes. The write-up's "routes that list or add locations" overstates what exists.
- Documentation: one section, about fifteen sentences in the manual, one README line and three in-app strings become untrue or incomplete (section 4).
- One test covers the section today. Nine more open Settings and click controls below it without scrolling, so they depend on its height.
- Not run by anyone: the kit's multi-line field inside this dialog, how the zlob walker anchors a rule with a slash, and what a `!` rule can bring back. The hint wording depends on the last two.

## 1. How SEARCH LOCATIONS is built today

### Structure and element IDs

`show_settings` first creates the custom-terminal field and keeps its subscription in `self.dialog_sub` (`dialogs.rs:332-344`; the field is a single `Option<Subscription>`, `src/finder/mod.rs:761`). Then `window.open_dialog(cx, move |dialog, window, cx| …)` (`:346`) builds the dialog; the closure runs on every draw and reads `finder.config.search_roots`, `finder.config.search_apps` and `finder.index_status` (`:351-353`).

Top to bottom the section is: `section("SEARCH LOCATIONS", cx)` (`:441`), a muted 12-point hint (`:443-447`), the bordered box `root_list` (`:359-363`, `:448`), and a button row (`:449-484`).

| ID | Lines | Control | Calls |
| --- | --- | --- | --- |
| `("remove-root", ix)` | 385-394 | ghost, extra-small X, tooltip "Stop indexing this folder" | filters `config.search_roots` by value, then `set_search_roots` |
| `"search-apps"` | 421-427 | small switch on the Applications row (macOS only), tooltip "Find apps in the app folders by name" | `set_search_apps(*on, cx)` |
| `"add-root"` | 452-456 | "Add Folder…" | `prompt_add_root(cx)` (620-639) |
| `"add-disk"` | 457-467 | "Index Entire Disk", shown only while `/` or `C:\` is not listed | `set_search_roots(vec![disk_root.clone()], cx)` |
| `"reset-roots"` | 468-473 | ghost "Reset" | `set_search_roots(config::default_search_roots(), cx)` and `set_search_apps(default)` |
| `"rescan"` | 475-483 | "Rescan" | `rescan(&Rescan, window, cx)` |
| `"settings-done"` | 614-616 | footer "Done" inside `DialogClose` | closes |

A row (`:375-396`) is `h_flex().px(ui(10.)).py(ui(6.)).gap(ui(8.))` with a folder icon, the path (`div().flex_1().truncate()…child(super::tildify(root))`, `:382`), an optional muted 11-point status text and the X. The status text is "indexing… N", "N files, finishing…" or "N files" (`:365-373`), found by `status.iter().find(|s| &s.path == root)`. The row and its texts have no `.id()` and no `.test_support()`, so tests cannot read them; only the buttons can be addressed.

With no locations the box says `No folders are indexed. “This Computer” searches {finds}.` (`:398-407`).

`prompt_add_root` asks for folders (`directories: true, multiple: true, prompt: "Index"`), appends them, calls `roots.dedup()` (adjacent repeats only) and `set_search_roots` (`:620-639`). An error from the chooser is dropped at `:628`, so in `--term` the button does nothing and says nothing.

### The Finder methods behind it (`src/finder/mod.rs`)

- `set_search_roots(&mut self, roots: Vec<PathBuf>, cx)` (`:2679-2687`): stores the list, `settings_changed(cx)`, then `index_search_roots(cx)` unless `disk_access::index_held(cx)`, then `cx.notify()`.
- `index_search_roots` (`:2690-2698`): `engine.set_roots(&roots)` on a background task kept in `roots_task` ("a newer change replaces it", `:709-710`), then `poll_index_status`.
- `poll_index_status` (`:2603-2660`): reads `engine.status()` off the window's thread at once and every 400 ms while anything scans or finishes. When scanning ends it runs the search on screen again, reloads Recents and folder sizes (`:2635-2645`).
- Neighbours: `set_search_apps` (`:2702-2710`), `update_search_settings` (`:2714-2735`), `rescan` (`:2747-2752`), `settings_changed` (`:3574-3588`), `adopt_settings` (`:3591-3649`), and `start_held_index` (`src/finder/disk_access.rs:120-128`).

`Engine::set_roots` keeps an existing index when the path is unchanged (`crates/fffinder-core/src/engine.rs:853-856`). Inferred: once it also compares rules and passes them to the picker, "a rules change rebuilds only that location" falls out of the existing `set_search_roots` path with no new UI plumbing.

### Sizing and scrolling

- The dialog is `.title("Settings").w(ui(600.))` (`dialogs.rs:436-437`) with one child, a `v_flex().gap(ui(10.))`.
- The kit keeps 16 px clear on every side (`KIT/dialog/dialog.rs:715`; `lg: px(16.)` in `BASE/theme_tokens.rs:146-157`). Height is capped at viewport minus 32 (`dialog.rs:744`, `.max_h(max_height)` at `:871`).
- Only the body scrolls (`v_flex().size_full().overflow_y_scrollbar()`, `:917-919`). Title, close button and footer sit outside it (`:891-898`, `:928-952`), so Done is always on screen.
- The app's `ui(n)` multiplies by Settings › Text size (`src/theme.rs:17-21`); the kit's 16 px margins do not. At 110% the content is 10% taller in the same window.
- Real windows open at 1100×700 with a minimum of 850×470 (`src/lib.rs:425`, `:478`), so the cap is 668 or 438 px and Settings always scrolls. Inferred: everything stays reachable by scrolling, at any text size, as long as a new control does not swallow the wheel.
- The "110%" remark is in `fffinder-notes/report/owner.json:40`, which `HANDOVER.md:79-80` points to; HANDOVER itself does not contain it. `tests/controls.rs:3345-3347` already scrolls 60 px at 110% before clicking `nu-text-bigger`.
- Tests are stricter than a user: a click panics unless the target is visible, and it hits the centre of its bounds (`gpui-kit-1.1.0/src/test.rs:152-157`, `:171-173`). The test window's height was not re-measured; older notes say 1536×1080 with a 1048 px cap.
- A dialog opens with the keyboard on its first tab stop (`KIT/root.rs:488-516`), today the first remove button. That is item 1 of "For the owner to decide" in the handover.

### How other sections present the three things asked about

- Multi-line text field: none in the app. Every field is a single-line `InputState::new` (`dialogs.rs:333, 686, 787, 922`; `mod.rs:793, 798, 803`; `volumes.rs:101`; `make.rs:55`; `batch_rename.rs:81`; `inline_rename.rs:90`). The only text field in Settings is `Input::new(input).id("terminal-input").small().font_family(mono)` with a muted hint under it (`dialogs.rs:1371-1385`), applied on every `InputEvent::Change`.
- Switch with an explanation, three forms:
  - `use-nu-env` has a muted line under it with id `nu-env-summary` in a `v_flex().gap(ui(4.))` (`:543-565`).
  - `search-apps` has row text plus a tooltip (`:417-427`).
  - The Search Engine switches have labels only, under one section hint (`:486-491`; built at `:47-118`).
  - `setting_row(title, detail, control, muted)` (`:252-267`) puts a title and a muted detail left of any control.
- A row that opens for more options: none in Settings. The nearest is the terminal menu's "Custom Command" revealing the field with `.when(custom, …)` (`:1371`). Disclosure triangles exist only in the file views, the sidebar tree and group headers (`views.rs:1039-1041`, `sidebar.rs:600-603`, `groups.rs:326-328`).
- Steppers: `choice_stepper` gives `{id}-less`, `{id}-value`, `{id}-more` (`:207-249`); `size_stepper` gives `{id}-smaller`, `{id}-bigger`, `{id}-reset` (`src/finder/preview.rs:728-765`).

## 2. Ways to give a row its options

### Shared facts about the kit's multi-line field (read, not run)

- It exists: `Textarea::new(&Entity<TextareaState>)` (`KIT/input/textarea.rs:12-14, 70`), `TextareaState::new(window, cx)` with `.rows(n)` and `.auto_grow(min, max)` (`BASE/input/base/state.rs:16795, 16812, 16846`).
- `Textarea` has no `.id()`; only `Input` has one (`KIT/input/input.rs:324`). A test needs a wrapper, `div().id(…).child(Textarea::new(&state)).test_support()`, as the kit's own suite does (`gpui-kit-1.1.0/tests/integration/input/textarea.rs:1446`).
- Return inserts a line (`state.rs:2661-2662`). Cmd/Ctrl+Return inserts nothing and emits `InputEvent::PressEnter { secondary: true, .. }` (`:2752-2761`). Escape propagates (`:2817`); inferred: it closes Settings.
- Tab is bound to `IndentInline` (`state.rs:240`). It indents in the plain layout and propagates in the auto-grow layout (`BASE/input/editor/indent.rs:80-85, 319-322`). Inferred: with `.auto_grow(…)` Tab moves on to the next control; with fixed rows the field traps Tab.
- Applying on every change, as the terminal field does, would restart a scan per keystroke. Rules need an explicit apply.

### Wording, in the app's vocabulary

The manual already says "bring back" and "left out" (`docs/manual.md:396`). Switch labels in Settings are positive statements ("Follow symbolic links", "Save indexes on disk").

| Control | Label | Line under it |
| --- | --- | --- |
| Switch for `disable_git`, location not a repository | Index hidden files, ignored files, and cache folders | Off: "Left out: hidden files and folders, files a .gitignore excludes, and folders such as node_modules and Library/Caches." On: "Everything here is indexed except .git folders. The scan takes longer and uses more memory, and git status isn't read here." |
| Same switch, location is a repository | Index files that .gitignore excludes | "Git status and ranking by recent commits stop for this folder." |
| Switch for `.ignore` files, on by default | Follow .ignore files | "Leave out what a .ignore file names." |
| Rules field | Rules, placeholder `!Library/Preferences` | "One rule a line, written as in a .gitignore, from the top of this folder. A rule leaves a folder or file out. Start it with ! to bring back a folder the index skips." |

Two cautions on this wording:

- In the search field `!` excludes (`docs/manual.md:367`); in a rule it brings back. The hint has to say which.
- Once the first switch is on, the dialog cannot tell a repository from a plain folder: `RootStatus.git_repo` is `p.has_git_repo()` (`engine.rs:284`) and discovery is skipped when git is off (`FFF/file_picker.rs:2345-2352`). The "on" line above is written to hold for both.

### Way A: the row opens in place (recommended)

- A ghost, extra-small button `("root-options", ix)` sits before the X. It opens that row's options under it, inside the same box, with `.when(open, …)`. One row is open at a time.
- State lives in the Finder, keyed by path, for example `location_options: Option<{ path, rules: Entity<TextareaState>, _sub }>`, created in the click listener, which has `window` and `cx` like `:332-344`.
- Because only one row is open, the opened controls can take plain names as `terminal-input` does: `root-everything`, `root-ignore-files`, `root-rules` (the wrapper), `root-rules-apply`, and `root-summary` for a muted "everything, 2 rules" note in the closed row.
- Height: nothing when closed. Open, about 200 to 250 px at 100%. That is an estimate from the kit's control heights (small button 24 px, small switch track 16 px: `KIT/button/button.rs:753-756`, `KIT/switch.rs:215`), not a measurement.
- Keyboard: Tab to the opener, Return or Space opens; Tab through the switches into the field; Return is a new line; Cmd+Return or the Apply button applies.
- The opener becomes the dialog's first tab stop, so Return right after opening Settings would open row 0 instead of removing it.

### Way B: a second dialog per row

- The row gets `("root-rules-button", ix)`, which opens "Index Rules" over Settings with the field focused and Cancel and Save in the footer, like Rename and Go to Folder (`dialogs.rs:697-740`). IDs: `rules-input`, `rules-everything`, `rules-ignore-files`, `rules-cancel`, `rules-save`.
- Height in Settings: none, ever. Cancel gives a clean way to discard.
- The kit stacks dialogs (`KIT/root.rs:376-394, 567`), but the app never does today.
- The harness assumes one dialog: `ui.close_dialog()` is `click_in("dialog", "close")` (`tests/common/mod.rs:358-360`) and both layers would carry those IDs.
- Return in the field cannot be Save: the dialog passes a secondary Enter on instead of confirming (`KIT/dialog/dialog.rs:846-850`).

### Way C: a menu button per row plus one shared field

- The row gets a small outline button with a caret, `("root-index", ix)`, labelled with the summary, exactly like `terminal-app` (`dialogs.rs:1290-1341`). Its menu has checked items for the two switches and "Edit Rules…", which reveals one field under the list as "Custom Command" does.
- Tests can use `ui.menu_labels()` and `ui.click_menu_item(…)` (`tests/common/mod.rs:877-929`). Height: none until the field shows.
- A menu item has no room for the sentence that says what the first switch costs, and a home-folder rescan is then one unexplained click away.

### While an index is rebuilt (all three)

- Read: the row's text comes from `index_status`, polled as described in section 1.
- Inferred: after a change the row counts up from "indexing… 0", then "finishing…", then "N files". Other rows keep their counts if the engine keeps their indexes. Controls stay live, and a further change replaces `roots_task`.
- Not known: whether searches of that location use the old index until the new scan ends. That is the engine's design.
- If the engine refuses a location, `set_roots` only logs (`engine.rs:864`) and the row shows no status at all. A bad rule needs a visible error on the row.

### Choice

Way A. It is the only one that keeps the explanation beside each switch, as the write-up asks. It adds no height while closed, so no existing test has to scroll. It avoids stacked dialogs, and its opened controls can use plain names that the example tools can click. Keep the section hint at `:443-447` to one line, or measure first: that line is always visible.

Three things to settle with it:

- Fold in de-duplication by path. `roots.dedup()` leaves duplicates, and two rows for one path with different rules would be meaningless.
- Decide what a nested location shows. `normalize_roots` drops a folder inside another location (`engine.rs:4325-4327`), so its options would do nothing.
- Index Entire Disk and Reset replace the whole list (`dialogs.rs:464, 470`) and would discard rules without asking.

## 3. Every route, command and document that names or lists search locations

| Where | Today | Must gain |
| --- | --- | --- |
| `GET /v1/status` (`src/server/mod.rs:343-364`) | `roots: [{path, scanning, finishing, files, dirs, git_repo}]` from `engine.status()`, search locations only | each row's rules, read-only and additive |
| `GET /v1/files`, `/v1/dirs` (`:441-459`) | each row carries `root`; no default cap on rows | nothing in the shape; the doc sentence gains "under each location's rules" |
| `GET /v1/find`, `/v1/search` (`scope`, `:375-383`) | a plain absolute path; outside every location the engine makes a temporary index (`engine.rs:1244-1276`, at most 3, `:37`) | nothing in the request; the doc says which index and rules answer |
| `GET /v1/watch` (`:513-573`) | "Glob relative to each search location" | at most a note that events follow what the index holds |
| `/v1/selection`, `/v1/show`, `/v1/open` | do not name locations | nothing |
| `src/server/client.rs` | `status()` is used only to see whether a server answers (`:129-136`) | nothing |
| `nu/fff.nu` `fff status` (`:279-283`) | passes `roots` through | its comment and the manual row mention rules |
| `nu/fff.nu` `fff files`, `fff dirs`, `fff find`, `fff search` | fixed columns; `--scope`, `--here` | nothing |
| `docs/protocol.md` | status example `:45-53`, text `:55`, `root` at `:75`, `scope` at `:91`, watch at `:99` | the new keys in the example and a paragraph defining them |
| `docs/manual.md` | `:1177` (`fff status`), `:1205` (endpoint list), `:1093` (`search_roots`), `:795` (term mode) | see section 4 |

Nothing adds, removes or sets a location over the socket. The route table is `mod.rs:295-319`, `UiRequest` has only Selection, Show and Open (`:28-45`), and the fifteen exported `fff` commands are pick, gui, find, files, dirs, search, status, watch, selection, show, open, insert, cd, edit and keybindings. Temporary indexes are not listed anywhere, since `Engine::status` covers roots only (`engine.rs:964-970`).

So the only compatibility that exists to keep is `settings.json` with plain paths, plus the plain `scope` parameter, which does not change.

### JSON shape

Use the same key names in `settings.json` and in a status row, so a row is a settings entry plus status. The names below are suggestions:

```json
{"path": "/Users/me", "rules": ["!Library/Preferences", "Movies/Cache/"],
 "hidden_and_ignored": false, "ignore_files": true,
 "scanning": false, "finishing": false, "files": 264824, "dirs": 40122, "git_repo": false}
```

- Always send the three keys in a status row, so Nushell tables keep their columns. `PROTOCOL` stays 1 (`mod.rs:22`); the document already calls the protocol experimental (`docs/protocol.md:5`).
- `git_repo` will read false for a repository whose git handling is off.
- In `settings.json` a location with today's rules must be written as a plain string, so an untouched file stays as 0.6.0 writes it.

There are two ways to hold the rules in `settings.json`, with different failure modes for an older fffinder:

- Objects mixed into `search_roots`. An older fffinder fails to parse the file, falls back to defaults for everything, and its first save moves the file to `settings.bad.json` (`crates/fffinder-core/src/config.rs:668-670, 681-683, 854-866`).
- A separate map keyed by path. An older fffinder reads the file, indexes with today's rules, and drops the map at its next save, because a save round-trips through `Config`. The new field must be added to the `shared:` list of `settings_by_scope!` (`:648-655`).

### If rules should be settable from scripts

That is a new capability, not a follow-on:

- a `POST` route (the module's `request` helper only does GET and POST, `fff.nu:44-75`);
- its path added to the 405 list (`mod.rs:310-317`);
- a new `UiRequest` variant handled in `handle_request` (`src/lib.rs:247`), because settings are saved through the window process's `Settings` entity (`src/settings.rs:112-143`) while the server thread holds only the engine and a sender (`mod.rs:97-101`);
- a body that takes either a plain path or the object.

Recommended for a first cut: read-only in `/v1/status`.

## 4. The manual and the texts that stop being true

"What the index skips" as it stands (`docs/manual.md:392-400`):

> ### What the index skips
>
> fff-search decides what goes into the index, and no setting changes it:
>
> - Hidden files and folders, unless the search location is itself a git repository. This keeps caches and configuration such as `~/.cache` out of a home folder index. Show Hidden Files also applies to search results, but it can't bring back files the index left out.
> - Files a repository's `.gitignore` excludes.
> - Outside git repositories, build and cache folders such as `node_modules`, `target/debug`, `.cargo/registry`, and, on macOS, `~/Library/Caches` and `~/Library/Application Support`.
>
> A folder outside every search location gets its own temporary index when you search it, so a git repository searched that way includes its hidden files.

The heading is linked from `docs/manual.md:273`, `:316` and `README.md:106`; keep it or change all three.

The built-in list (`FFF/ignore.rs:5-65`) has 14 macOS entries, 15 on every system plus `.local/state` off Windows, and 6 on Windows. The manual names two of the macOS ones, as the write-up says. The list is `pub(crate)`, so the manual and any in-app list are hand copies that can go stale on a library upgrade.

### `docs/manual.md`

| Line | Sentence, in short | Status |
| --- | --- | --- |
| 394 | "no setting changes it" | untrue |
| 396-398 | the three bullets | become the defaults; the folder list is incomplete |
| 400 | a folder outside every location gets a temporary index | incomplete: say which rules it uses, and that a folder inside a location never gets one |
| 316 | "Searches find hidden files only when the search location is itself a git repository" | untrue |
| 273 | folders the index skips show `--` for size | depends on the location's rules |
| 130, 348 | temporary index sentences | incomplete in the same way as 400 |
| 390 | saved index, 310,000 files, 3 seconds | incomplete: figures are for the usual rules; an index saved under other rules is not used |
| 404 | Recents shows files "from the search locations" | incomplete: files under `Library` or a dot folder never show (`engine.rs:2983-2985`) |
| 764 | a chooser indexes every search location each time | incomplete: with each location's rules, so it takes longer |
| 795 | add search locations to settings.json in `--term` | incomplete: must show how a location with rules is written |
| 1013 | "Changes apply and save right away." | untrue for the rules field if it has Apply |
| 1017 | what a row shows; "The X button stops indexing" | incomplete: the row's options |
| 1021-1023 | Add Folder…, Index Entire Disk, Reset | incomplete: which rules the new location gets; both of the last two drop rules |
| 1045 | the first five switches rebuild every index | incomplete: a rules change rebuilds one location |
| 1093 | `search_roots`: "Folders indexed for "This Computer" searches." | incomplete: the shape with rules |
| 1177, 1205 | `fff status`; the endpoint list | incomplete if status gains rules or a route is added |
| 1217 | saved index "about 25 MB for 260,000 files" | incomplete in the same way as 390 |

### `README.md`

- `:106`, under Limits: "The index skips some files: hidden files, files in `.gitignore`, and folders such as `node_modules`." It becomes a default that Settings changes.

### In-app texts

- `src/finder/dialogs.rs:1135`, the Search Syntax footer: "Hidden files are only indexed inside git repositories." Untrue. The guide says this dialog mirrors the manual.
- `dialogs.rs:462`, the Index Entire Disk tooltip: "Search everything; the first scan takes longer and uses more memory". "Search everything" is already untrue today, since `/` is not a repository, and reads worse beside a real switch.
- `dialogs.rs:446`, the section hint: still true; it is the place for one sentence on what a location leaves out.
- `src/finder/mod.rs:5220, 5223`, No Results: "Try a different name or search location." Still true but incomplete for the owner's case; unit tests pin both strings at `:5586` and `:5641`.

## 5. Tests

### Today

- `tests/controls.rs::settings_dialog_controls` (`:3235-3310`) is the only test of the section. It clicks:
  - `add-root`, answers the path prompt with the fixture's `Projects`, and expects `[fx.dir, projects]`;
  - `("remove-root", 1usize)`;
  - `add-disk` and `reset-roots` without settling, putting the fixture back each time through `f.set_search_roots`;
  - `rescan`, and `settings-done`, Escape and the close button;
  - `show-hidden` and the three appearance buttons, which belong to other sections.
- `tests/controls.rs::the_index_status_is_read_in_the_background` (`:2569-2591`) calls `engine.set_roots(&[])` and dispatches Rescan.
- `tests/folder_tree.rs::indexing_waits_for_full_disk_access` (`:972-1010`) checks that `set_search_roots` waits while indexing is held.
- Every UI test calls `f.set_search_roots(vec![root], cx)` on open (`tests/common/mod.rs:229-237`).
- Core: `config.rs` tests `upgrades_old_settings_once` (`:1237-1266`, plain-path JSON), `round_trips`, `tolerates_partial_files`.
- Socket: `tests/server.rs:103` (one root in status), `:152` (`root` of a file row); `tests/nu_module.rs:243` (`fff status | get files`).
- `tests/settings_file.rs` has nothing on search locations.
- Not committed: `return_in_settings_closes_it_and_removes_no_search_location` in `fffinder-notes/merge-0.6.0/for-the-owner/zz_optional_fixes.rs`. Its patch touches `show_settings` at the same two places a row redesign does.

Tests that open Settings and click below the section without scrolling, so they depend on its height:

- `settings_search_engine` (`tests/controls.rs:3360`)
- `settings_terminal_choice` (`:3410`)
- `settings_nu_choice` (`:3528`)
- `what_waited_for_a_nu_runs_with_the_one_chosen_in_settings` (`:3600`)
- `nushell_colors_and_editor` (Settings at `:5686`)
- `settings_text_sizes` (`:3313`, which scrolls 60 px at 110%)
- `tests/settings.rs:153` and `:185`
- `tests/finder.rs:2771`

`tests/folder_tree.rs:605-606` scrolls 2000 px first and is safe.

### Needed on the UI side

Place them beside `settings_dialog_controls`.

1. A row opens its options and a second row's opener closes the first; the switches report their state through `ui.snapshot(id).checked()`.
2. The first switch brings in a hidden file and a `node_modules` file. The fixture already has `.secret`; wait with `engine.wait_ready(…)` as `settings_search_engine` does (`:3372`). A second location keeps its count.
3. A typed rule applies only on Apply or Cmd+Return, not while typing. `!node_modules` brings a file back and `Projects/` leaves one out.
4. Return in the field adds a line and leaves Settings open; Tab leaves the field.
5. Add Folder… gives the usual rules and refuses a path already listed. Reset and Index Entire Disk give the usual rules.
6. The closed row's summary note is readable; it needs `.aria_label(…)` and `.test_support()`.
7. Rules changed in one tab's Settings show in another tab, in the style of `tests/settings.rs`.
8. With a row open at 110%, `nu-text-bigger` is still clickable after the scroll that test already does.
9. Socket and module: a status row carries the rules; `fff status | get roots.0.rules` in `tests/nu_module.rs`.

The example tools' `click:` step takes a name only (`examples/screenshot.rs:301`, `examples/drive.rs:64`), so tuple IDs cannot be clicked from `--do`. `examples/screenshot.rs` also loads the real settings (`:124-126`); point `FFFINDER_CONFIG_DIR` at a scratch folder for pictures, as `scripts/screenshots.nu:46` does.

## 6. House rules that bind (`fffinder-notes/GUIDE.md`)

- House style (`:77-97`):
  - Match the code around: tuple IDs for per-row controls; a setter that stores, calls `settings_changed`, does engine work on a task field and ends with `cx.notify()`.
  - Comments say why.
  - Smallest change, no new dependencies unless the brief calls for one. The zlob feature is called for; the kit's Textarea is already a dependency.
  - Nothing slow on the window's thread. The dialog closure runs every draw, so no `is_dir()` or `.git` check in it.
  - Text follows the manual's wording.
- Other platforms (`:88-94`): when a signature or type changes, grep every use. For `search_roots`, `set_search_roots`, `Engine::set_roots`, `EngineOptions.roots` and `RootStatus` those are:
  - `src/lib.rs:83-91`
  - `src/finder/dialogs.rs:351, 392, 464, 470, 630`
  - `src/finder/mod.rs:2679-2694`, the four `EngineOptions` in its tests (`:5303-5407`) and the `RootStatus` literal at `:5732`
  - `examples/drive.rs:28`, `examples/screenshot.rs:126`, `examples/terminals.rs:35`
  - `tests/common/mod.rs:168, 232, 292-293`
  - `tests/controls.rs:2584, 3274-3298`
  - `tests/folder_tree.rs:977-1003`
  - `tests/server.rs:46`, `tests/nu_module.rs:198`
  - `config.rs:711`
- The built-in list differs per system, so the manual's list is per system.
- The `term` feature (`:95-97`): nothing in `src/term/` shows or changes Settings. It only refuses file dialogs (`src/term/platform.rs:130-137, 235-240`). Run clippy with `--features term` if a signature it reaches changes.
- Tests (`:99-112`): a test that fails before the change; sentence names in snake case; real clicks and keys; no sleeps; new tests beside related ones.
- Looking at the window (`:114-145`): pictures in light and dark for anything visible. `shot.sh` holds cloud paths, so use `cargo run --example screenshot -- out.png --settings`.
- Documentation (`:147-155`): update the manual in its voice and check its tables; README only at `:106`; keep the Search Syntax dialog and the manual the same; do not edit `CHANGELOG.md`. The entry goes in the commit message.
- The commit (`:157-172`): one commit per improvement, default identity, lowercase imperative summary of at most 72 characters, a body, a `Changelog (Added|Changed|Fixed):` paragraph and the co-author line.
- From the handover (`merge-0.6.0/HANDOVER.md:137-145`): a new branch off `search-ui-polish`; no pull request or issue upstream unless asked; plain pushes; notes on the notes branch; the writer-then-skeptical-reviewer pairing.

## Not found, not checked

- The zlob crate's source is not in the registry, so its rule semantics were read only from its documentation page, which says the rules use `.gitignore` syntax and nothing more.
- The test window's height and the room left under each control were not measured.
- The Textarea was not tried in a dialog: wheel chaining inside the scrolling body, Tab, and multi-line paste in `--term` (`src/term/window.rs:168` inserts pasted text as text).
