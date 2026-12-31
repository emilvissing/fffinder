# The skeptic's check of fffinder's side

Research for `briefs/index-rules-per-location.json`, read-only, 30 Dec 2026, on the owner's Mac. Reader: `check:fffinder`. Nothing here was built or run.

## What the checked facts mean for the plan

- Add a step before step 1: pin today's index contents with tests on the current walker. Cases: a hidden file and folder in a location without git; a nested repository's .gitignore under such a location; a .gitignore in a folder that is in no repository (not applied today); a `node_modules` and a `target/debug` two levels down; a `.ignore` file; a location inside a repository. Without these, 'run the whole suite on zlob first' shows nothing about the index, because no test looks at it.
- Step 1 needs a prerequisite the write-up denies: a `zig` on PATH on every build machine (this Mac, the three CI systems, the dist runners for six targets), because fff-search's build script probes for it even though zlob links a prebuilt library. Add the install to ci.yml and to the dist setup, and Zig to the build requirements in README.md:39 and docs/manual.md:1256. `default-features = false, features = ["zlob", "libgit2"]` is right: with both walker features on, zlob wins anyway and the `ignore` crate would only be dead weight (fff-search src/walk/mod.rs:11-19).
- Drop from step 1 'look at #982 and #874 first': 0.12.1 has a regression test for each (fff-search src/walk/mod.rs:273-396). Replace it with the comparison of index contents on a real home folder under both walkers, and with runs of the rule semantics, since the library ships no test of `extra_ignore`.
- Expect the switch alone to change indexes, before any rule exists: built-in entries with a slash stop applying below the top of a location, and stray .gitignore files start applying. Decide whether fffinder compensates with its own rules. A location such as /Users or / would take in every user's Library folders by default, so the owner's own example needs no bring-back rule there and needs leave-out rules instead.
- Step 2: choose the settings shape before any code, with these verified facts. Objects inside search_roots: every build from v0.3.0 on reads defaults and sets the file aside at its first navigation, and the 0.5.1 app in /Applications on this Mac is what `fff pick` starts; writing a plain string for a location with default rules keeps the file readable by old builds until the first rule is set. A sibling field: old builds drop it at their first navigation, silently, and the macro in config.rs must list it. A file of its own beside settings.json: old builds never touch it, and there is precedent (folder views and window.json have their own files, handled by the same Settings entity in src/settings.rs), at the price of a second load, save and reread path. Whatever is chosen, do not name the core type `Location`: src/model.rs:9 has one.
- Add to the engine work, all in crates/fffinder-core/src/engine.rs, none named in the write-up: RootIndex must carry its rules (seventh field, five test literals); set_roots must compare them (:853-856); RootIndex::start must call `new_with_shared_state_and_ignore_options` (:88); set_search_settings must rebuild with the rules in both branches (:940-946); the three Key::new sites must agree (:113, :880, :896); a replaced index should be cancelled so that only its walk is wasted; and failures need a way out to the window (:864, :1271-1274).
- Step 3 stands and has a second reason beside the next launch: the saver thread of a replaced index writes under its key when its scan ends. Keep the key for default rules byte-identical to today's (append nothing), so 0.6.0's saved files stay usable and a 0.6.0 process does not delete them; the first scan corrects what the walker changed. Mind the launch order: if Engine::new starts the locations with default rules and the rules are applied in a second call, keep_saved deletes the rule-keyed files at every launch. Pass no roots to Engine::new in that case, as the Full Disk Access path already does (src/lib.rs:83-92, engine.rs:837-841).
- The test 'two locations with different rules keep them apart' is only possible for locations that do not contain one another, since normalize_roots drops the inner one. Either state that in Settings for a nested row or change the engine, which is a larger job (the same files indexed twice and merged).
- The test 'changing a location's rules rebuilds its index and the search on screen follows' needs window work: rerun the search after set_roots returns, as update_search_settings does (src/finder/mod.rs:2726-2731). The status poll misses a scan that ends before its first read, which every test fixture's does. Do not count a rescan in Changes from set_roots: `Ui::reindex` (tests/common/mod.rs:286-295, used 24 times in tests/finder.rs) relies on it not being counted.
- Apply a rules change on an explicit action, not on each keystroke or toggle: every change costs a full walk that cannot be stopped, a saver thread and, unless cancelled, a pass over every file; and two quick calls to set_roots have no fixed order. This changes the manual's 'Changes apply and save right away' (docs/manual.md:1013) for this one control.
- Step 4 shrinks to almost nothing. No route or command adds a location, so nothing 'follows' there. What remains: optionally show each location's rules in the rows of GET /v1/status (three RootStatus literals, the json in src/server/mod.rs:355-362, the example in docs/protocol.md:45-52; `fff status` passes new fields through unchanged), and note that `git_repo` reads false for a repository with git turned off. Setting rules from scripts would be a new route and a new UiRequest; leave it out unless the owner asks. Temporary indexes keep the library's defaults unless decided otherwise; with a location that failed to start, a search inside it would quietly get one.
- Step 5's list of texts is longer than the write-up's: README.md:106; docs/manual.md:273, 316, 390, 392-400, 1013, 1015-1024, 1045, 1093, 1177; the hint, tooltip and footer in src/finder/dialogs.rs:446, :462, :1135. Correct 'itself a git repository' to 'at or inside a repository' while there, and say that `!` means leave out in the search field and bring back in a rule. Any printed copy of the built-in list should be backed by a behavioural test, since the list is private to the library.
- Word the Settings controls after the three states the library really has (fff-search src/walk/zlob.rs:36-64): a location outside git (hidden entries and the built-in list skipped, rules can add to or take from the list); a location in a repository (hidden entries in, no built-in list, the repository's ignore rules apply); git turned off (everything but `.git` and what `.ignore` files exclude, and no Git column, `git:` filter or recent-commit ranking for that location). A bring-back rule cannot reach dot-name entries in the first state.
- Deal with Recents before or with this work: once Library folders are indexed, its fixed cut of 4,000 candidates per location is taken before the Library and dot-name filter (engine.rs:1746-1760). The brief fffinder-notes/briefs/recents-walk-index.json already covers it.
- Settings layout: keep the new controls collapsed by default so nothing below the section moves (tests click those controls unscrolled); give the row and its controls IDs (a Textarea needs a wrapper element with an ID and test support); add a second subscription slot beside `dialog_sub`; settle handover decision 1 first, because its patch and the row redesign change the same function.
- Before working with the new settings format on this Mac, set $env.FFFINDER_BIN to the repository's build or replace /Applications/fffinder.app (0.5.1): otherwise the `fff` commands that open a chooser start the old app on the same settings.json.

## Where two readers contradict each other

- What a `!` rule can override. The UI part concludes from fff's README ('applies these rules before on-disk ignore rules') that a rule may not bring back what a .gitignore excludes; the engine part leaves the same point open. Neither is proven. zlob 1.8.4's source, as read on docs.rs, points the other way from the UI part: the caller's rules are checked first and their answer is returned, so they outrank on-disk rules; the last matching rule wins; a file cannot be brought back while a folder above it is excluded. Treat the UI part's conclusion as probably wrong and run it. Both parts are right that in a location without git a rule cannot bring back anything under a dot name as far as the watcher goes (fff-search src/walk/mod.rs:52-64), and that only the git-off switch is sure to.
- How many EngineOptions literals an API change touches. The engine part gives 62 literals and 54 with `vec![..]` in its facts, then '56 literal edits' in its open question. 62 and 54 are right; 56 matches nothing. Changing the type of `roots` touches 60; adding a field to EngineOptions touches all 62 (it has no Default); a setter beside set_roots touches none.
- Which older builds can do what. The engine part's risk 'an older fffinder ... deletes saved index files' reads as covering every older build, while its settings facts date the set-aside to v0.3.0. They are two different sets: the settings file concerns every build from v0.3.0 on (v0.2.0 overwrites without a copy); the indexes folder concerns only 0.6.0, the first release with saved indexes. The UI part does not separate them either.
- Zig. The engine part says any build with the zlob feature needs a zig that can be started; the UI part reports two version texts in the pinned crate (0.17.1 or newer in README.md:6, 0.16.0 in src/lib.rs:9). These do not conflict and neither version matters to fff-search's build script, which checks only that `zig version` can be spawned. zlob's page says its prebuilt libraries need no Zig and that compiling it from source needs 0.17.1 or newer. The write-up is right about zlob and wrong about the build as a whole; the engine part is the one to follow.
- Line numbers only: the `format!("!**/{dir}/")` line is fff-search src/ignore.rs:73 (the UI part says 72); SKIP_HIDDEN is set at src/walk/zlob.rs:44-46 (the UI part says 45-47).

## What nobody answered

- Nothing has been built or run with the zlob feature, here or by the readers. Not known: whether fffinder links with zlob's prebuilt library on macOS, Linux and Windows (fff-search's build script adds msvcrt, ucrt and vcruntime link lines for MSVC), whether the 885 tests pass, and what scan time and memory become.
- How a zig gets onto every build machine: this Mac has none; ci.yml (macos-latest, ubuntu-24.04, windows-latest) and dist-workspace.toml (six targets, only apt dependencies listed, two custom runners) install none; whether the hosted runner images carry one was not checked. Anyone building from source, including `cargo binstall --git` falling back to a build, would need it too.
- A comparison of what the two walkers put in the index under default rules. No fffinder test pins it, so the suite cannot show it. Expected differences, from zlob's source and documentation and not from a run: built-in entries that contain a slash apply only at the top of the location; `.gitignore` files outside any repository are honoured; ignore files above the location are not inherited (zlob has a separate GITIGNORE_PARENTS flag that fff-search does not set, where the ignore crate reads parents by default).
- Whether the library's rule options work at all in practice. The pinned crate has no test of `extra_ignore` or of `disable_ignore_files` anywhere (grep over its src, tests and benches), and one test of `disable_git`, at the level of the walk only (src/walk/mod.rs:399-465). The watcher paths that use the options are untested there. fffinder would be the first to exercise `!Library/Preferences`.
- The exact rule semantics, each to be run on zlob: does `!Library/Preferences` bring the folder back in a home location; does it need a trailing slash or its files named; can any rule bring back a dot-name entry during the walk; do extra rules outrank a .gitignore and a .ignore; what does a rule with a leading slash, with `**`, or with a trailing space do; can any rule make `extra_ignore` fail.
- What 'the rules of today' means once the walker has changed. If the built-in list is anchored under zlob, a location added with no rules no longer behaves as 0.6.0 does. Either that is accepted and documented, or fffinder passes its own `**/`-prefixed copy of the list as extra rules to keep 0.6.0's behaviour, which means a hand copy of a private list.
- What the owner means by 'all relevant files': do hidden files and files a .gitignore excludes count? If yes, only the git-off switch delivers it and rules become the way to leave things out again; if no, bring-back rules for the non-hidden built-in folders are the main control. Also whether the owner's location is the home folder or /Users, which decides whether the built-in Library entries still apply after the switch.
- Owner decisions the readers listed and nobody can answer from source: the shape in settings.json (objects in search_roots, a sibling field, or a file of its own); how a rules change is applied (an explicit button or on every edit); what a location inside another one gets; what Index Entire Disk and Reset do with rules; whether scripts may set rules; which rules a temporary index gets; and handover decision 1, whose pending patch changes the same function.
- How a location that failed, or whose index came out empty, is shown. Today there is no channel: set_roots returns nothing, RootStatus has no error field, and outside --term fffinder installs no logger, so the warning is not even written anywhere (not checked: whether GPUI Kit installs one).
- The cost of indexed Library folders on a real home: file count, scan time, memory, saved index size, how often the 1,024-file overflow forces a full rescan, and whether the pass that reads every file to flag binaries (about 3 minutes for 310,000 files per the manual) repeats after each rescan.
- How much room the Settings dialog has left in the test window at 100% and 110% since GPUI Kit 1.1; no reader measured it, and several tests click controls below the section without scrolling.
- Whether Tab leaves an auto-grow text area, whether the wheel scrolls the dialog over it, and how multi-line paste behaves in --term; none was run.
- What re-included protected folders (Library/Messages, Library/Containers) do without Full Disk Access; and what an index of / with git turned off walks into (other volumes, /System/Volumes/Data); both inferred by the readers, neither checked.
- Whether the guide's rule 'Do not edit CHANGELOG.md' (fffinder-notes/GUIDE.md:154) and its Claude-Session trailer still apply to work done on one branch on this Mac; the handover says to start this on a new branch off search-ui-polish.

## Each claim checked

### HOLDS: A search location in the settings is a bare path: `pub search_roots: Vec<PathBuf>` on Config, container attribute `#[serde(default)]`; nothing else about a location is stored.

- Reader: fffinder-engine
- Correction: As stated. Two additions for the builders. (1) The `settings_by_scope!` macro destructures every Config field with no `..`, so any new Config field (a sibling rules field, say) does not compile until it is listed under `shared:` or `own:`. (2) `search_roots` is under `shared:` and is compared as one value, so two tabs or processes changing different rows at once are last-writer-wins for the whole list.
- Evidence: crates/fffinder-core/src/config.rs:203-207; same file :597-600 (comment), :636 `let Config { $($shared: _,)* $($own: _,)* } = after;`, :648-655 (`shared: search_roots, search_apps, favorites, ...`), :620-626 (`if before.$shared != after.$shared { self.$shared.clone_from(&after.$shared); }`).

### HOLDS: Any parse failure of settings.json, such as an object where a path string is expected, makes Config::read_from return None and Config::load_from use Config::default(). The file is not touched at that point.

- Reader: fffinder-engine
- Correction: The code path is as stated. The type-error case is not covered by any test: the existing tests feed a syntax error (`{ a typo`). That an object in place of a path string fails the whole parse follows from serde (PathBuf reads from a string only; one field's error fails the struct); it was not run. A running app that rereads a file it cannot parse keeps its settings as they are.
- Evidence: crates/fffinder-core/src/config.rs:668-670 (`Self::read_from(path).unwrap_or_default()`), :681-699 (`let mut config: Config = serde_json::from_str(&text).ok()?;`; the only write inside it, :693-697, comes after a successful parse); tests at :1054-1078 and :1134-1146; src/settings.rs:149-161 (`let Some(file) = Config::read_from(&config_path()) else { return; };`).

### HOLDS: At the next settings write an unreadable settings.json is renamed to settings.bad.json (settings.bad-2.json and so on) and replaced by the in-memory settings. This exists since v0.3.0; v0.2.0 overwrote the file without keeping it.

- Reader: fffinder-engine
- Correction: As stated. When that write comes matters: every navigation sets `last_folder` and publishes it, and the settings are written 400 ms later or at quit. So an older build that opens a window (a --pick chooser, --term, or the app itself) on a file it cannot parse sets it aside almost at once, and writes defaults plus that one folder. A launch that only hands over to a running window loads the settings and exits without writing. Tests and the example tools turn writing off.
- Evidence: crates/fffinder-core/src/config.rs:854-866 and :873-891; `git show v0.3.0:crates/fffinder-core/src/config.rs` lines 784-797 and 803-822; `git show v0.2.0:crates/fffinder-core/src/config.rs` lines 405-409 and 462-470; src/finder/mod.rs:1382-1385 (`self.config.last_folder = Some(folder.to_path_buf()); self.settings_changed(cx);`); src/settings.rs:18 (SAVE_DELAY 400 ms), :112-143, :195-201; src/lib.rs:43-60; `git show v0.5.1:src/finder/mod.rs` line 919 (same last_folder write).

### HOLDS: (inferred) Unknown fields in settings.json are accepted, and a write re-serialises the whole Config, so an older build drops a field it does not know at its first write and keeps the rest.

- Reader: fffinder-engine
- Correction: Holds by reading the code; not run. There is no `deny_unknown_fields`, `flatten` or `untagged` in crates, src, tests or examples. Every write path serialises a whole Config: save_changes reads the file into a Config, takes the changed fields and writes that Config back; read_from itself writes after a one-time upgrade. Since an older build's first write is its first navigation, a sibling rules field would be gone from the file within a moment of an older build opening a window; the newer app would then find default rules at its next launch or new tab.
- Evidence: git grep for deny_unknown_fields, serde(flatten) and serde(untagged) over crates, src, tests, examples: no match. crates/fffinder-core/src/config.rs:832-835 (`serde_json::to_string_pretty(self)`), :854-859 (`file.take_changes(before, after); file.save_to(path)`), :693-697.

### HOLDS: EngineOptions has five fields and no Default, and is built by struct literal in 62 places: 51 in engine.rs tests, 4 in src/finder/mod.rs tests, 3 in tests/, 3 in examples/, 1 in src/lib.rs. 54 of them give `roots` as a `vec![..]` of PathBuf.

- Reader: fffinder-engine
- Correction: Counts confirmed. The other 8 literals: 2 `Vec::new()` (engine.rs:5590, :9798), 2 shorthand `roots,` (engine.rs:8895, :8994), 4 fed from the settings (src/lib.rs:84-87, examples/drive.rs:28, examples/screenshot.rs:126, examples/terminals.rs:35). The figure '56 literal edits' in the same reader's open question matches none of these. Correct figures: changing the type of `roots` touches 60 literals; adding any field to EngineOptions touches all 62, because there is no Default to fall back on; a second setter beside set_roots touches none.
- Evidence: crates/fffinder-core/src/engine.rs:48-61. `git grep -c 'Engine::new(EngineOptions {'`: crates/fffinder-core/src/engine.rs 51, src/finder/mod.rs 4, src/lib.rs 1, examples/drive.rs 1, examples/screenshot.rs 1, examples/terminals.rs 1, tests/common/mod.rs 1, tests/nu_module.rs 1, tests/server.rs 1. An awk pass over the `roots` line of each literal: 54 `vec![`, 2 `Vec::new()`, 2 `roots,`, 4 other.

### HOLDS: RootIndex has six fields and is built in one production place and five test literals; RootIndex::start is called in two places; the workspace constructs a FilePicker in exactly two places.

- Reader: fffinder-engine
- Correction: As stated. A rules or key field kept on RootIndex becomes a seventh field in the five test literals.
- Evidence: crates/fffinder-core/src/engine.rs:63-78 (path, canonical, picker, saved, watches, followed); literals at :94, :4446, :4467, :4533, :9489, :9575; `RootIndex::start(` at :857 and :1263; `FilePicker::new_with_shared_state(` at :88; `FilePicker::new_from_snapshot(` at crates/fffinder-core/src/saved_index.rs:148.

### HOLDS: Engine::set_roots keeps an existing index when its path equals the wanted path and compares nothing else.

- Reader: fffinder-engine
- Correction: As stated. The comparison is made against the normalised list, and set_roots does not touch the temporary indexes.
- Evidence: crates/fffinder-core/src/engine.rs:846-869: `let roots = normalize_roots(roots); let settings = self.search_settings(); self.keep_saved(&roots, &settings); ... if let Some(existing) = indexes.roots.iter().find(|r| &r.path == root) { keep.push(existing.clone()); continue; } match RootIndex::start(root, &self.frecency, self.watch, &settings) { ... Err(err) => log::warn!("{err}"), } ... indexes.roots = keep;`

### HOLDS: set_roots drops replaced or removed indexes without cancelling them, while Engine::drop cancels each picker; the library's walk takes no cancel flag.

- Reader: fffinder-engine
- Correction: As stated, and costlier than it reads. The library's scan job holds its own strong handle to the picker, so a replaced index is not freed when fffinder lets go of it: its walk runs to the end, the result is committed, the pass that reads every file to flag binaries runs, and a watcher is installed, before the last handle goes. Calling `picker.cancel()` on a replaced index would make the job discard its result right after the walk (`signals.owns` fails), which skips the binary pass and the watcher. The walk itself cannot be stopped.
- Evidence: crates/fffinder-core/src/engine.rs:867 and :2555-2562. ~/.cargo/registry/src/index.crates.io-*/fff-search-0.12.1/src/scan.rs:33-38 (`fn owns ... && !self.cancelled.load(...)`), :60-76 (ScanJob holds `shared_picker: SharedFilePicker`), :245-251 (`if !signals.owns(picker) { info!("picker replaced between walk and commit, discarding scan"); return; }`), :308-349. Same crate src/file_picker.rs:2208-2210 and :2287-2296; src/walk/zlob.rs:27-35 and src/walk/ripgrep.rs:14-22 (no cancel parameter, and the visitor at zlob.rs:85-188 never reads the flag).

### HOLDS: normalize_roots drops a location that is not a directory and a location that lies inside another one, so a nested location's own rules would never apply.

- Reader: fffinder-engine
- Correction: As stated. It also drops an exact duplicate, and it compares paths as written (no symlinks resolved).
- Evidence: crates/fffinder-core/src/engine.rs:4318-4332 (`if !root.is_dir() { continue; } if out.iter().any(|r| root.starts_with(r)) { continue; } out.retain(|r| !r.starts_with(&root)); out.push(root);`); test `a_root_inside_another_counts_once` at :5551-5577.

### HOLDS: Engine::set_search_settings rebuilds every index through self.roots(), which returns paths only, so rules not carried there are lost when a Search Engine switch changes.

- Reader: fffinder-engine
- Correction: As stated. The other branch of the same function has the same shape (`self.keep_saved(&self.roots(), &settings)` builds keys from paths only), and the rebuild also empties the temporary indexes (`Indexes::default()`).
- Evidence: crates/fffinder-core/src/engine.rs:932-949 (`if reindex { let roots = self.roots(); *self.indexes.write()... = Indexes::default(); self.set_roots(&roots); } else if saving { self.keep_saved(&self.roots(), &settings); self.save_indexes(); }`), :951-957.

### HOLDS: A saved index's Key is FNV-1a over the path's encoded bytes followed by one byte for follow_symlinks; files are `<key>.scan` and `<key>.added` in `<db_dir>/indexes`.

- Reader: fffinder-engine
- Correction: As stated. Key::new has three production call sites, which must all agree on the rules: engine.rs:113 (restore_and_save), :880 (keep_saved), :896 (save_indexes); tests call it at engine.rs:9499, :9584 and saved_index.rs:191-194. `stable_name` also names thumbnails (src/thumbnails.rs:174), so the hash function itself must stay. Appending nothing for default rules keeps 0.6.0's keys byte for byte; rule lines cannot hold a NUL (the library refuses it), so NUL-separated rule bytes after the flag byte are unambiguous.
- Evidence: crates/fffinder-core/src/saved_index.rs:27-34, :38-46 (`Key(stable_name(root.iter().chain(&[u8::from(follow_symlinks)])))`), :69-71; crates/fffinder-core/src/engine.rs:831-833; ~/.cargo/registry/src/index.crates.io-*/fff-search-0.12.1/src/file_picker.rs:1173-1177.

### HOLDS: SavedIndexes::keep removes every file in the indexes folder whose stem is not a wanted key, and set_roots calls it first, so files saved under a key that is no longer produced are deleted at the next set_roots.

- Reader: fffinder-engine
- Correction: As stated, with two additions. (1) Engine::new with no roots skips set_roots on purpose so that held-back roots keep their files; a launch that starts the roots with default rules and then applies the rules through a second call would delete the rule-keyed files at every launch. (2) `SavedIndexes::save` checks only that the key is wanted: the saver thread of a replaced index still writes when its scan ends if the key did not change. That is the concrete reason the key must cover the rules, apart from the next launch opening an index made under other rules.
- Evidence: crates/fffinder-core/src/saved_index.rs:75-90 and :94-111 (`if !wanted.contains(key) { return; }`); crates/fffinder-core/src/engine.rs:106-128 (the `saved-index` thread: `root.picker.wait_for_scan(Duration::MAX); ... files.save(&key, &root.picker);`), :837-841, :849, :873-883.

### HOLDS: FilePicker::new_from_snapshot has no ignore-options parameter and builds its picker with default ignore options; the library tells the caller to check that a snapshot's ignore policy matches.

- Reader: fffinder-engine
- Correction: As stated (the sentence about the ignore policy is on `import_base`). One consequence nobody named: the saved copy of a location that has git turned off is opened with git discovery on, because import_base calls discover_scm with the default `false`. fffinder pauses git status before opening it, and the copy answers only until the first scan ends, so this is small.
- Evidence: ~/.cargo/registry/src/index.crates.io-*/fff-search-0.12.1/src/file_picker/layer_ops.rs:425-458 (`Default::default(),` at :438), :460-486; crates/fffinder-core/src/saved_index.rs:146-148.

### HOLDS: Engine::indexes_for returns the locations whose path is a prefix of the searched folder and starts a temporary index only when there is none; a temporary index is matched by `r.path == scope` and started with the global search settings.

- Reader: fffinder-engine
- Correction: As stated. This already gives what the owner asked for: a folder inside a location is never given a temporary index, skipped or not. Temporary indexes have no saved copy and are not in Engine::status.
- Evidence: crates/fffinder-core/src/engine.rs:1244-1276 (`.filter(|r| scope.starts_with(&r.path))` at :1253; `indexes.adhoc.iter().find(|r| r.path == scope)` at :1259; `RootIndex::start(scope, &self.frecency, self.watch, &self.search_settings())` at :1263; `Err(err) => { log::warn!("{err}"); Vec::new() }` at :1271-1274); :964-970.

### HOLDS: With non-default ignore options and without the zlob feature the library refuses before making any state, and set_roots only logs such an error, leaving the location with no index and no status row.

- Reader: fffinder-engine
- Correction: As stated, and 'only logs' means less than it sounds: fffinder installs a `log` logger only in --term mode, so in the window app that warning goes nowhere unless GPUI Kit installs a logger (not checked). The Settings row finds its count by path in the status list, so the row simply shows no count. A search limited to a folder inside such a location would then get a temporary index with default rules, since no location covers it.
- Evidence: ~/.cargo/registry/src/index.crates.io-*/fff-search-0.12.1/src/file_picker.rs:1160-1177 (`"extra ignore rules require the zlob walker"`, `"disabling Git or .ignore files requires the zlob walker"`, `"extra ignore rules cannot contain NUL bytes"`), then `Self::with_scm_pause` at :1179. crates/fffinder-core/src/engine.rs:857-865; src/finder/dialogs.rs:365; src/term/tty.rs:182-183 (the only `log::set_logger` in src and crates).

### PARTLY: A walk that fails, for example on a rule the walker rejects, only logs through `tracing` and returns; the scanning flag is cleared by its guard, so the index reads as finished and empty.

- Reader: fffinder-engine
- Correction: The mechanism holds. fffinder has no `tracing` subscriber at all, so that error is recorded nowhere. What is not shown is that any rule can make the walk fail: fff-search refuses a NUL before it starts, and zlob's Rust binding, as read on docs.rs, returns an error from `extra_ignore` only for an interior NUL, while its parser skips blank lines and lines starting with `#`. A mistyped rule would then simply match nothing, and the 'finished and empty' index may be unreachable through rules. To be confirmed by a run.
- Evidence: ~/.cargo/registry/src/index.crates.io-*/fff-search-0.12.1/src/scan.rs:206, :225-239 (`error!(?e, "scan walk failed"); return;`), :446-460; same crate src/walk/zlob.rs:65-74. `git grep -n tracing -- src crates` in the code checkout: no match. https://docs.rs/crate/zlob/1.8.4/source/src/walk.rs and https://docs.rs/crate/zlob/1.8.4/source/zig-src/gitignore.zig (read through a page reader that summarises; `parseLineWithSyntax`: `if (text.len == 0 or text[0] == '#')` returns null).

### HOLDS: fff-search 0.12.1's own build script panics when the zlob feature is on and `zig version` cannot be spawned. This machine has no zig on PATH, and neither workflow file mentions Zig.

- Reader: fffinder-engine
- Correction: As stated. Precisely: the probe is `Command::new("zig").arg("version")...status().is_ok()`, so it asks only that a program named zig can be started; neither its exit status nor its version is looked at. dist-workspace.toml does not mention Zig either. Upstream's main branch still has the probe today.
- Evidence: ~/.cargo/registry/src/index.crates.io-*/fff-search-0.12.1/build.rs:19-26 (`if std::env::var("CARGO_FEATURE_ZLOB").is_ok() { if !zig_available() { panic!("The `zlob` feature is enabled but Zig is not installed. ...")`), :47-54. `command -v zig`: nothing, exit 1; no /opt/homebrew/bin/zig or /usr/local/bin/zig. `grep -n -i zig` over .github/workflows/ci.yml, release.yml and dist-workspace.toml: no match. https://raw.githubusercontent.com/dmtrKovalenko/fff/main/crates/fff-core/build.rs (read 30 Dec 2026).

### PARTLY: The zlob feature also replaces the matcher behind Constraint::Glob and the query parser's wildcard detection, so every scoped search's folder glob is matched by other code after the switch.

- Reader: fffinder-engine
- Correction: Most, not every. Under zlob a glob is compiled by zlob unless `needs_globset` says otherwise: a pattern with a `/` that has a `{` or no `**` segment, or one with the classes `[{]`, `[}]`, `[,]` or the backslash class, still goes to globset. fffinder's `folder_glob` produces `a/b/**`, which has a `**` segment, so scoped searches do move to zlob, except for folders whose names hold `{`, `}` or a backslash (folder_glob writes those as exactly the classes that send the pattern to globset). Names with `*`, `?`, `[` or `]` are escaped as one-character classes and do go to zlob. Wildcard detection changes as stated.
- Evidence: ~/.cargo/registry/src/index.crates.io-*/fff-search-0.12.1/src/index/constraints.rs:151-156, :518-531, :575-589; ~/.cargo/registry/src/index.crates.io-*/fff-query-parser-0.12.1/src/glob_detect.rs:8-18; crates/fffinder-core/src/engine.rs:1499-1507 and :3869-3882 (`'*' | '?' | '[' | ']' | '{' | '}' | backslash => glob.extend(['[', c, ']'])`, then `glob.push_str("**")`).

### HOLDS: Under zlob, in a location without git and without disable_git, the watcher's ignore check answers true for any path with a dot-name component before a rule is consulted, and the walk sets SKIP_HIDDEN. Eight IGNORED_DIRS entries lie under dot names.

- Reader: fffinder-engine
- Correction: As stated (eight on macOS and Linux; seven on Windows, where `.local/state` is compiled out). zlob documents SKIP_HIDDEN as 'Skip hidden (dot) files and don't descend into dot-directories', with no exception for a negated rule.
- Evidence: ~/.cargo/registry/src/index.crates.io-*/fff-search-0.12.1/src/walk/mod.rs:52-64 (`if self.skip_hidden && relative_path.iter().any(|name| name.as_encoded_bytes().starts_with(b".")) { return true; }`); same crate src/walk/zlob.rs:36-46 and :206-210; src/ignore.rs:10 and :17-24. https://docs.rs/crate/zlob/1.8.4/source/src/walk.rs (doc of WalkFlags::SKIP_HIDDEN, read through a page reader).

### HOLDS: Today's ripgrep walker ignores the ignore options, applies the built-in folder list at any depth, and hides dot entries whenever the location has no git.

- Reader: fffinder-engine
- Correction: As stated (the `format!` is at ignore.rs:73). One more property of today's walker that the switch changes: the ignore crate reads a `.gitignore` only at or below a folder that has `.git` (`require_git: true`), so a stray `.gitignore` in a folder that is in no repository is not applied today.
- Evidence: ~/.cargo/registry/src/index.crates.io-*/fff-search-0.12.1/src/walk/ripgrep.rs:14-38 (`_ignore_options`, `.hidden(backend.is_none())`); same crate src/ignore.rs:67-80 (`let pattern = format!("!**/{dir}/");`); ~/.cargo/registry/src/index.crates.io-*/ignore-0.4.35/src/dir.rs:847 and :602-634 (`let any_git = !self.inner.opts.require_git || self.parents().any(|ig| ig.inner.has_git);` ... `if any_git && !saw_git && m_gi.is_none()`).

### HOLDS: A location counts as git when it lies at or below a repository's working tree, not only when it is the repository's top folder.

- Reader: fffinder-engine
- Correction: As stated. So a home folder that is itself a repository (a dotfiles checkout, for example) is indexed as git today: hidden files in, no built-in list. docs/manual.md:316 and :396 and the write-up say 'itself a git repository', which is inexact.
- Evidence: ~/.cargo/registry/src/index.crates.io-*/fff-search-0.12.1/src/scm/git/backend.rs:12-15 (`Repository::discover(path)`); same crate src/scm/backend.rs:54-71 (`if !physical.starts_with(&workspace.workdir) { return None; }`); ~/.cargo/registry/src/index.crates.io-*/git2-0.21.0/src/repo.rs:246-250.

### HOLDS: A rescan reuses the picker's ignore options and the picker has no setter for them, so a change of rules needs a new picker.

- Reader: fffinder-engine
- Correction: As stated.
- Evidence: ~/.cargo/registry/src/index.crates.io-*/fff-search-0.12.1/src/scan.rs:119-129 (`ignore_options: picker.ignore_options().clone(),`); same crate src/file_picker.rs:729, :848-851, :1130 (the only assignment).

### HOLDS: GET /v1/status is the only route that lists search locations, and no route adds or changes one; its `roots` rows are written field by field from RootStatus.

- Reader: fffinder-engine
- Correction: As stated. Nine routes in all. /v1/files and /v1/dirs name each row's location in `root`. `fff status` only rewrites `path` and passes every other field of a row through, so a new field in the rows needs no change in nu/fff.nu. tests/server.rs:103 checks only the number of rows.
- Evidence: src/server/mod.rs:28-45 (UiRequest: Selection, Show, Open), :294-319, :343-364, :441-459; docs/protocol.md:43-55 and :73-75; nu/fff.nu:279-283 (`$status | update roots {|s| $s.roots | update path {|r| $r.path } }`).

### HOLDS: No test in engine.rs builds an index over a hidden file, a .gitignore, node_modules or any folder of the built-in list, so no engine test pins today's skipping.

- Reader: fffinder-engine
- Correction: As stated, as far as grep shows. The window tests do not pin it either: the `.secret` file of the fixture is only checked in folder listings. So running the suite on the other walker cannot show what the walker changes in the index; the library itself has only one test of the built-in list (a `node_modules` at the top of a temp folder).
- Evidence: crates/fffinder-core/src/engine.rs test module from :4440; dot names at :8264-8292 work on RawHit values, :6088-6102 on made-up watcher events. tests/common/mod.rs:44; tests/settings.rs:73 (`rows_for_test`). ~/.cargo/registry/src/index.crates.io-*/fff-search-0.12.1/src/walk/mod.rs:190-206.

### HOLDS: The window hands locations to the engine only in index_search_roots, reached from set_search_roots and start_held_index. It does not rerun the search on screen there, and adopt_settings never calls the engine.

- Reader: fffinder-engine
- Correction: As stated for locations, search settings and the Applications switch. Detail on the rerun: after set_roots the status poll reruns a search on screen when it sees scanning turn to done. The library sets the scanning flag before the constructor returns, so the first status read normally sees it; a scan that ends before that first read (a small folder, every test fixture) is missed, because the first read stores the status without comparing. `update_search_settings` reruns the search itself; index_search_roots does not. Also: two quick calls run `engine.set_roots` on two background threads with nothing fixing their order (inferred from the code, not observed).
- Evidence: src/finder/mod.rs:2679-2698, :2609-2619, :2630-2640, :2714-2735 (rerun at :2726-2731), :3591-3650; src/finder/disk_access.rs:120-128; ~/.cargo/registry/src/index.crates.io-*/fff-search-0.12.1/src/file_picker.rs:1208-1210.

### HOLDS: The SEARCH LOCATIONS section is built inline in Finder::show_settings; a location row's only control is its remove button, with a tuple ID.

- Reader: fffinder-ui-protocol
- Correction: As stated. The remove handler filters the list by path, and Add Folder appends the chosen folders and calls `dedup()`.
- Evidence: src/finder/dialogs.rs:323-618, rows at :364-397, `Button::new(("remove-root", ix))` at :385, handler at :390-394; prompt_add_root at :620-639.

### HOLDS: A location row and its path and count texts carry no element ID and no test_support, so tests cannot read them; only the buttons are addressable.

- Reader: fffinder-ui-protocol
- Correction: As stated.
- Evidence: src/finder/dialogs.rs:375-383.

### HOLDS: The section's other element IDs are add-root, add-disk, reset-roots, rescan, search-apps and, in the footer, settings-done.

- Reader: fffinder-ui-protocol
- Correction: As stated. The one test of the section uses rescan, add-root, the tuple (remove-root, 1), add-disk, reset-roots and settings-done, and compares `config().search_roots` with a `Vec<PathBuf>` four times, so a change of that field's type touches it.
- Evidence: src/finder/dialogs.rs:452, :459, :468, :476, :421, :615; tests/controls.rs:3263-3300.

### HOLDS: Index Entire Disk and Reset replace the whole list of locations, so per-location rules would be discarded by either.

- Reader: fffinder-ui-protocol
- Correction: As stated (they would be discarded if the rules travel in the list; with rules kept apart from the list they would be orphaned instead).
- Evidence: src/finder/dialogs.rs:464 and :470-471.

### HOLDS: Settings is 600 points wide; only the dialog body scrolls, the footer with Done does not; height is capped at the viewport minus 32 px.

- Reader: fffinder-ui-protocol
- Correction: As stated for one dialog; a stacked dialog loses 16 px more per level (`layer_offset`).
- Evidence: src/finder/dialogs.rs:437; ~/.cargo/registry/src/index.crates.io-*/gpui-component-1.1.0/src/dialog/dialog.rs:715-716, :744, :917-919, :928-935; ~/.cargo/registry/src/index.crates.io-*/gpui-base-1.1.0/src/theme_tokens.rs:146-157.

### HOLDS: The app has no multi-line text field and no row that opens in Settings; the only text field in Settings is the custom terminal command, revealed with `.when(custom, ...)`.

- Reader: fffinder-ui-protocol
- Correction: As stated; the reader's list of single-line fields is short by four (batch_rename.rs:81, inline_rename.rs:90, make.rs:55, volumes.rs:101), none of them multi-line. One constraint to add: Settings keeps its field's subscription in `dialog_sub: Option<Subscription>`, a single slot, so a second field needs a second slot or a list.
- Evidence: src/finder/dialogs.rs:332-344, :1371-1385; `git grep -n 'Textarea\|auto_grow\|multi_line' -- src`: no match; src/finder/mod.rs:761 and :987.

### HOLDS: The UI kit has a multi-line Textarea with fixed rows or auto-grow, but Textarea has no id method, so a test needs a wrapper element with an ID.

- Reader: fffinder-ui-protocol
- Correction: As stated. Details: `Textarea::new` takes an `Entity<TextareaState>`, another state type than the `InputState` the app uses everywhere; `rows` is marked `#[doc(hidden)]` while `auto_grow` is ordinary API; Textarea has `accessibility_id`, `aria_label`, `tab_index` and `h`, but no `id`.
- Evidence: ~/.cargo/registry/src/index.crates.io-*/gpui-component-1.1.0/src/input/textarea.rs:12-14, :70, :122-141; `pub fn id` only at gpui-component-1.1.0/src/input/input.rs:324; ~/.cargo/registry/src/index.crates.io-*/gpui-base-1.1.0/src/input/base/state.rs:16811-16812, :16846; ~/.cargo/registry/src/index.crates.io-*/gpui-kit-1.1.0/tests/integration/input/textarea.rs:1446 (`div().id(id).child(Textarea::new(state)).test_support()`).

### HOLDS: In a multi-line field Return inserts a line; Cmd/Ctrl+Return inserts nothing and emits PressEnter with secondary true; Escape propagates.

- Reader: fffinder-ui-protocol
- Correction: As stated. PressEnter is emitted after a plain Return too (with secondary false), so a handler must test `secondary`.
- Evidence: ~/.cargo/registry/src/index.crates.io-*/gpui-base-1.1.0/src/input/base/state.rs:2661-2662 (`self.is_multi_line() && !action.secondary && (!self.submit_on_enter || action.shift)`), :2750-2761, :2817.

### UNPROVEN: (inferred) Tab in a multi-line field indents in the plain layout and propagates in the auto-grow layout, so auto_grow should let Tab move on to the next control.

- Reader: fffinder-ui-protocol
- Correction: The code path is as described: Tab is bound to IndentInline, and apply_indent propagates when the layout is not indentable, which auto-grow is not. That focus then moves to the next control was not run and I found no kit test of it. fffinder already intercepts this same action in the Go to Folder field for completion, which shows the action reaches ancestors of a single-line field.
- Evidence: ~/.cargo/registry/src/index.crates.io-*/gpui-base-1.1.0/src/input/base/state.rs:240; gpui-base-1.1.0/src/input/editor/indent.rs:80-85 and :319-322; src/finder/dialogs.rs:713 (`.capture_action(move |_: &IndentInline, window, cx| {`).

### HOLDS: A dialog opens with the keyboard on its first tab stop, which in Settings is the first location's remove button today.

- Reader: fffinder-ui-protocol
- Correction: As stated. The pending patch for it (Done gets the keyboard) changes the same function, show_settings, at the lines around `window.open_dialog` and at the footer.
- Evidence: ~/.cargo/registry/src/index.crates.io-*/gpui-component-1.1.0/src/root.rs:488-516; fffinder-notes/merge-0.6.0/HANDOVER.md:43-46; fffinder-notes/merge-0.6.0/for-the-owner/settings-return-and-open-folder.patch (hunks at dialogs.rs 343 and 612).

### HOLDS: A test click requires the target to be visible and hits the centre of its bounds, so a control pushed below the dialog's fold fails the test.

- Reader: fffinder-ui-protocol
- Correction: As stated.
- Evidence: ~/.cargo/registry/src/index.crates.io-*/gpui-kit-1.1.0/src/test.rs:152-157 and :171-173.

### HOLDS: At 110% text size a settings test already has to scroll 60 px before clicking a low control; several other tests click controls below SEARCH LOCATIONS with no scroll.

- Reader: fffinder-ui-protocol
- Correction: As stated; I read six of the cited places (follow-symlinks, use-nu-env, choose-nu three times, nu-auto), all clicked with no scroll.
- Evidence: tests/controls.rs:3345-3347, :3370, :3539, :5687; tests/settings.rs:153-154, :185-186; tests/finder.rs:2771, :2780.

### HOLDS: set_search_roots stores the list, publishes the setting, and applies it to the engine off the window's thread unless indexing is held for Full Disk Access.

- Reader: fffinder-ui-protocol
- Correction: As stated. It has eight callers: dialogs.rs:393, :464, :470, :633; tests/common/mod.rs:232; tests/controls.rs:3292, :3298; tests/folder_tree.rs:987.
- Evidence: src/finder/mod.rs:2679-2698.

### HOLDS: Engine::set_roots keeps an existing index whenever the path is unchanged, so a rules change rebuilds nothing until that comparison also covers the rules.

- Reader: fffinder-ui-protocol
- Correction: As stated.
- Evidence: crates/fffinder-core/src/engine.rs:853-856.

### HOLDS: Only GET /v1/status lists search locations; no route adds, removes or changes one, and temporary indexes are not listed.

- Reader: fffinder-ui-protocol
- Correction: As stated.
- Evidence: src/server/mod.rs:294-319, :343-364, :28-45; crates/fffinder-core/src/engine.rs:964-970.

### HOLDS: In the Nushell module only `fff status` lists locations, passing the server's roots through; no command adds or removes a location. Fifteen exported commands.

- Reader: fffinder-ui-protocol
- Correction: As stated (`grep -c '^export def'` gives 15, at the lines named).
- Evidence: nu/fff.nu:127, :160, :179, :211, :227, :240, :280, :287, :317, :336, :348, :359, :370, :382, :396; `fff status` at :279-283.

### HOLDS: The manual's section says no setting changes what the index holds and names two of the fourteen macOS folders of the built-in list.

- Reader: fffinder-ui-protocol
- Correction: As stated.
- Evidence: docs/manual.md:392-400 (`fff-search decides what goes into the index, and no setting changes it:`; :398 names `~/Library/Caches` and `~/Library/Application Support`); ~/.cargo/registry/src/index.crates.io-*/fff-search-0.12.1/src/ignore.rs:25-52.

### HOLDS: Four more texts state the same rule and become untrue or misleading: a manual sentence, a README line, the Search Syntax footer and the Index Entire Disk tooltip.

- Reader: fffinder-ui-protocol
- Correction: As stated, and the list is longer still. Also touched: docs/manual.md:273 (folder sizes of skipped folders), :390 (saved indexes), :1013 ('Changes apply and save right away', if rules need an explicit apply), :1015-1024 (the Search locations section), :1045, :1093 and :1130 (the settings table), :1177 (`fff status`); the section hint at dialogs.rs:446; docs/protocol.md:45-52 if the status rows gain a field. If Zig becomes a build requirement, the build prerequisites too: README.md:39 and docs/manual.md:1256.
- Evidence: docs/manual.md:316; README.md:106 and :39; src/finder/dialogs.rs:1135 (`Hidden files are only indexed inside git repositories.`), :462, :446; the other lines as named.

### HOLDS: The built-in folder list is private to fff-search, so fffinder cannot read it and any list in the manual or in Settings is a hand copy.

- Reader: fffinder-ui-protocol
- Correction: As stated. A test can still hold a hand copy to the library by behaviour: make each listed folder in a temp tree and check that a default index skips it (the macOS and Windows entries need cfg gates).
- Evidence: ~/.cargo/registry/src/index.crates.io-*/fff-search-0.12.1/src/ignore.rs:5 (`pub(crate) const IGNORED_DIRS: &[&str] = &[`).

### PARTLY: (inferred) Today's walker skips built-in folders at any depth; the zlob walker passes the same entries as gitignore-style rules, where an entry with a slash may match only at the top of the location.

- Reader: fffinder-ui-protocol
- Correction: First half: read in source and true. Second half: no longer only an inference from git's rules. zlob 1.8.4's own source, read on docs.rs, says a pattern with a slash other than a trailing one is anchored and matched against the full path from the walk's base, and a pattern without a slash is matched against the name at any depth. Not run. If it behaves as its source reads, then under zlob only `node_modules`, `__pycache__`, `venv`, `.venv`, `.pub-cache` (and on Windows `Program Files`, `Program Files (x86)`) are skipped at any depth; every other entry (`target/debug` and its three siblings, `go/pkg/mod`, the dot-folder caches, all fourteen `Library/...`, `bin/Debug`, `bin/Release`, `AppData/...`) is skipped only at the top of the location. For a home-folder location the Library entries still match; nested `target/debug` folders outside repositories come in. For a location such as /Users or /, no user's Library folders are skipped at all.
- Evidence: ~/.cargo/registry/src/index.crates.io-*/fff-search-0.12.1/src/ignore.rs:73; same crate src/walk/zlob.rs:59-74. https://docs.rs/crate/zlob/1.8.4/source/zig-src/gitignore.zig, read through a page reader that summarises: field doc `Pattern is anchored (contains / other than trailing)`; in matchPatternFast `Anchored patterns match against the full path.` and `Non-anchored patterns carry no '/', so they match the basename.`

### HOLDS: With git turned off for a location the walker drops the hidden-file skip and the built-in list, and git discovery returns nothing, so the engine's git_repo would read false even for a repository.

- Reader: fffinder-ui-protocol
- Correction: As stated. `.ignore` files still apply unless the second switch is on; `.git` folders and files are skipped in every case.
- Evidence: ~/.cargo/registry/src/index.crates.io-*/fff-search-0.12.1/src/walk/zlob.rs:36-46, :59-64, :95-98, :151-153; same crate src/file_picker.rs:2345-2352 (`if disabled { return None; }`); src/walk/mod.rs:399-465 (test `disable_git_skips_every_git_ignore_source`, `from-dot` stays out at :460); crates/fffinder-core/src/engine.rs:284.

### HOLDS: A search_roots edit made by hand while fffinder runs is shown in Settings but not applied to the engine; only nu_path is re-applied after the file is reread.

- Reader: fffinder-ui-protocol
- Correction: As stated. The file is reread in one place only, when a browser (tab, pane or window) is made, and only while the app has no unwritten change of its own. A hand-edited list reaches the engine at the next launch, or with the next change made in Settings, which passes the whole list.
- Evidence: src/finder/mod.rs:781-790 and :3591-3650 (no branch for search_roots, search_apps or search); src/settings.rs:149-161 (`reread_file`, whose only caller is mod.rs:783).

### PARTLY: (inferred) Recents takes a fixed number of top files per location and only then drops anything under a Library or dot folder, so indexing those folders can crowd real documents out.

- Reader: fffinder-ui-protocol
- Correction: The code is as described: per location the 4,000 best of an empty search (or four times the limit), ranked by use and then by newest change, and only afterwards the 30-day cut, the Library and dot-name filter, and the package filter. That files from Library folders would fill those places is a sound expectation, since they change constantly, but it was not run.
- Evidence: crates/fffinder-core/src/engine.rs:1722-1775 (`limit: (limit * 4).max(4_000)` at :1748; `if rel.split('/').any(recents_skips) { continue; }` at :1757-1759), :2983-2985; fffinder-notes/briefs/recents-walk-index.json exists.

### HOLDS: An older fffinder cannot parse a settings.json whose search_roots holds an object: it falls back to defaults for every setting and its first save moves the file aside.

- Reader: fffinder-ui-protocol
- Correction: Holds from v0.3.0 on (v0.2.0 would overwrite). This is a live case on this Mac: /Applications/fffinder.app is version 0.5.1 (its Info.plist), fffinder is not on PATH, and the `fff` module looks for the program in $env.FFFINDER_BIN, PATH, /Applications/fffinder.app and ~/Applications/fffinder.app before the repository's own builds. So `fff pick`, `fff insert`, `fff cd` and `fff edit` from the repository's module start the 0.5.1 app, which reads the same settings.json; v0.5.1 has the same read and set-aside code.
- Evidence: crates/fffinder-core/src/config.rs:683, :668-670, :854-866, :873-891; `git show v0.5.1:crates/fffinder-core/src/config.rs` lines 640, 811, 819; nu/fff.nu:96-120 (candidates at :108-114); `/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' /Applications/fffinder.app/Contents/Info.plist` gives 0.5.1; `command -v fffinder` finds nothing.

### HOLDS: docs.rs 'latest' shows fff-search 0.12.1, the pinned version; zlob is not a default feature; upstream's README says of extra rules: 'A `!` prefix re-includes a path.'

- Reader: fffinder-ui-protocol
- Correction: All three read again on 30 Dec 2026. The README passage in full, as the page reader returned it: 'Pass `extraIgnore` to apply `.gitignore` rules when the SDK builds and updates its index.' Example: `extraIgnore: ["/generated/", "!/keep.log"]`. 'A `!` prefix re-includes a path. Re-include any ignored parent directories too.' 'The SDK interprets paths relative to `basePath` and applies these rules before on-disk ignore rules.' 'Set `disableGit: true` to skip Git discovery, status, ranking, and Git ignore rules.' 'The scan includes hidden files and skips Git metadata under `.git`.' 'Set `disableIgnoreFiles: true` to skip rules from `.ignore` files independently.' crates.io lists nightlies up to 0.12.2-nightly.99e1ac5 (29 Dec 2026); 0.12.1 is the newest release.
- Evidence: https://docs.rs/fff-search/latest/fff_search/ (header 0.12.1; 'It requires zig v0.16.0'); https://docs.rs/crate/fff-search/0.12.1/features (default = libgit2, ripgrep; zlob = dep:globset, dep:zlob =1.8.4, fff-query-parser/zlob); https://raw.githubusercontent.com/dmtrKovalenko/fff/main/README.md (section 'Node & Bun SDK'); https://crates.io/api/v1/crates/fff-search/versions; ~/.cargo/registry/src/index.crates.io-*/fff-search-0.12.1/Cargo.toml (features).

### PARTLY: The places that use search_roots (the task asked for a fresh grep and a comparison of counts; neither reader gave a count).

- Reader: both
- Correction: `git grep -n search_roots` at 9ee5c9d: 36 lines in 12 files. crates/fffinder-core/src/config.rs 8 (:207 field, :288 default, :474 `default_search_roots`, :649 shared list, :711 the one-time upgrade that removes /Applications, :1242, :1251, :1260 tests); src/finder/dialogs.rs 7 (:351, :392, :393, :464, :470, :630, :633); src/finder/mod.rs 5 (:2679, :2680, :2684, :2690, :2692); tests/controls.rs 7 (:3274, :3279, :3288, :3292, :3295, :3296, :3298); docs/manual.md 2 (:1093, :1130); one each in src/finder/disk_access.rs:125, src/lib.rs:86, examples/drive.rs:28, examples/screenshot.rs:126, examples/terminals.rs:35, tests/common/mod.rs:232, tests/folder_tree.rs:987. tests/settings.rs and tests/settings_file.rs do not use it yet. The lists of the write-up and the two readers together name all twelve files; none alone does (the UI reader's list lacks src/finder/disk_access.rs, the write-up's lacks src/finder/mod.rs, src/lib.rs, the examples and two test files). Beside the field: Engine::set_roots is called at src/finder/mod.rs:2694, engine.rs:840 and :943, and in tests at engine.rs:9809, :9823, tests/common/mod.rs:292-293, tests/controls.rs:2584, tests/folder_tree.rs:984 and :1003; Engine::roots at engine.rs:941, :945, :2098, :2128 and tests/folder_tree.rs:977; RootStatus literals at engine.rs:274, :287 and src/finder/mod.rs:5733.
- Evidence: `git grep -c search_roots` and `git grep -n` in the code checkout; greps for `set_roots(`, `.roots()` and `RootStatus {`.

### PARTLY: The zlob crate (1.8.4, pinned by fff-search 0.12.1) ships prebuilt libraries for Linux, Apple, Windows, Android and BSD; without one it needs Zig 0.17.1 or newer.

- Reader: write-up
- Correction: True of zlob, and its prebuilt crates hold a library for each of fffinder's six release targets (aarch64 and x86_64 for apple-darwin, unknown-linux-gnu and pc-windows-msvc). zlob's page says 'You do not need to install Zig.' But it is not true of the build as a whole: fff-search's own build script refuses to build with the zlob feature unless a program named zig can be started. So every machine that builds fffinder needs a zig on PATH, of any version, although nothing would be compiled with it. zlob is not in the local registry or in Cargo.lock; all of this is from the web and nothing was built.
- Evidence: https://docs.rs/crate/zlob/1.8.4 (README: 'every release ships it compiled for the common targets in the `zlob-prebuilt-*` crates'; 'When there is no prebuilt library for your target, the build script compiles the Zig sources.'; 'That needs Zig 0.17.1 or newer on your `PATH` (or in `ZIG`).'); https://docs.rs/crate/zlob/1.8.4/source/build.rs; directory listings https://docs.rs/crate/zlob-prebuilt-apple/1.8.4/source/lib/ , https://docs.rs/crate/zlob-prebuilt-linux/1.8.4/source/lib/ , https://docs.rs/crate/zlob-prebuilt-windows/1.8.4/source/lib/ ; ~/.cargo/registry/src/index.crates.io-*/fff-search-0.12.1/build.rs:19-26; ~/.cargo/registry/src/index.crates.io-*/fff-search-0.12.1/README.md:6 ('zig v0.17.1 or newer') against src/lib.rs:9 ('zig v0.16.0').

### PARTLY: The zlob-side bugs named in the fff issue thread (#982, #874) have to be looked at first.

- Reader: write-up
- Correction: Both are answered in the pinned source: 0.12.1 carries a regression test for each, named after the issue. Nothing to look at beyond running them, which needs a zlob build.
- Evidence: ~/.cargo/registry/src/index.crates.io-*/fff-search-0.12.1/src/walk/mod.rs:273-342 (`honors_git_info_exclude`, comment '(#982)') and :344-396 (`honors_git_excludes_file_with_git_precedence`, comment 'zlob 1.8 reads core.excludesFile below the root .gitignore, as git does (#874)').

### UNPROVEN: (open question) Does zlob honour .gitignore files in a location without git, which the ignore crate does not by default?

- Reader: fffinder-engine
- Correction: zlob's own documentation of the GITIGNORE flag, which fff-search always sets, says it does: 'Outside a repository, the walker still reads `.gitignore` files.' Not run. If so, the switch alone changes what a home index holds: a `.gitignore` lying in a folder that is in no repository (a `~/.gitignore` kept as the global excludes file is common) starts hiding files below it, which today's walker never applies outside a repository.
- Evidence: https://docs.rs/crate/zlob/1.8.4/source/src/walk.rs (doc of WalkFlags::GITIGNORE, read through a page reader); ~/.cargo/registry/src/index.crates.io-*/fff-search-0.12.1/src/walk/zlob.rs:37 (`let mut flags = WalkFlags::GITIGNORE;`); ~/.cargo/registry/src/index.crates.io-*/ignore-0.4.35/src/dir.rs:602-634.

### UNPROVEN: (contradicts-writeup item) Upstream's README says the rules apply before on-disk ignore rules, so a rule may not bring back what a .gitignore excludes.

- Reader: fffinder-ui-protocol
- Correction: The README sentence is quoted correctly, but the conclusion drawn from it is probably the wrong way round. zlob's source, as read on docs.rs, checks the caller's extra rules first and returns their answer before it looks at any on-disk rule, and within one rule list the last matching rule wins. That reads as: an extra rule, negated or not, outranks a .gitignore, except that a file cannot be brought back while a folder above it stays excluded. It has to be run before any hint text promises either.
- Evidence: https://docs.rs/crate/zlob/1.8.4/source/zig-src/walker/ignore_rules.zig (in isIgnoredResolved: `if (extra.gi.checkInode(relative, basename, is_dir)) |answer| return answer;`) and https://docs.rs/crate/zlob/1.8.4/source/zig-src/gitignore.zig (recordMatch keeps the highest pattern index; test 'shouldSkipDirectory': '`!build/keep/` cannot re-include anything once `build/` has excluded the parent'), both read through a page reader that summarises.

### PARTLY: (risk) An older fffinder, or an older --pick process, deletes saved index files whose keys it does not produce, since both use the same indexes folder.

- Reader: fffinder-engine
- Correction: True only of builds that have saved indexes, which is 0.6.0 and nothing older: saved_index.rs is absent at v0.5.1 and v0.5.2. Every kind of process (window, --pick, --term) builds its engine on the same `<data>/gui` folder and runs set_roots at start unless the roots are held back. The 0.5.1 app installed on this Mac does not touch the indexes folder.
- Evidence: `git cat-file -e v0.5.1:crates/fffinder-core/src/saved_index.rs` and the same for v0.5.2 fail; for v0.6.0 it succeeds. src/lib.rs:83-92 (`db_dir: Some(config::data_dir().join("gui"))`); crates/fffinder-core/src/engine.rs:831-841, :849.

### PARTLY: (risk) Mixed versions: `fff pick` can start an older installed fffinder. With an object inside search_roots it would move settings.json aside and write defaults, which the running newer window then adopts.

- Reader: fffinder-engine
- Correction: The first half holds and is the case on this Mac (see the entry on the 0.5.1 app). The second half needs a trigger: the running window rereads the file only when a new tab, pane or window is made and only while it has no unwritten change. It then shows the defaults in Settings (favorites, Smart Folders and the rest included) while the engine keeps the old locations until the next launch or the next change in Settings. The earlier settings stay in settings.bad.json.
- Evidence: nu/fff.nu:108-114; src/settings.rs:149-161; src/finder/mod.rs:783, :3591-3650.

### PARTLY: (risk) Watcher noise: each event is counted in Changes (512 kept by path), so searches on screen rerun more often, and with extra rules set the library walks from the location's top for every new directory.

- Reader: fffinder-engine
- Correction: 512 is right. The walk for a new directory does start at the top when extra rules are set, but it is pruned to the new directory: entries on the way down are passed through and everything else is skipped, so it reads the folders above the new one, not the tree. The larger cost is one nobody named: the library keeps room for 1,024 files added by the watcher after a scan; past that it refuses the next file and starts a full rescan of the location, at most every 30 seconds, or every 5 minutes for an index of a million files or more that is not git. A rescan reaches fffinder as a `Rescan` event, which makes every search on screen run again and Recents reload. With folders such as Library/Caches or Logs in the index, new files arrive all the time.
- Evidence: crates/fffinder-core/src/engine.rs:41, :663-667; ~/.cargo/registry/src/index.crates.io-*/fff-search-0.12.1/src/watcher/background_watcher.rs:879-884, :727-731; same crate src/walk/zlob.rs:99-107; src/constants.rs:22, :25-32; src/file_picker.rs:2004-2016 (`if self.watcher_additions() >= MAX_OVERFLOW_FILES ... return None;`); src/rescan_throttle.rs:27-33.

