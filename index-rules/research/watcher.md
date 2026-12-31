# The watcher, rescans and single-path checks in fff-search 0.12.1

Research for `briefs/index-rules-per-location.json`, read-only, 30 Dec 2026, on the owner's Mac. Reader: `read:watcher`. Nothing here was built or run.

## Key facts

- **On macOS (and Windows) the watcher registers one recursive watch on the location root; per-directory watches are used on Linux only.**
  - Basis: read-in-source. Evidence: ~/.cargo/registry/src/index.crates.io-*/fff-search-0.12.1/src/watcher/background_watcher.rs:84-98 (use_recursive for macos/windows), 252-257 (recursive watch on base_path), 258-332 (Linux per-directory branch)
- **The watcher debounces at 50 ms with a 25 ms tick, uses notify's CORE event mask, no file-id cache, and leaves the FSEvents latency at notify's default of zero.**
  - Basis: read-in-source. Evidence: fff-search-0.12.1/src/watcher/background_watcher.rs:50, 201-215, 245-249; notify-9.0.1/src/config.rs:266-279; notify-9.0.1/src/fsevent.rs:1265-1270; notify-debouncer-full-0.8.0/src/cache.rs:93-116
- **Events from skipped folders are delivered by the OS today and dropped in the handler by IgnoreFilter::is_ignored; the watch itself does not depend on the index rules.**
  - Basis: read-in-source. Evidence: fff-search-0.12.1/src/watcher/background_watcher.rs:84-90 (design comment), 536-562 (classification), 1043-1063 (is_ignored)
- **Under the zlob walker the watcher's filter asks the rule object kept from the last walk: a hidden-component test first when skip_hidden is set, then zlob's rules.**
  - Basis: read-in-source. Evidence: fff-search-0.12.1/src/walk/mod.rs:28-64; src/file_picker.rs:135-136, 820-826, 2404, 2503; src/watcher/background_watcher.rs:390-400, 1044-1052
- **The built-in IGNORED_DIRS list and the hidden skip are applied by the zlob walk only when there is no repository and disable_git is off; extra_ignore is appended after the built-ins and still applies under disable_git.**
  - Basis: read-in-source. Evidence: fff-search-0.12.1/src/walk/zlob.rs:36 (use_non_git_defaults), 38-46 (flags), 59-74 (defaults chained with extra_ignore), 206-210 (skip_hidden stored in the rules)
- **IgnoreFilter is given only disable_git of the options. Without a rule object it falls back to libgit2 for a repository, to 'not ignored' under disable_git, and otherwise to a substring match over IGNORED_DIRS that knows nothing of extra_ignore.**
  - Basis: read-in-source. Evidence: fff-search-0.12.1/src/watcher/background_watcher.rs:1019-1063; src/ignore.rs:82-97
- **A changed .gitignore (unless disable_git) or .ignore (unless disable_ignore_files) in a folder that is not ignored makes the watcher ask for a full rescan.**
  - Basis: read-in-source. Evidence: fff-search-0.12.1/src/watcher/background_watcher.rs:471-495 (gating at 472-473)
- **A new directory is walked from itself when extra_ignore is empty and from the location root with a scope when extra_ignore is not empty; the subtree walk's results are filtered again with the root's rules.**
  - Basis: read-in-source. Evidence: fff-search-0.12.1/src/watcher/background_watcher.rs:553-558, 860-912 (walk base and scope at 879-884, second filter at 902-912); src/walk/zlob.rs:99-107
- **zlob's walker tests hidden names before any rule, asks the extra rules with the walk-root-relative path and lets their verdict decide over .gitignore files, and does not descend into an ignored directory.**
  - Basis: read-on-web. Evidence: https://docs.rs/crate/zlob/1.8.4/source/zig-src/walker/worker.zig (processEntry); https://docs.rs/crate/zlob/1.8.4/source/zig-src/walker/ignore_rules.zig (isIgnoredResolved)
- **zlob treats an ignore line with an inner slash as anchored and compares it with the whole walk-root-relative path; its rules query does an lstat and reports a path it cannot stat as ignored.**
  - Basis: read-on-web. Evidence: https://docs.rs/crate/zlob/1.8.4/source/zig-src/gitignore.zig (parseLine, checkInode, matchAnchoredLiteralDir); https://docs.rs/crate/zlob/1.8.4/source/zig-src/walker/ignore_rules.zig (isIgnoredPath); https://docs.rs/zlob/1.8.4/zlob/walk/struct.IgnoreRules.html
- **Under zlob the multi-segment built-ins (Library/..., target/debug, go/pkg/mod, ...) apply only directly under the location root, while today's ripgrep walker applies every built-in at any depth.**
  - Basis: inferred. Evidence: fff-search-0.12.1/src/ignore.rs:67-80 (override pattern built at line 73 with a leading **/); src/walk/zlob.rs:59-74 (entries passed unchanged); combined with zlob's anchoring read on the web
- **FilePicker::handle_create_or_modify and add_new_file apply no ignore rule; remove_file_by_path and remove_all_files_in_dir only tombstone.**
  - Basis: read-in-source. Evidence: fff-search-0.12.1/src/file_picker.rs:1940-1949, 1999-2002, 2019-2051, 2109-2123
- **There is no public way to ask whether a path is ignored and no setter for the ignore options: ignore_rules() is crate-private and ignore_options() only reads.**
  - Basis: read-in-source. Evidence: fff-search-0.12.1/src/file_picker.rs:820-826, 848-851; https://docs.rs/fff-search/latest/fff_search/file_picker/struct.FilePicker.html (shows 0.12.1; method list has neither)
- **The ignore options are stored in the picker and copied from it for every rescan, including the git discovery.**
  - Basis: read-in-source. Evidence: fff-search-0.12.1/src/file_picker.rs:729, 1130, 1267-1285; src/scan.rs:119-129 (options at 126), 210, 225-233
- **The watcher keeps its own copy of the options from when it is created after the first scan and is never restarted by a rescan.**
  - Basis: read-in-source. Evidence: fff-search-0.12.1/src/scan.rs:124 ("the watcher is independent of rescan, it is not restarting EVER"), 316-349 (options at 327-333); src/watcher/background_watcher.rs:32-39, 106, 115
- **new_with_shared_state_and_ignore_options replaces the picker inside the given SharedFilePicker, and on a build without the zlob feature returns Error::WalkFailed for any non-default option.**
  - Basis: read-in-source. Evidence: fff-search-0.12.1/src/file_picker.rs:1154-1245 (guards at 1160-1172, replacement at 1215-1219)
- **The watcher may add at most 1024 files between two scans (tombstoned ones count); past that, or for a batch of more than 4096 paths, it asks for a full rescan.**
  - Basis: read-in-source. Evidence: fff-search-0.12.1/src/constants.rs:22; src/file_picker.rs:949-951, 2004-2017; src/watcher/background_watcher.rs:565-577, 681-687, 727-738
- **Watcher-asked rescans are throttled to one per 30 s, or one per 5 min without a repository and with at least 1,000,000 live files; explicit rescans are never throttled.**
  - Basis: read-in-source. Evidence: fff-search-0.12.1/src/constants.rs:25-32; src/rescan_throttle.rs:28-59; src/shared.rs:216-256
- **When the index overflows while a new directory is being indexed, the watcher starts an explicit, unthrottled full rescan.**
  - Basis: read-in-source. Evidence: fff-search-0.12.1/src/watcher/background_watcher.rs:941-967 (trigger_full_rescan_async at 955); src/shared.rs:181-184
- **A rescan with the content index on rebuilds the whole bigram index, reading every non-binary file up to 2 MB.**
  - Basis: read-in-source. Evidence: fff-search-0.12.1/src/scan.rs:391-412; src/index/bigram_filter.rs:1182-1285; src/constants.rs:9
- **The frecency and query databases are keyed by blake3 hashes of paths (and the query text); no option enters a key.**
  - Basis: read-in-source. Evidence: fff-search-0.12.1/src/dbs/frecency.rs:227-243; src/dbs/query_tracker.rs:144-163
- **A saved snapshot records no options, rules or base path, its label has no public setter, and a picker opened from a snapshot gets default ignore options and no rule object.**
  - Basis: read-in-source. Evidence: fff-search-0.12.1/src/index/snapshot.rs:17-48, 55-63, 78-80; src/file_picker/layer_ops.rs:364, 425-458 (default options at 438), 465-494
- **fff-search's own build script panics when the zlob feature is on and `zig version` cannot be run; Zig is not on PATH on this Mac and fffinder's CI installs none.**
  - Basis: read-in-source. Evidence: fff-search-0.12.1/build.rs:19-26, 47-54; `command -v zig` printed nothing; .github/workflows/ci.yml:8-36
- **fffinder's engine starts every index with default rules, keeps an index by path equality, drops nested locations, lets the covering location answer a scoped search, and keys saved indexes by root path and the symlink flag only.**
  - Basis: read-in-source. Evidence: crates/fffinder-core/src/engine.rs:81-102, 853, 857, 1244-1276, 4318-4332; crates/fffinder-core/src/saved_index.rs:38-46
- **No test in fff-search 0.12.1 uses extra_ignore, and every watcher test runs with default options; the engine's only rule-like code is the Recents filter, and it hides a search hit by the item's own name only.**
  - Basis: read-in-source. Evidence: fff-search-0.12.1/src/walk/mod.rs:398-465 (the one test with options, walker-level); src/watcher/rescan_tests.rs:952-953; src/watcher/background_watcher.rs:1272, 1362; crates/fffinder-core/src/engine.rs:2649-2672, 2981-2994

## Where the write-up is wrong or incomplete

- Build requirement is understated. The write-up says zlob ships prebuilt libraries and needs Zig only without one. fff-search 0.12.1's own build.rs panics whenever the zlob feature is on and `zig version` cannot be run (build.rs:19-26, 47-54), whatever the zlob crate does. Zig is not on PATH on this Mac and the CI workflow installs none on its three systems.
- The pointer 'background_watcher.rs:1025-1060 takes the options into account' is only partly right. Those lines are IgnoreFilter, which receives disable_git alone and uses it only in a fallback. extra_ignore is honoured elsewhere: through the rule object the walk keeps (walk/mod.rs:52-64, file_picker.rs:2404/2503). disable_git and disable_ignore_files also gate the rescan on ignore-file changes (background_watcher.rs:472-473). The fallback heuristic at 1056-1061 does not know extra_ignore at all.
- Not stated, and it changes what today's locations hold [inferred from zlob sources read on the web]: under zlob the built-in entries with a slash (all the Library/... ones, target/debug, go/pkg/mod, .cargo/registry, ...) are anchored at the location root, while today's ripgrep walker applies them at any depth (ignore.rs:73). For a location such as /Users or / the per-user Library folders would be indexed after the walker switch with no rule at all.
- 'disable_git ... so everything but .git is indexed' is imprecise: rules from .ignore files still apply unless disable_ignore_files is also set (walk/zlob.rs:41-43; the upstream test at walk/mod.rs:456-460 asserts exactly that). extra_ignore also still applies under disable_git (zlob.rs:59-74).
- 'the hidden-file skip stays' is right but incomplete: a `!` rule can never bring back a hidden entry, in the walker or in the watcher, because both test hidden before any rule. Hidden files come in only with disable_git. A `!` rule also cannot re-include anything below a directory that stays ignored, and its verdict overrides nested .gitignore files.
- 'Changing a location's rules rebuilds that location's index only' has no path in the code yet: the library has no setter and never restarts the watcher (scan.rs:124), so a new picker is needed; the engine keeps an index when the path is unchanged (engine.rs:853) and otherwise rebuilds every index (935-943).
- Plan item 4 says temporary indexes 'follow' but not with which rules: indexes_for starts them with the global settings only (engine.rs:1263), and normalize_roots drops a location nested in another (4318-4332), so a skipped folder cannot be given its own location beside its parent.
- The risk 'check that a re-included folder is really followed' has an answer by reading (yes under zlob, via the same rule object), but nothing upstream tests it, and there is one inconsistency the write-up does not mention [inferred]: with an empty extra_ignore the walk of a new directory anchors the built-in list at that directory (background_watcher.rs:879-884), so it can skip files a full scan keeps.
- Saved indexes: besides the key, the library opens a saved snapshot with default ignore options and offers no way to pass others (layer_ops.rs:438); harmless for searching, but that picker discovers git even where the location says disable_git.

## Open questions

- Does a build on zlob confirm that the rule object is always present after a walk, and that a folder re-included by a `!` rule is followed for a new file, a new subdirectory, a folder moved in, and after a rescan? Nothing upstream tests it.
- Under zlob, are the Library/... and target/debug built-ins really applied only directly under the location root? If so, is it acceptable that /Users or / as a location indexes every user's Library/Caches and Containers by default, and should fffinder add its own any-depth rules to keep today's behaviour?
- With an empty extra_ignore, does the walk of a new directory wrongly skip `target/debug` or `Library/Caches` directly inside it until the next rescan? Would always passing one rule (forcing walks from the root) be an acceptable cure, given its cost per new directory?
- Which mode serves the owner's goal: everything in (disable_git, plus disable_ignore_files) with exclusions through extra_ignore, or targeted `!` rules? Hidden files can only come in the first way, and that way also switches git status off for a location that is a repository.
- On a real home folder with Library/Caches, Containers and node_modules included: how many files and how much memory, how long does a walk and a bigram rebuild take, and how often do rescans fire and for which cause? A build with the rescan-stats feature can count them.
- Should a rules change replace the picker inside the same SharedFilePicker (keeps Watch subscriptions, index empty until the scan ends) or build a new RootIndex as today (old index and its watcher stay alive while a Watch exists)? Should the old index keep answering until the new scan ends?
- When hidden files are indexed, does the engine need to keep ~/.Trash and the contents of dot-folders out of results, or should fffinder always add its own exclusion rules for them?
- Without Full Disk Access, does lstat fail for paths in protected folders, so that zlob's query reports them as ignored and the watcher drops their events?
- Does any `zig` on PATH satisfy fff-search's build check (it only runs `zig version`), and is there an upstream issue or a newer release that drops the check when zlob's prebuilt library is used?
- What should a build without zlob do with a location that has rules: today the constructor's error would leave that location silently without an index.

## Risks

- Rescan storms: with noisy folders included, the watcher's cap of 1024 added files is reached routinely; rescans then run at the throttle's pace, and overflow in a new directory triggers an unthrottled one. Each is a full walk plus, with the content index on, a full bigram rebuild.
- With extra_ignore not empty, every new directory is indexed by a walk from the location root down to it; many new directories under a large parent (an npm install in a re-included node_modules) repeat that work.
- The walker switch changes more than the walk: the built-in list is matched differently (root-anchored), and for locations that are repositories the watcher's filter moves from libgit2 to zlob's rules. Every index is affected, with or without rules.
- The build breaks wherever Zig is missing: this Mac, and all three CI systems as configured.
- Hidden files indexed through disable_git bring ~/.Trash, ~/.cache and similar into search results, because the engine hides hits by their own name only; trashed items would be found in the Trash.
- Search churn in the app: the engine counts every created, removed or renamed file and keeps 512; a noisy included folder makes every search on screen run again and again.
- disable_git switches off git status and git recency for a location that is a repository, and moves a large one to the 5-minute rescan pace.
- A rebuilt location can leave its old index and FSEvents stream alive while a Watch subscription exists, and that subscriber stops hearing changes. With rules in the saved index's key, a rules change also leaves the location without an answer until the new scan ends.
- The app's own add calls bypass all rules; anything added that way against the rules disappears at the next rescan. Today's remember is safe, but new callers would not be.
- zlob's rule query does an lstat per call and treats a path it cannot stat as ignored; cost per event rises and permission failures look like ignores.
- The findings about zlob were read on the web through an excerpting fetch, not in a local copy, and nothing was run; the anchoring and the always-present rule object are the two that most need a test.
- On Linux, re-including node_modules adds an inotify watch per directory and can exhaust the user's watch limit; the watcher then stops registering after 16 consecutive failures.

---

## The full digest

# Watcher, rescans and single-path checks in fff-search 0.12.1, and what per-location index rules mean for them

## How this was read

- Nothing was run and no file was changed. fffinder is at `9ee5c9d` (`the code checkout`).
- **Read locally** (pinned sources): `~/.cargo/registry/src/index.crates.io-*/fff-search-0.12.1` (called `fff/` below), and beside it `notify-9.0.1`, `notify-debouncer-full-0.8.0`, `notify-types-2.3.1`.
- **Read on the web**: zlob 1.8.4 is not in the local registry (fffinder builds with the ripgrep walker), so its Zig sources were read in the docs.rs source browser (`https://docs.rs/crate/zlob/1.8.4/source/zig-src/...`) through a fetch tool that returns excerpts. Those statements are marked **[web]**, carry no line numbers, and should be re-checked once the crate is on disk.
- docs.rs "latest" showed 0.12.1 on the day of reading (`https://docs.rs/fff-search/latest/fff_search/file_picker/struct.FilePicker.html`), so documentation and pinned source are the same version.
- Statements marked **[inferred]** are conclusions, not something a line says.

## Short answers

1. Under the zlob walker every way into the index after the first scan is decided by the rule object the last walk kept (built-in list + `extra_ignore` + the `.gitignore`/`.ignore` files it met, plus a skip-hidden flag). By reading, a folder brought back by a `!` rule is scanned and then followed. Exceptions: hidden entries can never be brought back by a rule; the app's own add calls apply no rules at all; one fallback heuristic ignores `extra_ignore` but is not reachable in fffinder's flow; and with an empty `extra_ignore` the walk of a newly created directory anchors the built-in list at that directory [inferred]. Nothing upstream tests any of this.
2. On macOS it is one recursive FSEvents stream per index. Events from skipped folders already arrive today and are dropped in the handler. Including noisy folders adds index work and, above fixed thresholds, full rescans. No numbers: nothing was measured.
3. The options are stored in the picker and reused by every rescan. The watcher holds its own copy and is never restarted. There is no setter, so new rules mean a new picker.
4. Nothing the library persists depends on the options, and a saved snapshot does not record them.
5. The engine has no copy of the built-in list, but several of its assumptions break (listed in section 5).

Two findings outside the watcher that the plan depends on are in section 6: Zig is required at build time by fff-search's own build script, and the built-in list is matched differently by the two walkers.

## 1. Each way a file enters or leaves the index after the first scan

### The rule object

- `walk_collect_files` (zlob) computes `use_non_git_defaults = no repo and not disable_git` (`fff/src/walk/zlob.rs:36`). Only then does it add `SKIP_HIDDEN` (44-46) and put `IGNORED_DIRS` in front of `extra_ignore` (59-74). `disable_git` adds the three git-off flags (38-40), `disable_ignore_files` adds `SKIP_DOT_IGNORE` (41-43).
- It returns `WalkIgnoreRules { inner: zlob's retained rules, skip_hidden: use_non_git_defaults }` whenever the defaults are on or zlob returned rules (206-210). zlob's `run` allocates and returns a rules object on every successful walk **[web: `zig-src/walker/walker.zig`, `run`]**, so under zlob this is in practice always present.
- The picker keeps it in `FileSync.ignore_rules` (`fff/src/file_picker.rs:135-136`, set at 2404 and 2503) and hands it out through the crate-private `ignore_rules()` (820-826).
- `WalkIgnoreRules::is_ignored` (zlob, `fff/src/walk/mod.rs:52-64`): first, if `skip_hidden`, any component of the root-relative path that starts with a dot means ignored; then the zlob rules are asked.
- zlob's query (`isIgnoredPath` / `isIgnoredResolved`) **[web: `zig-src/walker/ignore_rules.zig`]**: it does an `lstat` and reports a path it cannot stat as ignored; it walks every ancestor directory; the extra document (built-ins + `extra_ignore`) is asked first with the root-relative path, and when it gives a verdict that verdict decides, over the `.gitignore` chain, in both directions.
- zlob's walker **[web: `zig-src/walker/worker.zig`, `processEntry`]**: tests hidden names first, then `.git`, then the rules; the extra document is asked with the walk-root-relative path; an ignored directory is not descended into.

Consequences, by reading:
- `!Library/Preferences` after the built-in `Library/Preferences`: the later line wins **[web: `gitignore.zig`, `recordMatch`]**, in the walker and in the watcher's query alike, so the folder is scanned and followed.
- A `!` rule must name the skipped directory itself. It cannot re-include something below a directory that stays ignored, because that directory is never listed.
- A `!` rule cannot bring back a hidden entry: walker and watcher both test hidden before any rule. Hidden files come in only with `disable_git` (or when the location is itself a repository).
- `!node_modules` also overrides a nested repository's own `.gitignore` line for `node_modules`, since the extra document decides first.

### Table

| Way | Where | What decides | Options honoured under zlob |
|---|---|---|---|
| Full rescan (explicit, or asked by the watcher) | `fff/src/shared.rs:181-236` → `fff/src/scan.rs:79-148, 192-362` → `fff/src/file_picker.rs:2368-2505` | The same walk as the first scan | Yes: options cloned from the picker (`scan.rs:126`), git discovery gated by `disable_git` (`scan.rs:210`) |
| Snapshot instead of a walk (`SharedFilePicker::import_base`, `FilePicker::import_base`, `import_layer`, `new_from_snapshot`) | `shared.rs:190-201`; `fff/src/file_picker/layer_ops.rs:414-494`; `scan.rs:212-224, 253-255` | Nothing: the snapshot's files are taken as they are; the previous rule object is kept for the watcher | Not checked. The doc comment at `layer_ops.rs:460-464` leaves matching the ignore policy to the caller |
| Watcher: file created or modified | `fff/src/watcher/background_watcher.rs:523-562, 680-708` | `IgnoreFilter::is_ignored` (1043-1063) → the rule object above | `extra_ignore` yes (inside the rules); `disable_git` yes; `disable_ignore_files` yes (rules were gathered without `.ignore`) |
| Watcher: path with a `.git` component | 497-510 | Always skipped | Independent of options; matches the walker (`zlob.rs:95-98, 151-153`) |
| Watcher: `.gitignore` or `.ignore` changed | 471-495 | Asks for a full rescan unless the parent is ignored | `.gitignore` only when not `disable_git`, `.ignore` only when not `disable_ignore_files` (472-473) |
| Watcher: removal | 523-552, 644-670 | No rule: removed if indexed, else treated as a folder prefix | n/a |
| Watcher: new directory (created or moved in) | 553-558 → `IndexNewDir` (234-236) → `index_new_directory` (860-994) | The directory must pass the filter; then a walk (see below) | Yes, with the inconsistency A below |
| Kernel dropped events | 444-458 | Full rescan unless fewer than 16 paths, all files, none ignored | Through the rescan |
| App adds: `handle_create_or_modify`, `add_new_file` | `file_picker.rs:1940-1949, 1999-2002, 2019-2051` | **No ignore check at all** | No |
| App removes: `remove_file_by_path`, `remove_all_files_in_dir` | `file_picker.rs:2109-2123` | Tombstones, no rule | n/a |

A full rescan rebuilds the base from the walk and the watcher's "session" layer from disk (`layer_ops.rs:286-297`), so a file the app added against the rules is gone after the next rescan, and a file the app removed that still exists comes back.

### New directories

`index_new_directory` (`background_watcher.rs:860-994`):
- `extra_ignore` empty → walks from the new directory, no scope (880-881). Results are filtered again with the root's rules (902-912).
- `extra_ignore` not empty → walks from the location root with `scope` = the new directory (882-884). The zlob visitor passes through ancestors of the scope and skips everything else (`zlob.rs:99-107`). No second filter is needed (911).
- One thread, on the watcher's owner thread (890; `background_watcher.rs:130-181`).

### Is the built-in list or the hidden rule applied anywhere without regard to the options?

1. **The fallback heuristic.** When the picker has no rule object, `IgnoreFilter` falls back to: repository → libgit2; no repository and `disable_git` → not ignored; otherwise `is_non_code_directory`, a substring match of `IGNORED_DIRS` anywhere in the root-relative path (`background_watcher.rs:1053-1062`; `fff/src/ignore.rs:82-97`). It takes `disable_git` into account and nothing else: `IgnoreFilter` is given only that one flag (1025-1040). It would drop events in a folder that `!Library/Preferences` brought back. Under zlob it is not reached once a walk has run [inferred from the rule object always being present], and the watcher is installed only after the first scan is committed (`scan.rs:316-349`).
2. **Hidden.** Applied before the rules, on both sides, so consistent. An upstream integration test covers the default case (`fff/tests/new_directory_watcher_test.rs:698-733`).
3. **Inconsistency A [inferred].** With `extra_ignore` empty, default options and a location that is not a repository, the walk of a new directory starts at that directory with the built-in list. zlob anchors a pattern that has an inner slash at the walk root (section 6). So `target/debug` or `Library/Caches` directly inside a newly created or moved-in directory is skipped by this walk, while a full scan from the location root keeps it. The files appear at the next full rescan. The opposite error cannot happen because of the second filter.
4. **The ripgrep build** ignores the options in the walker (`fff/src/walk/ripgrep.rs:20-21`), and the constructor refuses them (section 3).

### Test coverage upstream

No test in the crate uses `extra_ignore`. The only test with non-default options is walker-level, `disable_git_skips_every_git_ignore_source` (`fff/src/walk/mod.rs:398-465`). Every watcher test feeds `WatcherOptions::default()` (`fff/src/watcher/rescan_tests.rs:952-953`; `background_watcher.rs:1272, 1362`). "A re-included folder is followed" is therefore read, not tested, anywhere.

## 2. What the watcher watches on macOS, and what it costs

### What is watched

- macOS and Windows: one recursive watch on the location root. Linux: one non-recursive inotify watch per indexed directory (`background_watcher.rs:84-98, 252-332`). The comment there says the per-process FSEvents stream cap is why, and that the price is filtering events in the handler.
- For a repository, the git metadata directory and its `logs` are watched too (337-345). notify treats a watch inside a recursive root on the same device as covered, with no new stream (`notify-9.0.1/src/fsevent.rs:476-487, 796-802`).
- notify's FSEvents stream: file-level events, no-defer, watch-root (`fsevent.rs:456-458`). Latency is notify's default of zero, which fff does not change (`notify-9.0.1/src/config.rs:266-279`; `fsevent.rs:1265-1270`). The CORE event mask is applied in user space on this backend (`config.rs:155-161`).
- Debouncer: 50 ms timeout, 25 ms tick, `NoCache`, so no tree walk for file ids (`background_watcher.rs:50, 211-215, 245-249`; `notify-debouncer-full-0.8.0/src/cache.rs:93-116`).

So the watch itself does not grow with the folders included. Events under `~/Library/Caches`, `Containers` and `node_modules` are already delivered today and dropped by the filter.

### What including them adds, per event that now passes the filter

- A zlob rules query with an `lstat` [web].
- The picker's write lock for the batch (`background_watcher.rs:625-720`); searches wait meanwhile.
- `handle_create_or_modify`: a stat, a binary sniff of up to 16 KiB for a new file (`fff/src/types.rs:328, 585`), and for a modified base file with the content index on, a read of the whole file up to 2 MB (`file_picker.rs:1980-1991, 2811-2824`).
- A notification to subscribers, which in fffinder is `Changes::note` (section 5).

### Limits that turn event volume into full rescans

| Limit | Value | Where |
|---|---|---|
| Files the watcher may add between two scans (tombstoned ones still count) | 1024 | `fff/src/constants.rs:22`; `file_picker.rs:949-951, 2004-2017`; `background_watcher.rs:681-687, 727-738` |
| Paths in one debounce batch | more than 4096 → full rescan | `background_watcher.rs:565-577` |
| Kernel or client dropped events | full rescan | `background_watcher.rs:444-458`; `fsevent.rs:290-299, 1184-1214` |
| `.gitignore` / `.ignore` written in a non-ignored folder | full rescan | `background_watcher.rs:471-495` |
| Watcher-asked rescans | at most one per 30 s; one per 5 min when there is no repository and at least 1,000,000 live files | `constants.rs:25-32`; `fff/src/rescan_throttle.rs:28-52`; `shared.rs:216-256` |
| Explicit rescans | never throttled, and re-arm the cooldown | `shared.rs:224-225`; `rescan_throttle.rs:54-59` |
| Overflow while indexing a **new directory** | an explicit, **unthrottled** full rescan | `background_watcher.rs:941-967` |
| Scans at a time | one; a request during a scan queues one follow-up | `scan.rs:100-110, 352-361` |
| FSEvents stream roots per process (notify's own guard) | soft `RLIMIT_NOFILE` / 12 | `fsevent.rs:609-624, 1067-1074` |

While a rescan is throttled, new files beyond the cap are not indexed until the next admitted rescan (`rescan_throttle.rs:10-11`).

`launchctl limit maxfiles` on this Mac reports a soft limit of 256, which gives 21 stream roots for an app started from the Dock. fffinder does not raise the limit (no `rlimit` in `src/` or `crates/`). Each index with a watcher uses one root. This does not depend on the rules.

### What one full rescan costs

- The whole walk (`file_picker.rs:2368-2505`).
- With the content index on, the whole bigram index is rebuilt, reading every non-binary file up to 2 MB (`scan.rs:391-412`; `fff/src/index/bigram_filter.rs:1182-1285`; `constants.rs:9`).
- A binary sniff of the other files, skipping those already known as unchanged text (`scan.rs:294-304`; `bigram_filter.rs:1288-1323`).
- On macOS, one channel message per directory to the watcher's owner thread, which does nothing with it (`scan.rs:466-481`; `background_watcher.rs:134-177`).

fffinder's manual gives today's size: about 310,000 files in the home folder, about 3 s for the walk and about 3 minutes for the first binary pass (`docs/manual.md`, "When the index is ready", near line 390).

### Reading of the cost [inferred, not measured]

- With `Library/Caches`, `Containers` or `node_modules` included, the 1024 cap will be reached routinely, so the location will rescan at the throttle's pace. Directory-heavy bursts such as an `npm install` go through the new-directory path, whose overflow rescan is not throttled.
- With `extra_ignore` not empty, every new directory costs a walk from the location root down to it, listing each ancestor directory. For many new directories under one large parent that is repeated work.
- With `node_modules` re-included and git handling on, package `.gitignore` files being written also ask for rescans.
- A build with the `rescan-stats` feature (or a debug build) counts rescans by cause through `SharedFilePicker::rescan_stats()` (`fff/build.rs:6-13`; `fff/src/rescan_stats.rs:129-183`; `shared.rs:203-211`). In a release build without it the counters are compiled out.

On Linux, re-including `node_modules` adds one inotify watch per directory; after 16 consecutive failures the watcher stops registering (`background_watcher.rs:261, 310-317`).

## 3. Where the options live, and what a change requires

- Type: `FilePickerIgnoreOptions { extra_ignore: Arc<[String]>, disable_git: bool, disable_ignore_files: bool }` (`file_picker.rs:699-708`).
- Stored in the private field `FilePicker.ignore_options` (729), set at construction (1130). Public getter `ignore_options()` (848-851). **No setter.**
- Every rescan copies them from the picker into its `ScanConfig` (`scan.rs:119-129`, the options at 126) and uses them for git discovery (210) and the walk (225-233). `collect_files` does the same (`file_picker.rs:1267-1285`). Nothing has to be passed again.
- The watcher receives its own copy when it is created after the first scan (`scan.rs:316-349`, the options at 327-333; `background_watcher.rs:32-39, 106, 115`). A rescan never recreates it; the source says so at `scan.rs:124`: "the watcher is independent of rescan, it is not restarting EVER".
- Only constructor that takes them: `FilePicker::new_with_shared_state_and_ignore_options(shared_picker, shared_frecency, options, ignore_options) -> Result<(), Error>` (`file_picker.rs:1154-1245`). `FilePicker::new` and `new_from_snapshot` use the defaults (1066-1068; `layer_ops.rs:438`).
- On a build without the zlob feature that constructor returns `Error::WalkFailed` for a non-empty `extra_ignore` (1160-1165) or either switch (1166-1172), and for a rule containing NUL on any build (1173-1177).

**So a rules change needs a new picker.** Two ways:

1. Call the constructor again on the **same** `SharedFilePicker`. It puts the new picker in place (1215-1219); dropping the old one cancels its scans and stops its watcher (`file_picker.rs:2287-2296`; `background_watcher.rs:353-376`). A scan of the old picker that is still running discards its result (`scan.rs:248-251`). Watch subscriptions live in the shared handle, not in the picker (`shared.rs:49-57`), and survive when the base path is the same (`fff/src/watcher/watch.rs:453-466`). The index is empty until the new scan commits.
2. A new `SharedFilePicker`, which is what fffinder does today (`RootIndex::start`). The old index goes when its last clone is dropped.

There is no partial rescan in the public API: a full rescan, the new-directory walk, per-path event handling, and a snapshot import are all there is. `SharedFilePicker`'s public methods are at `shared.rs:93-455`.

There is no public way to ask "would this path be indexed?": `ignore_rules()` is crate-private and no `is_ignored` is exported. The only probe is `get_file_by_path` (`file_picker.rs:1921-1925`), which also returns tombstoned entries.

## 4. What the library persists, and whether it depends on the options

| Thing | Key / content | Depends on options |
|---|---|---|
| Frecency database (LMDB) | blake3 of the file's path → access times (`fff/src/dbs/frecency.rs:227-243`); entries older than the history window are purged (122-193) | No |
| Query history database (LMDB) | blake3 of project path and query, and of project path alone (`fff/src/dbs/query_tracker.rs:144-163`) | No |
| Snapshot file (`LayerSnapshot::save`), written only when the app asks | Format tag `FFFRKYV4`, indexable count, path chunks, label, directories, files with size, mtime, binary flag, language (`fff/src/index/snapshot.rs:17-48`) | Does not record options, rules or the base path. The label has a getter only (55-63, 78-80), so the app cannot stamp a rules fingerprint into the file through the public API |
| In memory only | Bigram index and overlay, content cache, the rule object, rescan counters and throttle | Rebuilt per picker |

- A picker opened from a snapshot gets default ignore options and no rule object (`layer_ops.rs:364, 425-458, 465-494`). It has no watcher and does no walk, so that is harmless, except that it discovers git even where the location's rules say `disable_git`.
- The write-up's point that the saved index's key must cover the rules is right, and the file name is the only place the app can put it.
- A history entry for a file that the rules later exclude is simply never matched.

## 5. How fffinder's engine uses these, and which assumptions break

File: `crates/fffinder-core/src/engine.rs` unless said otherwise.

### What it does today

- `RootIndex::start` (81-102) calls `FilePicker::new_with_shared_state` (88-92), so default rules, on a fresh `SharedFilePicker`. An error becomes "cannot index …" (93); `set_roots` only logs it (864), so the location is then silently without an index.
- `picker_options` (300-317) builds `FilePickerOptions` only: watch, symlinks, content index, preload, git recency, and both root/home permissions.
- `restore_and_save` (106-128) keys the saved index with `Key::new(&root.path, settings.follow_symlinks)` (113) and opens it through `FilePicker::new_from_snapshot` (`crates/fffinder-core/src/saved_index.rs:136-159`). The key is root path plus the symlink flag (`saved_index.rs:38-46`); also used at 880 and 896.
- `follow` (216-244) subscribes with an empty pattern and default `WatchOptions` and feeds `Changes::note` (664-716).
- `forget` (2372-2431) calls `remove_file_by_path` (2400) and `remove_all_files_in_dir` (2417). `remember` (2461-2506) calls `handle_create_or_modify` (2498), only for an index without a watcher (2480) and only for entries the index still holds as tombstones (`forgotten_files`, 3815-3847). So `remember` cannot add a file the rules exclude, and both functions are safe as they stand.
- Callers: `src/finder/trash.rs:487` (`forget` + `remember`), `src/finder/mod.rs:2694` (`set_roots`), 2724 (`set_search_settings`), 2420 / 4460 / 4476 (`follow_changes`).

### The engine's own copies of the rules

Searching `engine.rs` for `node_modules`, `IGNORED` and `is_ignored` finds nothing. The only rule-like code is for Recents: `recents_skips` (2981-2985: a hidden name, or a component named `Library`), `recents_shows` (2987-2994) and `inside_package` (2998-3019). They filter results, not the index, and stay correct.

The rest is prose: `engine.rs:2172`; `README.md:106`; `docs/manual.md:273, 316, 392-400` (line 394 says no setting changes what is skipped).

### Assumptions that become wrong

1. **A location is a path.** `set_roots(&[PathBuf])` keeps an index when the path is equal (853) and starts one with the global settings (857). A location whose rules changed and whose path did not would keep its old index. `EngineOptions.roots` (50) and `Config.search_roots` (`crates/fffinder-core/src/config.rs:207`) have the same shape.
2. **Rebuild is all or nothing.** `set_search_settings` compares `index_options()` (`config.rs:392-400`) and rebuilds every index (935-943). A rebuild of one location has no path yet.
3. **Nested locations are dropped.** `normalize_roots` removes a root inside another (4318-4332), and `folder_stats_for` relies on that (2184). So a skipped folder cannot be added as a location of its own next to its parent.
4. **The covering location answers.** `indexes_for` returns the roots containing the scope (1250-1258) and otherwise starts a temporary index with the global settings, so default rules (1263), three at most (37). The first is the reported symptom.
5. **The saved index's key** (see above) does not cover the rules.
6. **Hidden is judged by the item's own name.** `into_hit` marks a file hidden when its name starts with a dot and drops it when hidden files are off (2649-2672). That is enough only because hidden folders are not in a home index. With `disable_git` on such a location, the contents of `~/.cache`, `~/.npm` and `~/.Trash` are indexed and listed with Show Hidden Files off.
7. **The Trash is not indexed.** Comments at 2350-2351 and 3774-3775 assume it. fffinder moves items into `~/.Trash` itself (`src/trash_bin.rs:296`). With hidden files indexed, the watcher adds each trashed item under `.Trash`, where searches find it, and `forget` of a folder there costs a pass over the root's files.
8. **Index changes are rare.** `Changes::note` counts every created, removed and renamed file (699-714) and keeps the last 512 (41, 710-713). `changes_for` answers "anything may have changed" once older ones were dropped (1137-1143), and then every search on screen runs again. A noisy included folder makes that constant. Only the Recents count is protected, by `recents_shows` (678, 691-698).
9. **A rebuilt index and live subscriptions.** A `Watch` keeps a clone of the `SharedFilePicker` (2276-2282), so an old index stays alive, with its watcher, as long as a subscription from `Engine::watch` (2259-2297) exists, and that subscriber hears nothing from the new one. The `followed` flag is per `RootIndex` (77, 216-244); the window asks `follow_changes` again after each search (`src/finder/mod.rs:2420`), so that part recovers.
10. **`disable_git` turns off git for the location.** No repository is discovered (`file_picker.rs:2345-2352`), so `RootStatus.git_repo` (284) is false and git status in hits and in `folder_stats` (2169-2173) is gone. The rescan throttle also moves to the 5-minute pace once there are a million files.
11. **Folder sizes** come from the index (2169-2172; manual line 273), so they change with a location's rules.
12. **A build without zlob.** The constructor refuses the options, and through `RootIndex::start` and `set_roots` (93, 864) the location would silently have no index.

### One thing that composes well

`disable_git` drops the built-in list and the hidden skip, but `extra_ignore` still applies (`zlob.rs:59-74`). So "everything except …" can be expressed, for instance with a rule for `.Trash`. With `extra_ignore` not empty, new directories are walked from the location root (section 1).

## 6. Two findings outside the watcher that the plan depends on

### Zig at build time

fff-search's own build script panics when the zlob feature is on and it cannot run `zig version` (`fff/build.rs:19-26, 47-54`). This is separate from the zlob crate, whose build script does use a prebuilt library when one is available **[web: `https://docs.rs/crate/zlob/1.8.4/source/build.rs`]**. `command -v zig` finds nothing on this Mac, and the CI workflow installs no Zig on any of its three systems (`.github/workflows/ci.yml:8-36`).

### The built-in list is matched differently by the two walkers [inferred from web-read sources]

- ripgrep, today: each entry becomes an override of the form `!**/<entry>/`, so it applies at any depth (`fff/src/ignore.rs:67-80`, the pattern at 73).
- zlob: the entries are passed as they are (`zlob.rs:59-74`) and read as gitignore lines. A line with an inner slash is anchored and compared with the whole walk-root-relative path **[web: `gitignore.zig`, `parseLine`, `checkInode`, `matchAnchoredLiteralDir`]**. No test in that file checks such a pattern against a deeper path.
- So under zlob, `Library/Caches`, `Library/Preferences`, `target/debug`, `go/pkg/mod`, `.cargo/registry` and the other multi-segment entries apply only directly under the location root. Single-name entries (`node_modules`, `__pycache__`, `venv`, `.venv`, `.pub-cache`) still apply at any depth.
- For a location that is the home folder nothing changes for `Library/...`. For `/Users` or `/` ("Index Entire Disk"), each user's `Library/Caches`, `Containers`, `Preferences` and so on would be indexed after the walker switch without any rule. The owner's example names `/Users/` as a location.
- With the switch, the watcher's filter for locations that are repositories also changes: today the ripgrep walker surfaces rules only without a repository (`ripgrep.rs:91-93`), so repositories use libgit2 (`background_watcher.rs:1053-1054`); under zlob they use zlob's rules.
