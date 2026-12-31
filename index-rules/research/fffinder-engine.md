# Change map: fffinder's engine side

Research for `briefs/index-rules-per-location.json`, read-only, 30 Dec 2026, on the owner's Mac. Reader: `read:fffinder-engine`. Nothing here was built or run.

## Key facts

- **A search location in the settings is a bare path: `pub search_roots: Vec<PathBuf>` on `Config`, whose container attribute `#[serde(default)]` fills missing fields. Nothing else about a location is stored.**
  - Basis: read-in-source. Evidence: crates/fffinder-core/src/config.rs:203-207
- **Any parse failure of settings.json, such as an object where a path string is expected, makes `Config::read_from` return None and `Config::load_from` use `Config::default()`. The file is not touched at that point.**
  - Basis: read-in-source. Evidence: crates/fffinder-core/src/config.rs:668-670 and 681-683: `let mut config: Config = serde_json::from_str(&text).ok()?;`
- **At the next settings write an unreadable settings.json is renamed to settings.bad.json (settings.bad-2.json and so on) and replaced by the in-memory settings. This exists since v0.3.0; v0.2.0 overwrote the file without keeping it.**
  - Basis: read-in-source. Evidence: crates/fffinder-core/src/config.rs:854-866 and 873-891; `git show v0.3.0:crates/fffinder-core/src/config.rs` lines 784-803; `git show v0.2.0:crates/fffinder-core/src/config.rs` lines 405-409 and 462-470
- **Unknown fields in settings.json are accepted, and a write re-serialises the whole `Config`, so an older build drops a field it does not know at its first write and keeps the rest.**
  - Basis: inferred. Evidence: `git grep deny_unknown_fields -- crates src` has no match; crates/fffinder-core/src/config.rs:832-835 and 854-859. The dropping follows from the code and was not run.
- **`EngineOptions` has five fields and no `Default`, and is built by struct literal in 62 places: 51 in engine.rs tests, 4 in src/finder/mod.rs tests, 3 in tests/, 3 in examples/, 1 in src/lib.rs. 54 of them give `roots` as a `vec![..]` of PathBuf.**
  - Basis: read-in-source. Evidence: crates/fffinder-core/src/engine.rs:48-61; `git grep -c 'Engine::new(EngineOptions {'` gives engine.rs 51, src/finder/mod.rs 4, src/lib.rs 1, examples 1+1+1, tests/common/mod.rs 1, tests/nu_module.rs 1, tests/server.rs 1
- **`RootIndex` has six fields and is built in one production place and five test literals; `RootIndex::start` is called in two places; the workspace constructs a `FilePicker` in exactly two places.**
  - Basis: read-in-source. Evidence: crates/fffinder-core/src/engine.rs:63-78, 94, 4446, 4467, 4533, 9489, 9575; start at 857 and 1263; `FilePicker::new_with_shared_state` at engine.rs:88 and `FilePicker::new_from_snapshot` at crates/fffinder-core/src/saved_index.rs:148
- **`Engine::set_roots` keeps an existing index when its path equals the wanted path and compares nothing else.**
  - Basis: read-in-source. Evidence: crates/fffinder-core/src/engine.rs:853-856: `if let Some(existing) = indexes.roots.iter().find(|r| &r.path == root) { keep.push(existing.clone()); continue; }`
- **`set_roots` drops replaced or removed indexes without cancelling them, while `Engine::drop` cancels each picker; the library's walk takes no cancel flag.**
  - Basis: read-in-source. Evidence: crates/fffinder-core/src/engine.rs:867 `indexes.roots = keep;` and 2555-2562 `root.picker.cancel();`; ~/.cargo/registry/src/index.crates.io-*/fff-search-0.12.1/src/walk/zlob.rs:27-35 (parameters of walk_collect_files)
- **`normalize_roots` drops a location that is not a directory and a location that lies inside another one, so a nested location's own rules would never apply.**
  - Basis: read-in-source. Evidence: crates/fffinder-core/src/engine.rs:4318-4332: `if out.iter().any(|r| root.starts_with(r)) { continue; } out.retain(|r| !r.starts_with(&root));`; test a_root_inside_another_counts_once at 5551-5577
- **`Engine::set_search_settings` rebuilds every index through `self.roots()`, which returns paths only, so rules not carried there are lost when a Search Engine switch changes.**
  - Basis: read-in-source. Evidence: crates/fffinder-core/src/engine.rs:940-945 `let roots = self.roots(); *self.indexes.write()... = Indexes::default(); self.set_roots(&roots);` and 951-957
- **A saved index's `Key` is FNV-1a over the path's encoded bytes followed by one byte for follow_symlinks; files are `<key>.scan` and `<key>.added` in `<db_dir>/indexes`.**
  - Basis: read-in-source. Evidence: crates/fffinder-core/src/saved_index.rs:13-15, 27-34, 41-46, 69-71; crates/fffinder-core/src/engine.rs:831-833
- **`SavedIndexes::keep` removes every file in the indexes folder whose stem is not a wanted key, and `set_roots` calls it first, so files saved under a key that is no longer produced are deleted at the next `set_roots`.**
  - Basis: read-in-source. Evidence: crates/fffinder-core/src/saved_index.rs:75-90; crates/fffinder-core/src/engine.rs:849 and 873-883
- **`FilePicker::new_from_snapshot` has no ignore-options parameter and builds its picker with default ignore options; the library tells the caller to check that a snapshot's ignore policy matches.**
  - Basis: read-in-source. Evidence: ~/.cargo/registry/src/index.crates.io-*/fff-search-0.12.1/src/file_picker/layer_ops.rs:425-440 (`Default::default(),` at 438) and 460-464
- **`Engine::indexes_for` returns the locations whose path is a prefix of the searched folder and starts a temporary index only when there is none; a temporary index is matched by `r.path == scope` and started with the global search settings.**
  - Basis: read-in-source. Evidence: crates/fffinder-core/src/engine.rs:1244-1276 (filter at 1253, adhoc match at 1259, `RootIndex::start(scope, &self.frecency, self.watch, &self.search_settings())` at 1263)
- **With non-default ignore options and without the `zlob` feature the library refuses before making any state, and `set_roots` only logs such an error, leaving the location with no index and no status row.**
  - Basis: read-in-source. Evidence: ~/.cargo/registry/src/index.crates.io-*/fff-search-0.12.1/src/file_picker.rs:1160-1172 (the checks precede `Self::with_scm_pause` at 1179); crates/fffinder-core/src/engine.rs:857-865 `Err(err) => log::warn!("{err}"),`
- **A walk that fails, for example on a rule the walker rejects, only logs through `tracing` and returns; the scanning flag is cleared by its guard, so the index reads as finished and empty.**
  - Basis: read-in-source. Evidence: ~/.cargo/registry/src/index.crates.io-*/fff-search-0.12.1/src/scan.rs:206 and 225-239 (`error!(?e, "scan walk failed"); return;`); src/walk/zlob.rs:71-73
- **fff-search 0.12.1's own build script panics when the `zlob` feature is on and `zig version` cannot be spawned. This machine has no `zig` on PATH, and neither workflow file mentions Zig.**
  - Basis: read-in-source. Evidence: ~/.cargo/registry/src/index.crates.io-*/fff-search-0.12.1/build.rs:19-26 and 47-54; `command -v zig` found nothing; `grep -i zig` in .github/workflows/ci.yml and release.yml has no match
- **The `zlob` feature also replaces the matcher behind `Constraint::Glob` and the query parser's wildcard detection, so every scoped search's folder glob is matched by other code after the switch.**
  - Basis: read-in-source. Evidence: ~/.cargo/registry/src/index.crates.io-*/fff-search-0.12.1/src/index/constraints.rs:151-155, 518-526, 575-589; ~/.cargo/registry/src/index.crates.io-*/fff-query-parser-0.12.1/src/glob_detect.rs:8-18; crates/fffinder-core/src/engine.rs:1499-1507 and 3869-3882
- **Under zlob, in a location without git and without disable_git, the watcher's ignore check answers true for any path with a dot-name component before a rule is consulted, and the walk sets SKIP_HIDDEN. Eight IGNORED_DIRS entries lie under dot names.**
  - Basis: read-in-source. Evidence: ~/.cargo/registry/src/index.crates.io-*/fff-search-0.12.1/src/walk/mod.rs:52-64; src/walk/zlob.rs:36-46 and 206-210; src/ignore.rs:10 and 17-24
- **Today's ripgrep walker ignores the ignore options, applies the built-in folder list at any depth, and hides dot entries whenever the location has no git.**
  - Basis: read-in-source. Evidence: ~/.cargo/registry/src/index.crates.io-*/fff-search-0.12.1/src/walk/ripgrep.rs:20-38 (`_ignore_options`, `.hidden(backend.is_none())`); src/ignore.rs:67-80 (`let pattern = format!("!**/{dir}/");`)
- **A location counts as git when it lies at or below a repository's working tree, not only when it is the repository's top folder.**
  - Basis: read-in-source. Evidence: ~/.cargo/registry/src/index.crates.io-*/fff-search-0.12.1/src/scm/git/backend.rs:12-15 (`Repository::discover(path)`); src/scm/backend.rs:54-70; ~/.cargo/registry/src/index.crates.io-*/git2-0.21.0/src/repo.rs:246-250 ("at or above `path`")
- **A rescan reuses the picker's ignore options and the picker has no setter for them, so a change of rules needs a new picker.**
  - Basis: read-in-source. Evidence: ~/.cargo/registry/src/index.crates.io-*/fff-search-0.12.1/src/scan.rs:119-129 (`ignore_options: picker.ignore_options().clone(),`); src/file_picker.rs:729 and 848-851
- **`GET /v1/status` is the only route that lists search locations, and no route adds or changes one; its `roots` rows are written field by field from `RootStatus`.**
  - Basis: read-in-source. Evidence: src/server/mod.rs:294-319 and 343-364; docs/protocol.md:43-55; nu/fff.nu:279-283
- **No test in engine.rs builds an index over a hidden file, a .gitignore, node_modules or any folder of the built-in list, so no engine test pins today's skipping.**
  - Basis: read-in-source. Evidence: grep of crates/fffinder-core/src/engine.rs for node_modules, gitignore, ignored, target/debug, __pycache__, Library: in the test module (from 4440) only 6088-6102 (synthetic watcher events) match; dot names appear at 5014-5015, 8264-8292 and 8396-8433, which work on RawHit values
- **The window hands locations to the engine only in `index_search_roots`, reached from `set_search_roots` and `start_held_index`. It does not rerun the search on screen there, and `adopt_settings`, which takes hand edits and other browsers' changes, never calls the engine.**
  - Basis: read-in-source. Evidence: src/finder/mod.rs:2679-2698, 2714-2735 (update_search_settings reruns the search at 2726-2731), 3591-3650; src/finder/disk_access.rs:120-128

## Where the write-up is wrong or incomplete

- Zig: the write-up says the zlob crate ships prebuilt libraries and 'without one it needs Zig'. fff-search 0.12.1's own build script panics whenever the zlob feature is on and no `zig` can be started (~/.cargo/registry/src/index.crates.io-*/fff-search-0.12.1/build.rs:19-26), whatever zlob ships. This Mac has no zig on PATH, and ci.yml, release.yml and dist-workspace.toml install none.
- Step 1 is described as switching the walker. The zlob feature also replaces the glob matcher behind every `Constraint::Glob` and the query parser's wildcard detection (fff-search src/index/constraints.rs:151-155, 518-526, 575-589; fff-query-parser src/glob_detect.rs:8-18), so every scoped search and typed glob is affected, not only scans.
- '`!` to bring back a folder the index would skip' is incomplete. In a location without git, the zlob watcher check treats any dot-name path as ignored before rules are consulted (fff-search src/walk/mod.rs:52-64) and the walk sets SKIP_HIDDEN (src/walk/zlob.rs:44-46). Eight entries of the built-in list lie under dot names. Only the disable_git switch is certain to bring hidden things back.
- 'The /v1 routes that list or add locations follow': no route adds or changes a location. Only GET /v1/status lists them (src/server/mod.rs:294-319, 343-364).
- 'disable_git on a location that is not a git repository ... so everything but .git is indexed' leaves out that `.ignore` files still apply unless the other switch is on (fff-search src/walk/zlob.rs:41-43; test at src/walk/mod.rs:456-460), and that for a repository location the switch also removes git status and git recency, since discover_scm returns None (src/file_picker.rs:2345-2352).
- 'A location that is not itself a git repository' is not exact: a location anywhere inside a repository's working tree is treated as git (fff-search src/scm/git/backend.rs:12-15, src/scm/backend.rs:54-70). docs/manual.md:396 has the same wording.
- The plan names engine.rs but not the trap in it: `set_search_settings` rebuilds through `self.roots()`, paths only (crates/fffinder-core/src/engine.rs:940-945). Unless rules are carried there, changing a Search Engine switch resets every location to today's rules.
- 'Two locations with different rules keep them apart' holds only for locations that do not contain one another: `normalize_roots` drops the inner one (crates/fffinder-core/src/engine.rs:4318-4332).
- 'Changing a location's rules rebuilds its index and the search on screen follows' needs work outside the engine: `index_search_roots` does not rerun the search (src/finder/mod.rs:2690-2698), and the status poll reruns it only if it saw the index scanning (2632-2640).
- 'settings.json must keep accepting a plain path' is not the whole downgrade story. With an object inside `search_roots`, every older fffinder since v0.3.0 falls back to defaults and moves the file to settings.bad.json at its first write (crates/fffinder-core/src/config.rs:668-670, 681-683, 854-866, 873-891). A hand edit of `search_roots` is also not applied to the engine while the app runs (src/finder/mod.rs:3591-3650).
- The list of texts to correct is longer than 'What the index skips' and the Settings text: README.md:106, src/finder/dialogs.rs:1135, and docs/manual.md:273, 316, 1015-1024, 1045, 1093 state today's behaviour too.
- The write-up says saved indexes 'must be keyed by the rules' without saying what happens to existing files: `SavedIndexes::keep` deletes every file whose stem is not a wanted key at the first `set_roots` (crates/fffinder-core/src/saved_index.rs:75-90), unless the key for default rules stays byte-identical to today's.

## Open questions

- zlob's rule semantics, which cannot be read locally (the zlob crate is not in the registry) and are not on its docs page: is a line with a slash, such as `target/debug` or `Library/Preferences`, anchored to the location's top folder? If so the built-in list applies only at the top level under zlob, where the ripgrep walker applies it at any depth, and a location such as /Users or / would hold very different files after the switch.
- Does a `!` line override SKIP_HIDDEN during the walk? Do on-disk .gitignore and .ignore files win over extra rules (fff's README says the extra rules are applied 'before on-disk ignore rules')? Does zlob honour .gitignore files in a location without git, which the ignore crate does not by default (ignore-0.4.35 src/dir.rs:847 `require_git: true`)? What makes `extra_ignore` return an error, and how are blank and comment lines treated?
- Which settings shape: object inside `search_roots` (an older fffinder then sets the whole file aside), a sibling map (an older fffinder then drops only the rules), or a file of its own?
- How do rules reach the engine: change `EngineOptions.roots` (56 literal edits) or keep it and add a setter that takes locations (none)?
- Should the saved-index key for default rules stay byte-identical to 0.6.0's so existing saved indexes keep opening, or change for everyone at the cost of one launch without one?
- When one location lies inside another, whose rules apply, and should Settings refuse or mark the inner one? Today it is dropped silently.
- Should a temporary index of a folder outside every location keep today's rules? The owner ruled out temporary indexes for skipped folders inside a location; nothing was said about folders outside.
- How should a location that could not be indexed be shown: a build without zlob, a rejected rule, a NUL in a line? Today there is only a log line or nothing.
- For a location that is a repository, is it acceptable that the disable_git switch also removes git status and git recency there? And how does Settings learn that a location is a repository once the switch is on (`RootStatus.git_repo` reads false then)?
- Should the window apply a hand-edited `search_roots` to the engine, and rerun the search on screen after `set_roots`?
- Do the CI runner images and the dist build have a `zig` on PATH, and does zlob's default feature set include its prebuilt libraries for all six release targets?

## Risks

- Build: with the zlob feature, fff-search's build script needs a `zig` executable on every machine that builds fffinder: this Mac (none today), the three CI systems, the six release targets, and anyone building from source.
- A location with rules can vanish without a word: on a build without zlob the constructor refuses and `set_roots` only logs; a rule the walker rejects gives an empty index that reads as finished. fffinder shows neither.
- Index contents may change for every location from the switch alone if zlob anchors slash patterns or honours .gitignore outside repositories; unverified. Scan time, memory, watcher load and saved index size follow.
- Scoped searches and typed globs go through zlob's matcher after the switch; folder names with glob characters and case folding are pinned by existing tests that have never run on it.
- Mixed versions: `fff pick` can start an older installed fffinder. With an object inside `search_roots` it would move settings.json aside and write defaults, which the running newer window then adopts.
- Rules lost on a Search Engine switch if `set_search_settings` keeps rebuilding through paths only.
- Replaced indexes are not cancelled and a walk cannot be cancelled. Changing rules on a large location several times in a row runs overlapping full scans and holds several indexes in memory until each walk ends.
- Watcher noise: folders such as Library/Caches, Logs or Preferences change constantly. Each event is counted in `Changes` (512 kept by path), so searches on screen rerun more often, and with extra rules set the library walks from the location's top for every new directory (fff-search src/watcher/background_watcher.rs:879-884).
- Recents can come out short: it takes a fixed number of the newest candidates per location and only then drops hidden names and `Library` paths, which would dominate once they are indexed.
- A changed location has no saved index until its new scan is saved; quitting during that scan means the next launch waits for a full scan.
- An older fffinder, or an older `--pick` process, deletes saved index files whose keys it does not produce, since both use the same indexes folder.
- Counting a rescan in `Changes` from every `set_roots` to make searches follow would break the contract of `Ui::reindex`, used 24 times in tests/finder.rs.
- A malformed rules value in a hand-edited settings.json makes the whole file unreadable, as any type error does today: defaults at launch, and the file is set aside at the first write.

---

## The full digest

# Change map, engine side: index rules per search location

Read-only at `9ee5c9d` on `search-ui-polish` (re-checked after two pauses: same commit, clean tree). Nothing was built or run. Statements are marked **[READ]** (seen in a source file or on a web page, place given) or **[INFERRED]**. Two FNV values in section 5 were computed with a Python one-liner, not by running the crate.

**Files, by the tags used below**

- [config] crates/fffinder-core/src/config.rs
- [engine] crates/fffinder-core/src/engine.rs
- [saved] crates/fffinder-core/src/saved_index.rs
- [corelib] crates/fffinder-core/src/lib.rs
- [cargo] Cargo.toml and [corecargo] crates/fffinder-core/Cargo.toml
- [app] src/lib.rs, [finder] src/finder/mod.rs, [dialogs] src/finder/dialogs.rs, [fda] src/finder/disk_access.rs, [settings] src/settings.rs, [server] src/server/mod.rs
- [nu] nu/fff.nu, [protocol] docs/protocol.md, [manual] docs/manual.md
- tests: tests/common/mod.rs, tests/controls.rs, tests/folder_tree.rs, tests/server.rs, tests/nu_module.rs, tests/settings_file.rs, tests/finder.rs
- [fff] = ~/.cargo/registry/src/index.crates.io-*/fff-search-0.12.1 (the pinned library)

## 0. Five findings that change the plan

1. **Building with `zlob` needs a `zig` program, prebuilt library or not.** [READ] [fff]/build.rs:19-26: `if std::env::var("CARGO_FEATURE_ZLOB").is_ok() { if !zig_available() { panic!("The `zlob` feature is enabled but Zig is not installed. ...`. `zig_available()` (47-54) spawns `zig version` and only checks that it could be started. [READ] On this Mac `command -v zig` finds nothing, and neither /opt/homebrew/bin/zig nor /usr/local/bin/zig exists. [READ] .github/workflows/ci.yml (macos-latest, ubuntu-24.04, windows-latest, lines 13-15) and release.yml contain no "zig"; dist-workspace.toml:13 builds six targets. [READ on web] the zlob crate's own build script (https://docs.rs/crate/zlob/1.8.4/source/build.rs) links a `zlob-prebuilt-*` crate when there is one and runs Zig otherwise; that does not remove fff-search's own check. The library disagrees with itself on the version: [fff]/src/lib.rs:9 says "zig v0.16.0", [fff]/README.md:6 says "v0.17.1 or newer".
2. **The feature switch is more than the walker.** [READ] With `zlob`, `Constraint::Glob` is compiled and matched by zlob ([fff]/src/index/constraints.rs:151-155, 518-526; globset stays only for the shapes `needs_globset` names, 575-589), and the query parser's wildcard detection changes (~/.cargo/registry/src/index.crates.io-*/fff-query-parser-0.12.1/src/glob_detect.rs:8-18). fffinder puts a glob beside every scoped search (`folder_glob`, [engine]:1499-1507, 1846-1850, 3869-3882) and folds letter case into globs ([engine]:4092-4160). So scoped searches and typed globs run on other matching code after step 1.
3. **A rule cannot be relied on to bring back anything hidden in a location outside a git working tree.** [READ] The zlob watcher check answers "ignored" for any path with a dot-name component before it looks at the rules ([fff]/src/walk/mod.rs:52-64); `skip_hidden` is set exactly when the location has no git and `disable_git` is off ([fff]/src/walk/zlob.rs:36, 206-210); the walk sets `WalkFlags::SKIP_HIDDEN` in the same case (44-46). Whether the walk lets a `!` line override SKIP_HIDDEN cannot be read here: the zlob crate is not in the local registry and its docs page does not say. Eight IGNORED_DIRS entries lie under dot names: `.venv`, `.cargo/registry`, `.rustup/toolchains`, `.gradle/caches`, `.m2/repository`, `.npm/_cacache`, `.pub-cache`, `.local/state` ([fff]/src/ignore.rs:10, 17-24). For dot folders only the disable_git switch is certain.
4. **Two ways a location silently ends up without an index.** (a) [READ] Non-default options on a build without `zlob`: the library returns `Error::WalkFailed` at once ([fff]/src/file_picker.rs:1160-1172, before any state is made at 1179); `RootIndex::start` wraps it ([engine]:93) and `set_roots` only logs it ([engine]:864), so the location has no index and no status row. (b) [READ] A rule the walker rejects fails inside the background scan: `builder.extra_ignore(&rules).map_err(...)?` ([fff]/src/walk/zlob.rs:71-73), then `error!(?e, "scan walk failed"); return;` ([fff]/src/scan.rs:235-238); the scanning flag clears through its guard (206), so the index reads as finished and empty. [READ] fffinder has no `tracing` subscriber and never calls `fff_search::log` (no match in crates/ or src/); [INFERRED] so that error is seen nowhere.
5. **No route adds a location.** [READ] [server]:294-319 lists every route; only `GET /v1/status` (343-364) names locations. "The /v1 routes that list or add locations" comes down to that one answer, `fff status` ([nu]:279-283) and [protocol]:43-55.

## 1. Today's data model, end to end

- **settings.json**: `"search_roots": ["/Users/me"]`, an array of strings.
- **Settings in memory**: `pub search_roots: Vec<PathBuf>` on `Config` ([config]:207; the struct has `#[serde(default)]`, 204). Default is home ([config]:288, 473-476). It is a shared setting ([config]:649). The version 1 upgrade removes `/Applications` on macOS ([config]:710-713).
- **App**: one `Settings { config, saved, .. }` ([settings]:21-24); each browser keeps its own `Config` and takes the shared fields with `copy_shared_from` ([finder]:3600-3601).
- **UI state**: the Settings dialog reads `finder.config.search_roots.clone()` ([dialogs]:351) and `finder.index_status.clone()` ([dialogs]:353), a `Vec<RootStatus>` ([finder]:707) polled from `engine.status()` ([finder]:2603-2660). A row finds its count by `s.path == root` ([dialogs]:365).
- **UI to engine**: `Finder::set_search_roots(&mut self, roots: Vec<PathBuf>, cx)` ([finder]:2679-2687) stores and publishes, then `index_search_roots` ([finder]:2690-2698) runs `engine.set_roots(&roots)` off the UI thread. The only other caller is `start_held_index` ([fda]:120-128).
- **Start**: `EngineOptions { roots: match hold_index { true => Vec::new(), false => config.search_roots.clone() }, .. }` ([app]:83-92); `Engine::new` calls `set_roots` when `roots` is not empty ([engine]:837-841).
- **Engine**: `pub fn set_roots(&self, roots: &[PathBuf])` ([engine]:846) → `normalize_roots` ([engine]:4318-4332: trailing separator stripped, non-directories dropped, a location inside another dropped) → one `RootIndex { path, canonical, picker, saved, watches, followed }` each ([engine]:63-78), held in `Indexes { roots, adhoc }` ([engine]:786-790).
- **Library**: `picker_options(path, watch, settings)` ([engine]:300-317) → `FilePickerOptions { base_path: String, .. }` → `FilePicker::new_with_shared_state` ([engine]:88-93), which passes `FilePickerIgnoreOptions::default()` ([fff]/src/file_picker.rs:1140-1151).
- **Saved index**: `Key::new(&root.path, settings.follow_symlinks)` ([saved]:41-46) names `<data dir>/gui/indexes/<16 hex>.scan` and `.added` ([app]:89, [engine]:831-833, [saved]:13-15, 69-71).
- **Status out**: `RootStatus { path, scanning, finishing, indexed_files, indexed_dirs, git_repo }` ([engine]:319-334) from `RootIndex::status` ([engine]:268-296).
- **Socket**: `/v1/status` writes `"roots": [{"path","scanning","finishing","files","dirs","git_repo"}]` field by field ([server]:355-362); `/v1/files` and `/v1/dirs` rows carry `root`, the index's base path ([engine]:2022-2028, [server]:441-459); `/v1/watch` takes a glob relative to each location ([engine]:2256-2297). Nushell: `fff status` ([nu]:279-283) and the `root` column of `fff files` and `fff dirs` ([nu]:221, 232).

Conversions happen at four points: serde ([config]:683), `index_search_roots` ([finder]:2692-2694), `normalize_roots` plus `RootIndex::start` ([engine]:847-857), and `picker_options` ([engine]:302).

## 2. Places that must change, by file

New types are needed in [config] (names are placeholders): `IndexRules { lines: Vec<String>, <switch for disable_git>: bool, <switch for .ignore files>: bool }` and `SearchLocation { path: PathBuf, rules: IndexRules }`, both comparable. [READ] The library's `FilePickerIgnoreOptions` derives only `Clone, Debug, Default` ([fff]/src/file_picker.rs:699-708; the same on https://docs.rs/fff-search/0.12.1/fff_search/file_picker/struct.FilePickerIgnoreOptions.html), so it cannot serve for comparing or hashing; its `extra_ignore` is an `Arc<[String]>`. It is exported at the crate root ([fff]/src/lib.rs:113).

### [cargo], [corecargo], build

- [cargo]:13 `fff-search = "0.12.1"` becomes a table with the features. [READ] When both `zlob` and `ripgrep` are on, zlob's walker is the one compiled ([fff]/src/walk/mod.rs:11-19), so adding `zlob` alone would switch; `default-features = false` also drops the `ignore` crate from fff-search. `default-features = false` has to be set here, at the workspace level.
- [corecargo]:10 `fff-search.workspace = true` stays. [READ] Only fffinder-core uses fff-search (no `fff_search` in src/, tests/, examples/).
- Cargo.lock has no `zlob` entry today; fff-search pins `zlob = "=1.8.4"` ([fff]/Cargo.toml:358-360).
- CI and release need a `zig` on PATH (finding 1), and so does the build note in README.md:39.

### [config]

- 203-207: the field (shape in section 3). New types beside it; export them in [corelib]:27-30.
- 285-288 and 473-476: `Default` and `default_search_roots() -> Vec<PathBuf>` (also used at [dialogs]:470 and tests/controls.rs:3296).
- 601-660: `settings_by_scope!`. A new `Config` field must be added to `shared:` or the build fails by design (597-600, 636).
- 703-716: `upgrade()` compares entries with `Path::new("/Applications")`.
- Tests: `upgrades_old_settings_once` (1238-1266) reads `"search_roots": ["/Users/me", "/Applications"]` (1242), asserts the vector (1251) and builds `search_roots: vec!["/Applications".into()]` (1260); `round_trips` (898); `tolerates_partial_files` (1325). The seven `Config { .. }` literals here and the three in tests/settings_file.rs (84, 108, 124) all end in `..`, so a new field breaks none.

### [engine]

- 13-20: import `FilePickerIgnoreOptions`.
- 48-61 `EngineOptions.roots: Vec<PathBuf>`. See "the literals" below.
- 63-78 `RootIndex`: add the rules. `set_roots` needs them to compare, and `restore_and_save`, `save_indexes` and `keep_saved` need them for the key.
- 81-102 `RootIndex::start(path, frecency, watch, settings)`: take the rules and call `FilePicker::new_with_shared_state_and_ignore_options(shared_picker, shared_frecency, options, ignore_options)` ([fff]/src/file_picker.rs:1154-1159). Decide what an `Err` means (finding 4a). Called at 857 and 1263 only.
- 106-128 `restore_and_save`: `Key::new` at 113.
- 300-317 `picker_options`: unchanged. Add a sibling that turns `IndexRules` into `FilePickerIgnoreOptions`; drop blank lines there, and refuse a NUL, which the library rejects ([fff]/src/file_picker.rs:1173-1177).
- 268-296 `status`, 319-334 `RootStatus`: unchanged unless rules are reported. [READ] `git_repo` comes from `has_git_repo()` and turns false once disable_git is on, because `discover_scm` returns `None` when disabled ([fff]/src/file_picker.rs:2345-2352). So it cannot tell Settings whether a location is a repository once the switch is on. `fff_search::git::backend_info(path)` is public and does not depend on the option ([fff]/src/scm/git/mod.rs:22-29); it reads the disk.
- 818-843 `Engine::new`.
- 845-869 `set_roots` (section 4). 871-883 `keep_saved(roots: &[PathBuf], settings)`: keys from path and rules. 889-898 `save_indexes`: `Key::new(&root.path, follow_symlinks)` at 896.
- 932-949 `set_search_settings`: lines 941-943 rebuild through `self.roots()`, and 945 calls `keep_saved(&self.roots(), ..)`. Both must carry rules, or flipping a Search Engine switch resets every location to today's rules.
- 951-957 `roots() -> Vec<PathBuf>`: keep it (used at 2098, 2128, tests/folder_tree.rs:977) and add one that returns locations.
- 1244-1276 `indexes_for`: line 1263 starts a temporary index (section 6).
- 4318-4332 `normalize_roots` and its test `roots_are_normalized` (4685-4692): carry rules, and decide whose rules win when one location lies inside another. Today the outer one stays whatever the order.
- No change: `rescan` (1026-1035; a rescan reuses the picker's options, [fff]/src/scan.rs:126), `follow_changes` (1043-1062), `forget` (2372-2431), `remember` (2461-2506; it only brings back files the index held before, 3815-3847), `all_indexes` (2540-2548), `Drop` (2555-2562), `index_spelling` (4366-4412).

**The literals, counted.** [READ]

- `Engine::new(EngineOptions { .. })`: **62**. 51 in [engine] tests, 4 in [finder] tests (5303, 5333, 5364, 5407), 3 in tests/ (common/mod.rs:168, nu_module.rs:198, server.rs:46), 3 in examples/ (drive.rs:27, screenshot.rs:125, terminals.rs:33), 1 in production ([app]:83). `EngineOptions` has no `Default` and every literal names all five fields, so a new field breaks all 62.
- By the `roots` expression: 54 are `vec![..]` of `PathBuf` (47 in [engine], 4 in [finder], 3 in tests/); 2 are the shorthand `roots,` from `let roots = vec![dir.join("one"), dir.join("two")]` ([engine]:8888/8896, 8987/8995); 2 are `Vec::new()` ([engine]:5590, 9798); 3 come from `config.search_roots` (examples); 1 is the `match` in [app]:84-87. Changing the element type means 56 edits.
- `RootIndex { .. }`: 1 in production ([engine]:94) and **5** in tests ([engine]:4446, 4467, 4533, 9489, 9575). A new field breaks all five.
- `RootStatus { .. }`: 2 in production ([engine]:274, 287), 1 test helper ([finder]:5732-5741).
- `Key::new(`: 3 in production ([engine]:113, 880, 896), 2 in [engine] tests (9499, 9584), 4 in [saved]:191-194.
- `picker_options(`: [engine]:91, 114, and tests 9502, 9587.
- `set_roots(`: production [engine]:840, 943 and [finder]:2694; tests [engine]:9809, 9823, tests/common/mod.rs:292-293, tests/controls.rs:2584, tests/folder_tree.rs:984, 1003. Five pass `&[]`, two pass `std::slice::from_ref(&path)`. A generic signature would leave the five `&[]` calls without a type.
- `set_search_roots(`: defined [finder]:2679; production [dialogs]:393, 464, 470, 633; tests tests/common/mod.rs:232, tests/controls.rs:3292, 3298, tests/folder_tree.rs:987.
- `search_roots` compared in tests: tests/controls.rs:3274, 3279, 3288, 3295, all in `settings_dialog_controls` (3235), against `Vec<PathBuf>` values.

**Two ways to hand rules to the engine** [INFERRED design]. (E1) Change `EngineOptions.roots` to locations: one entry point, 56 literal edits. (E2) Leave `roots: Vec<PathBuf>` meaning today's rules, add a second setter that takes locations, and have [app]:83-92 pass `Vec::new()` and call the setter unless indexing is held: no test literal changes, two entry points. `Engine::new` already skips `set_roots` for an empty list ([engine]:837-841).

### [saved]

- 36-46 `Key` and `Key::new(root, follow_symlinks)`; test `a_key_covers_the_root_and_its_options` (190-195). Section 5.

### App side, only where the three names appear

- [app]:83-92. [finder]:2679-2698. [fda]:125.
- [dialogs]:351 (read), 364-397 (rows; 365 matches status by path, 385-394 removes with `**r != remove`), 432-433 (`roots.contains(&disk_root)`), 452-456 Add Folder…, 459-466 Index Entire Disk (`set_search_roots(vec![disk_root.clone()], cx)`), 468-473 Reset, 620-639 `prompt_add_root` (`roots.extend(paths); roots.dedup();`).
- examples/drive.rs:28, examples/screenshot.rs:126, examples/terminals.rs:35 pass `config.search_roots` on.
- [server]:343-364 and [protocol]:43-55, [nu]:279-283 if a location's rules are reported. tests/server.rs:100-104 asserts only `status["roots"]` has one entry.
- Text that states today's skipping: [manual]:273, 316, 392-400, 1015-1024, 1045, 1093, 1130; README.md:106; [dialogs]:1135 ("Hidden files are only indexed inside git repositories.").

## 3. settings.json: keeping the plain path, and what an older fffinder does

**How the file is read and written today** [READ]

- Read: `Config::read_from` ([config]:681-699) does `serde_json::from_str(&text).ok()?`. Any failure, such as a wrong type in any field or an unknown enum word, makes the whole file unreadable. `load_from` then returns `Config::default()` (668-670); `Settings::reread_file` keeps what it has ([settings]:149-161).
- Unknown fields are accepted: no `deny_unknown_fields` anywhere in crates/ or src/. Missing fields take defaults (`#[serde(default)]` at [config]:204, 341, 417). Numbers out of range are kept and clamped where used (465-471, 729-809).
- Write: `save_to` serialises the whole struct and renames a temporary file into place (832-835, 532-547). `save_changes` (854-866) reads the file, merges the changed fields (635-643) and writes; when the file cannot be read it calls `set_aside_bad_file` (873-891), which renames it to `settings.bad.json` (`settings.bad-2.json`, ...) and then writes all of the in-memory settings. The app writes 400 ms after a change and at quit ([settings]:18, 128-142, 195-205).
- Environment: only folders are overridden, `FFFINDER_CONFIG_DIR` and `FFFINDER_DATA_DIR`, each also under the older `FFF_FINDER_` prefix ([config]:32-38, 479-495). Nothing overrides a setting.
- Entries are not validated in [config]. The engine drops a path that is not a directory at `set_roots` ([engine]:4322-4324) and leaves the settings alone.

**What an older fffinder does with an object inside `search_roots`** [READ for each step; the sequence is INFERRED, not run]

1. At launch the parse fails, so it runs on defaults: search location home, default favourites and so on. The file is untouched.
2. At its first settings write it renames the file to `settings.bad.json` and writes defaults plus that change. Normal use makes that write within moments: going to a folder sets `last_folder` and saves ([finder]:1382-1385).
3. Nothing is deleted, but the owner's settings are no longer in `settings.json`; a newer fffinder started afterwards reads the defaults file.
4. This holds for v0.3.0 to v0.6.0 and for this branch at `9ee5c9d` (its [config] differs from 0.6.0's only by `typos` and `SmartFolder::summary`). v0.2.0 has no set-aside and overwrites (`git show v0.2.0:crates/fffinder-core/src/config.rs`, 405-409, 462-470).
5. The same happens with versions side by side: `fff pick` starts whichever binary `app-binary` finds first, such as /Applications/fffinder.app ([nu]:97-120). An older one would move the file aside while a newer window runs, and that window adopts the defaults at its next new tab or window ([settings]:149-161).

**Shape A, the write-up's example: string or object in `search_roots`** [INFERRED design, not compiled]

```rust
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(from = "LocationInFile", into = "LocationInFile")]
pub struct SearchLocation { pub path: PathBuf, pub rules: IndexRules }

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum LocationInFile {
    Path(PathBuf),
    WithRules { path: PathBuf, #[serde(default)] rules: Vec<String>,
                #[serde(default)] <switch 1>: bool, #[serde(default)] <switch 2>: bool },
}
```

Writing a location with default rules as `Path` keeps the file byte for byte as today, and an older fffinder reads it. In the file:

```json
"search_roots": [
  "/Volumes/Work",
  { "path": "/Users/me", "rules": ["!Library/Preferences"], "<switch 1>": false, "<switch 2>": true }
]
```

As soon as one location has rules, an older fffinder does steps 1 to 3 above.

**Shape B: `search_roots` untouched, rules in a sibling field** [INFERRED design]

```json
"search_roots": ["/Volumes/Work", "/Users/me"],
"search_rules": { "/Users/me": { "rules": ["!Library/Preferences"], "<switch 2>": true } }
```

A `BTreeMap<String, IndexRules>` with `#[serde(default, skip_serializing_if = "BTreeMap::is_empty")]`, keyed by the path as text; `terminals` ([config]:258) and folder views (crates/fffinder-core/src/folder_views.rs:25-26) are keyed the same way. An older fffinder reads the file whole, indexes with today's rules, and drops the unknown field at its first write, since a write re-serialises its own struct: the rules are lost, every other setting is kept. Cost: two structures to keep in step, and the map's key must be the same text as the entry in `search_roots`.

**Shape C**, a file of its own beside `window.json` ([config]:593-595), is the only one an older fffinder cannot damage, but the rules then live outside `Config`, its merging and the manual's table.

I recommend B if a downgrade or two versions side by side must not cost the other settings, and A if one structure matters more. No new `settings_version` is needed for either; an older build leaves a higher number alone ([config]:704-706).

## 4. Rebuilding one location when only its rules change

[READ] `set_roots` ([engine]:846-869) normalises, calls `keep_saved`, and then for each wanted root does `if let Some(existing) = indexes.roots.iter().find(|r| &r.path == root) { keep.push(existing.clone()); continue; }` (853-856). The path is the whole test. Anything else is started fresh (857) and, when saving is on, `restore_and_save` runs (859-861). `indexes.roots = keep` (867) drops the rest.

What must change:

1. Keep an index only when path **and** rules are equal. A fresh `RootIndex` is the way to apply new rules: [READ] the picker has no setter for its ignore options ([fff]/src/file_picker.rs:729, 848-851).
2. Cancel what is dropped. [READ] `set_roots` does not, and `Engine::drop` does ([engine]:2555-2562). The old index's `restore_and_save` thread holds a clone and waits in `wait_for_scan(Duration::MAX)` ([engine]:112-124), so its picker is not dropped and its post-scan work runs to the end. [READ] The walk takes no cancel flag ([fff]/src/walk/zlob.rs:27-35), so a walk under way finishes even when cancelled. The backlog brief fffinder-notes/briefs/adhoc-index-feedback.json asks for the same cancel.
3. The old saved file goes by itself: `keep` removes every file whose stem is not a wanted key ([saved]:75-90), and the old thread's late `save` is refused because its key is no longer wanted ([saved]:94-98).
4. Carry rules through `set_search_settings` ([engine]:941-945) and `normalize_roots`.
5. Making the search on screen follow is not done by the engine today. [READ] `index_search_roots` only polls the status afterwards ([finder]:2690-2698), unlike `update_search_settings`, which reruns the search ([finder]:2726-2731). The poll reruns it only if it saw the index scanning and then not ([finder]:2632-2640); [INFERRED] a small folder can finish before the first read, and then nothing reruns. Counting a rescan in `Changes` from every `set_roots` would break `Ui::reindex` (tests/common/mod.rs:286-295, used 24 times in tests/finder.rs), whose contract is that `set_roots` counts no change; counting only for a location whose rules changed would not.

## 5. Saved indexes

[READ] `Key(String)` is `stable_name(root bytes followed by one byte for follow_symlinks)`, FNV-1a as 16 hex digits ([saved]:27-34, 41-46). Files are `<key>.scan` and `<key>.added` (13-15, 69-71). `open` loads the scan and calls `FilePicker::new_from_snapshot(picker, frecency, options, scan)` (136-159).

What to add: the rule lines in order (later lines win in gitignore syntax, so order is part of the meaning) and the two switches. [READ] The library leaves this to the caller: a snapshot "contains root-relative names and metadata" and "the caller checks that its file set and ignore policy match" ([fff]/src/file_picker/layer_ops.rs:460-464).

What happens to files saved under the old key depends on the encoding:

- If the key for default rules stays byte-identical (hash `path ++ [follow]` as today and append more bytes only for non-default rules), every index saved by 0.6.0 keeps opening. An unambiguous extension is `++ [0x00, flags] ++ (line ++ [0x00])*`: neither a path nor a rule line can hold a NUL. [INFERRED design]
- If the encoding changes for everyone, the first `set_roots` deletes every old file ([saved]:75-90, called at [engine]:849), and that one launch has no saved index to answer from.
- For a location whose rules change, the old file is deleted at that `set_roots`, before the new scan has been saved. Quitting during that scan leaves no saved index: `save` returns when `export_layer(0)` gives nothing ([saved]:101-107).

Pins, computed with Python FNV-1a that reproduces the repo's two pinned values ([saved]:198-201): `Key::new("/a", false)` is `ee2a3f17e6850777` and `Key::new("/a", true)` is `ee2a3e17e68505c4` on Unix.

[READ] `new_from_snapshot` takes no ignore options and builds its picker with `Default::default()` ([fff]/src/file_picker/layer_ops.rs:431-440). [INFERRED] That is harmless for searching the snapshot, since nothing is walked or watched there, but the snapshot picker of a disable_git location discovers git anyway; `SavedIndexes::open` already pauses git status first ([saved]:147).

## 6. Temporary indexes and Search Only in a folder

[READ] `indexes_for(Some(scope))` ([engine]:1244-1276) returns every location with `scope.starts_with(&r.path)` (1250-1258). Only when there is none does it reuse a temporary index with `r.path == scope` (1259) or start one with `RootIndex::start(scope, &self.frecency, self.watch, &self.search_settings())` (1263), keeping three (`MAX_ADHOC`, 37). Temporary indexes are never saved.

- **A folder inside a location** never gets a temporary index, so the location's rules decide. When the folder lies in a part the rules leave out, `search_root` narrows to it with a glob ([engine]:1499-1507) and finds nothing; the answer has `indexing: false` and `pending(scope)` is 0, and `grep` behaves the same (1844-1850). The window says "No Results" and "The search looked only in “Preferences”." ([finder]:5200-5237). The write-up's statement is right, and nothing tells the user that the folder is outside the index.
- **The owner does not want a temporary index there**, so `indexes_for` keeps its branch order. If the window should say why, the engine has the means: `holds_folder(picker, base, dir)` ([engine]:3786-3800) is a binary search over the index's folders, and [READ] the zlob walk records every folder it visits, empty or not ([fff]/src/walk/zlob.rs:120-133). "On disk and not held" is the signal. [INFERRED design]
- **A folder outside every location** has no location to take rules from. Passing default rules at 1263 keeps today's behaviour and [manual]:400 true. The match at 1259 needs no rules while that holds.
- **A location inside another** is dropped by `normalize_roots`, so its folder counts as inside the outer one.
- **A folder that only looks inside a location**, through a link that leads out, is respelled to its real path ([engine]:4410-4411) and gets a temporary index.
- `set_roots` does not touch `adhoc`; `set_search_settings` clears it when it rebuilds ([engine]:942).

## 7. Tests

**Which existing engine tests assert today's skipping: none.** [READ] In [engine]'s test module (from line 4440, 108 tests) the words node_modules, gitignore, ignored, target/debug, __pycache__ do not occur. `Library` and dot names occur only in `recents_is_told_of_the_files_it_would_show` (6063-6113, synthetic watcher events at 6088-6102), in `a_hit_that_isnt_shown_takes_no_place_under_the_limit` (8264-8292) and `names_that_arent_shown_dont_leave_a_sorted_list_short` (8396-8433), which work on `RawHit` values, and in a rerank case (5014-5015). No test builds an index over a hidden file, a `.gitignore` or a folder of the built-in list. The UI fixture has a `.secret` (tests/common/mod.rs:44), used only for folder listings (tests/controls.rs:501-505, 3247; tests/finder.rs:1942-1944; tests/settings.rs:73).

**Existing tests the feature switch touches without any rule** [INFERRED from what they exercise]: `glob_finds_files_inside_bundles` (4944), `globs_follow_the_letter_case_setting` (6281), `a_folders_glob_has_its_name_letter_for_letter` (9125), `a_search_of_one_folder_takes_the_folders_name_letter_for_letter` (9138), `a_content_search_of_one_folder_never_looks_outside_it` (9235); the link tests `forgets_what_a_link_spells_another_way` (5277) and `a_folder_given_through_a_link_is_searched_where_it_is` (7685); the watcher tests `leaves_a_watched_folder_to_the_watcher` (5508), `an_index_reports_the_files_that_come_and_go` (6202), `a_restored_root_catches_up_and_is_watched` (9730), `a_restored_root_reports_its_changes_once_it_is_scanned` (9756).

**Where new tests go**

- A rule brings a built-in folder back, by name and by contents, and a location without it still leaves it out: beside `searches_a_folder` (7568-7630), which already searches and greps one folder. `node_modules` is the safe folder: it has no slash and no dot. Put `target/debug` at the location's top level, or test both depths on purpose (open question 1).
- Two locations with different rules: beside `equal_matches_list_the_one_that_changed_last_first` (8104), which has `roots: vec![dir.join("a"), dir.join("b")]`. A location inside another: beside `a_root_inside_another_counts_once` (5551).
- Changing rules rebuilds that index and keeps the others: beside `saved_indexes_go_with_their_root_or_the_setting` (9793), which already drives `set_roots` and `set_search_settings`. Identity of a kept index can be asserted with `Arc::ptr_eq` on `RootIndex.watches`; `SharedFilePicker` derives only `Clone, Default` ([fff]/src/shared.rs:46-47). Add a case that a Search Engine switch keeps the rules.
- A saved index made under other rules is not opened: beside `a_saved_index_answers_until_the_scan_ends` (9472) and `a_damaged_saved_index_is_scanned_again` (9772), with the helpers `saved_dirs`, `saving_engine`, `wait_until`, `saved_files`, `save_once` (9419-9469). The key itself: [saved]:190-195, with a pin that the default-rules key is today's.
- Temporary indexes: beside the "folder outside the search locations" part of `a_saved_index_answers_every_search_as_the_scanned_one_does` (9670-9683) and `a_folder_given_through_a_link_is_searched_where_it_is` (7718).
- Settings: beside `upgrades_old_settings_once` ([config]:1238), `round_trips` (898) and `tolerates_partial_files` (1325): plain paths read as before and write back byte for byte; a location with rules round-trips.

## 8. Found on the way

- **A hand edit of `search_roots` is shown but not indexed until restart.** [READ] `adopt_settings` ([finder]:3591-3650) handles favourites, appearance, scale, sidebar, hidden files and columns, and never calls the engine; `set_roots` is reached only through `index_search_roots`. Rules edited by hand in settings.json would not rebuild anything while the app runs.
- **"Itself a git repository" is not exact.** [READ] `Repository::discover` looks up the hierarchy ([fff]/src/scm/git/backend.rs:12-15; ~/.cargo/registry/src/index.crates.io-*/git2-0.21.0/src/repo.rs:246-250) and a location at or below the working tree is accepted ([fff]/src/scm/backend.rs:54-70). A location inside a repository is indexed with git's rules: hidden files in, built-in list off. [manual]:396 says "itself".
- **Recents may come out short once a location holds everything.** [READ] `recents` takes the `(limit * 4).max(4_000)` best of an empty query per location ([engine]:1742-1752) and then drops hidden names and anything under a `Library` ([engine]:1758, 2983-2985). [INFERRED] With caches and preferences in the index, the newest candidates can be mostly files that are then dropped.
- **Add Folder… removes only neighbouring duplicates** ([dialogs]:630-633, `dedup`). With rules, two rows for one path mean the first one's rules win in `normalize_roots`.

