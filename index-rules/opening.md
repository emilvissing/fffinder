# Step 3 opened: what an index holds today, and what the other walker alone changes

Made in the night of 30 to 31 Dec 2026 on the owner's Mac, by one agent that had read the write-up
(`briefs/index-rules-per-location.json`), the research beside this file (`research/`) and the fff-search documentation.
The owner had decided: start with the first steps, and stop before the design work. Nothing here is design, and
nothing was changed to make a test pass.

## The branches, both on the fork since 31 Dec (pushed at the owner's word)

| Branch | At | What it is |
| --- | --- | --- |
| `index-rules-per-location` | `36ae9f2` | `search-ui-polish` (`c125582`) and one commit: thirteen engine tests that pin what an index holds and skips today. Tests only; the suite passes with them (915 of 915). |
| `index-rules-spike` | `e91a3a0` | The same, then `8db29c1`: fff-search built with its zlob walker, nothing else changed; then `e91a3a0`: a probe file that runs the rule semantics. Not for the trunk. |

## The pin tests

36ae9f2 on `index-rules-per-location` (made from search-ui-polish at c125582): "pin what an index holds and what it skips". One file, crates/fffinder-core/src/engine.rs (+481), 13 engine tests and their helpers (`index_dir`, `make_files`, `git_init`, `held`, `held_by`) placed after `a_root_inside_another_counts_once`, not at the end of the file. Each test builds a small tree under std::env::temp_dir(), indexes it through `Engine`, and compares the complete sorted list of what a name search for `mark` finds (show_hidden on, files only) with a literal list, so one assertion pins both what is found and what is not; git tests also assert RootStatus.git_repo. On today's walker: `cargo fmt --all --check` passes, `cargo clippy --workspace --all-targets -- -D warnings` passes, `FFFINDER_BIN=/usr/bin/false cargo test --workspace --no-fail-fast` gives 915 passed, 0 failed (902 before + 13), run twice (before the commit and again at the end after switching back). The watcher pin passed 25 of 25 runs alone. Body lists what is pinned, `Changelog: none (tests only)`, one trailer, git's configured identity. Deviation from the task text: it said to see how existing tests make a repository, but no fffinder test makes one, so the pins run `git init -q <dir>` (as fff-search's own tests do); the tests therefore need `git` on the machine that runs them.

| Test | What it pins | Seen to fail when | On the zlob walker |
| --- | --- | --- | --- |
| `an_index_outside_git_skips_hidden_files_and_folders` | Location in no repository: `mark.txt` and `folder/mark.txt` are held; `.mark.txt`, `.hidden/mark.txt`, `folder/.mark.txt`, `folder/.hidden/mark.txt` are skipped; git_repo is false. | Expectation changed to include `.mark.txt`: failed with left ["folder/mark.txt", "mark.txt"], right [".mark.txt", "folder/mark.txt", "mark.txt"]. Restored. | Passes (3 of 3 suite runs). |
| `an_index_outside_git_skips_node_modules_at_any_depth` | Location in no repository: `node_modules/` is skipped at the top (also its subfolder) and two folders down (`a/b/node_modules`); `mark.txt` and `a/b/mark.txt` are held. | Expectation changed to include `a/b/node_modules/mark.js`: failed, left ["a/b/mark.txt", "mark.txt"]. Restored. | Passes. |
| `an_index_outside_git_skips_target_debug_at_any_depth` | Location in no repository: `target/debug` is skipped at the top and at `a/b/target/debug` (with its subfolder); the rest of `target` is held (`target/mark.txt`, `target/doc/mark.txt`, `a/b/target/mark.txt`). | Expectation changed to include `a/b/target/debug/mark.txt`: failed, left had only the three `target` files. Restored. | FAILS every run. The index also held `a/b/target/debug/mark.txt` and `a/b/target/debug/deeper/mark.txt`; `target/debug` at the top was still skipped. |
| `an_index_outside_git_skips_library_preferences_and_caches_at_any_depth` | macOS only (cfg). Location in no repository: `Library/Preferences` and `Library/Caches` are skipped at the top, one folder down (`someone/Library/...`, as in /Users) and two down (`Users/someone/Library/...`, as in /); `Library/mark.txt`, `Library/Fonts/mark.ttf` and the other two `Library/mark.txt` are held. | Expectation changed to include `someone/Library/Preferences/mark.plist`: failed, left had the four held files only. Restored. | FAILS every run. The index also held `someone/Library/Caches/mark.txt`, `someone/Library/Preferences/mark.plist`, `Users/someone/Library/Caches/mark.txt`, `Users/someone/Library/Preferences/mark.plist`; the two at the top of the location were still skipped. |
| `an_index_outside_git_holds_what_a_gitignore_there_excludes` | A `.gitignore` at the top of a location in no repository (`mark-ignored.txt`, `ignored/`) and one in a folder below (`mark-inner.txt`) exclude nothing: all six files are held. | Expectation changed to leave out `mark-ignored.txt`: failed, left held all six. Restored. | FAILS every run. The index held only `folder/mark.txt` and `mark.txt`: both .gitignore files applied (`mark-ignored.txt` at the top and in `folder/`, the `ignored/` folder, `folder/mark-inner.txt` all gone). |
| `a_repository_in_a_location_outside_git_keeps_its_own_gitignore` | Location in no repository with a `git init` repository `repo/` below: inside it its `.gitignore` applies (`repo/mark-ignored.txt`, `repo/build/`, `repo/src/mark-ignored.txt` skipped), its rules end at its edge (`mark-ignored.txt` and `build/mark.txt` at the top are held), and hidden files and the listed folders are skipped inside it as around it (`repo/.mark.txt`, `repo/node_modules`, `repo/target/debug`). Held: build/mark.txt, mark-ignored.txt, mark.txt, repo/mark.txt. | Expectation changed to include `repo/mark-ignored.txt`: failed, left had the four files. Restored. | FAILS every run. The index also held `repo/target/debug/mark.txt`; everything else as today (the repository's .gitignore applied, `repo/.mark.txt` and `repo/node_modules` still skipped). |
| `an_index_of_a_repository_holds_hidden_files_and_skips_what_its_gitignore_excludes` | Location that is a `git init` repository: git_repo true; `.mark.txt` and `.hidden/mark.txt` are held; nothing under `.git` is (`.git/mark.txt`); the top `.gitignore` (`mark-ignored.txt`, `build/`) and one in `src/` (`mark-inner.txt`) are applied. Held: .hidden/mark.txt, .mark.txt, mark.txt, src/mark.txt. | Expectation changed to leave out `.mark.txt`: failed, left held it. Restored. | Passes. |
| `an_index_of_a_repository_holds_node_modules_and_target_debug` | Location that is a repository: the built-in list is not applied. `node_modules` and `target/debug` are held at the top and two folders down, and on macOS `Library/Caches` and `Library/Preferences` too. (A global excludes file naming one would change this; this Mac's has none that matches, checked with `git check-ignore`.) | Expectation changed to leave out the node_modules files: failed, left held all seven. Restored. | Passes. |
| `an_index_of_a_folder_in_a_repository_follows_the_gitignore_above_it` | Location `inside/` that is a folder of a repository: git_repo true; the `.gitignore` at the repository's top applies (`mark-ignored.txt`, `build/` skipped); hidden files and node_modules are held. Held: .mark.txt, mark.txt, node_modules/mark.js. | Expectation changed to include `mark-ignored.txt`: failed, left had the three. Restored. | FAILS every run. git_repo was still true, but the index also held `build/mark.txt` and `mark-ignored.txt`: the .gitignore above the location was not applied. |
| `an_index_skips_what_an_ignore_file_excludes_in_git_and_outside` | A `.ignore` at the top (`mark-ignored.txt`, `skipped/`) and one in `folder/` (`mark-inner.txt`) are applied, in a location in no repository and in one that is a repository; the lower one does not reach `other/mark-inner.txt`. Held both times: folder/mark.txt, mark.txt, other/mark-inner.txt. | Expectation changed to include `mark-ignored.txt`: failed on the first pass, left had the three. Restored. | Passes. |
| `an_index_outside_git_follows_an_ignore_file_above_its_location` | A `.ignore` in the folder above a location that is in no repository applies inside the location: only `mark.txt` is held; `mark-ignored.txt`, `skipped/mark.txt`, `folder/mark-ignored.txt` are skipped. | Expectation changed to include `mark-ignored.txt`: failed, left ["mark.txt"]. Restored. | FAILS every run. The index held all four files: the .ignore above the location was not applied. |
| `an_ignore_file_outside_git_brings_back_the_hidden_entries_it_names` | In a location in no repository a `.ignore` with `!.mark.txt` and `!.kept/` brings back `.mark.txt` (at any depth: `folder/.mark.txt` too) and the folder `.kept/` with its ordinary file; a hidden file inside the brought-back folder (`.kept/.mark-other.txt`), `.mark-other.txt` and `.other/` stay skipped. Held: .kept/mark.txt, .mark.txt, folder/.mark.txt, mark.txt. | Expectation changed to leave out `.mark.txt`: failed, left held the four. Restored. (While writing it my own first expectation was wrong and it failed for real: the slash-free `!.mark.txt` also brought back `.kept/.mark.txt`.) | FAILS every run. The index held only `mark.txt`: a `!` line in a .ignore brought back no hidden file or folder. |
| `a_watched_index_outside_git_takes_in_of_what_is_new_what_a_scan_does` | Added beyond the list, because the walker switch also replaces the watcher's filter. Watched location in no repository: new files made in it and a folder moved into it are taken in exactly as a scan takes them: `mark-new.txt` and `fresh/mark.txt` come in; `.mark-new.txt`, `node_modules/mark-new.js`, `target/debug/mark-new.txt`, and in the moved folder its dot file, `node_modules`, `target/debug` at its top and `a/target/debug` stay out. It then asserts the list equals what a fresh scan of the same folder holds. It waits with the suite's bounded `wait_until` for two files made one after the other, no sleeps of its own. 25 of 25 passes alone on today's walker. Not run on Linux or Windows. | Expectation changed to include `.mark-new.txt`: failed, left had the five files. Restored. | FAILS every run, at the first assertion: the watcher also took in `fresh/a/target/debug/mark.txt` (and still left out `fresh/target/debug/mark.txt`). The second assertion was not reached; the probe (9) shows a rescan then holds both, so watcher and scan disagree on zlob when no rule is set. |

## The build with the other walker

Manifest change, the only source change of the spike (Cargo.toml, [workspace.dependencies]): `fff-search = "0.12.1"` became `fff-search = { version = "0.12.1", default-features = false, features = ["zlob", "libgit2"] }`; crates/fffinder-core/Cargo.toml keeps `fff-search.workspace = true`.
Environment: macOS 27 arm64, Rust 1.101, `zig` on PATH = /opt/homebrew/bin/zig 0.17.1, ZLOB_BUILD=prebuilt set on every cargo command of the spike (zlob's build script declares rerun-if-env-changed=ZLOB_BUILD, so it has to be the same on every command).
Result: compiled and linked at the first attempt; the fallback without ZLOB_BUILD was not needed and not tried. zlob's build script printed `cargo:rustc-link-search=native=~/.cargo/registry/src/index.crates.io-*/zlob-prebuilt-apple-1.8.4/lib/aarch64-apple-darwin` and `cargo:rustc-link-lib=static=zlob`, with empty stderr: the prebuilt libzlob.a (622,248 bytes) was linked and no Zig compile ran.
Times (10 cores): `cargo build --workspace` 1 min 09 s wall, 534 s CPU, but most of that was the GPUI stack without test-support, which this checkout had not built in the dev profile before, so it is not the cost of zlob; `cargo test --workspace --no-run` afterwards 48 s wall, 298 s CPU (fff-search at opt-level 3, fff-query-parser, zlob, fffinder-core, fffinder and all test binaries). For scale: fffinder-core's test build on the default features took 37 s earlier in the session.
Cargo.lock: six packages came, none went. New: zlob 1.8.4 (depends on bitflags 2.13.2 and the five below), zlob-prebuilt-android, -apple, -bsd, -linux, -windows, all 1.8.4. fff-search lost its edge to `ignore` and gained one to `zlob`; fff-query-parser gained an edge to `zlob`. `ignore` stays in the lock file (globwalk needs it). Only zlob and zlob-prebuilt-apple were downloaded and built on this Mac.
Found while looking at the linked library: both Apple prebuilt libraries (aarch64 and x86_64) are one object, zlob_zcu.o, marked LC_BUILD_VERSION platform macOS, minos 15.0. fffinder's bundle declares LSMinimumSystemVersion 12.0 (scripts/bundle.nu:70) and the dev binary is minos 11.0. rustc does not show linker warnings on success, so whether ld warned was not seen.

## The suite on it

`ZLOB_BUILD=prebuilt FFFINDER_BIN=/usr/bin/false cargo test --workspace --no-fail-fast` at 8db29c1, three runs: 906 passed, 9 failed each time; the same nine tests, and the assertion texts with their left and right values were byte-identical across the three runs (compared by checksum after removing thread ids). All nine are in fffinder-core's engine tests (220 passed, 9 failed of 229). Every other binary passed in full each time: fffinder lib 163, basics 138, columns 18, controls 163, file_ops 48, finder 86, folder_tree 32, nu_module 3, server 5, settings 17, settings_file 8, term_mode 5. A fourth run at e91a3a0, with the probe file in the suite: 916 passed, 9 failed (the same nine).

**Format and clippy.** On index-rules-spike with ZLOB_BUILD=prebuilt, at 8db29c1 and again at e91a3a0 with the probe file: `cargo fmt --all --check` passes; `cargo clippy --workspace --all-targets -- -D warnings` passes (exit 0, no warnings); `cargo clippy --workspace --all-targets --features term -- -D warnings` passes (exit 0, no warnings). Nothing under #[cfg(not(target_os = "macos"))], #[cfg(windows)], src/win.rs or src/term/ was touched on either branch; Linux and Windows were not compiled.

### Every test that fails there

#### `engine::tests::an_index_outside_git_skips_target_debug_at_any_depth` (a pin; every run)

**What failed.** assert_eq on the held paths. Expected [a/b/target/mark.txt, target/doc/mark.txt, target/mark.txt]; the index also held a/b/target/debug/mark.txt and a/b/target/debug/deeper/mark.txt.

**Cause.** Shown by run: the zlob walker gets fff-search's built-in entries verbatim as gitignore lines (src/walk/zlob.rs:59-74), and one with a slash matches only from the top of the location. The top-level target/debug stayed skipped; probe (5) shows `**/target/debug` skips it at any depth again.

#### `engine::tests::an_index_outside_git_skips_library_preferences_and_caches_at_any_depth` (a pin; every run)

**What failed.** assert_eq on the held paths. Expected the four non-skipped Library files; the index also held someone/Library/Caches/mark.txt, someone/Library/Preferences/mark.plist, Users/someone/Library/Caches/mark.txt, Users/someone/Library/Preferences/mark.plist.

**Cause.** Same cause as target/debug: `Library/Preferences` and `Library/Caches` are anchored at the top of the location on zlob. Probe (1) shows the same directly against the library.

#### `engine::tests::a_repository_in_a_location_outside_git_keeps_its_own_gitignore` (a pin; every run)

**What failed.** assert_eq on the held paths. Expected [build/mark.txt, mark-ignored.txt, mark.txt, repo/mark.txt]; the index also held repo/target/debug/mark.txt.

**Cause.** Same anchoring: `target/debug` one folder down, inside the nested repository, is no longer on the list. Everything else in this pin held on zlob.

#### `engine::tests::an_index_outside_git_holds_what_a_gitignore_there_excludes` (a pin; every run)

**What failed.** assert_eq on the held paths. Expected all six files; the index held only folder/mark.txt and mark.txt.

**Cause.** Shown by run: zlob applies a .gitignore that is in no repository, at the top and in a folder below, where the ignore crate (require_git) does not. The walker sets WalkFlags::GITIGNORE always (zlob.rs:37).

#### `engine::tests::an_index_of_a_folder_in_a_repository_follows_the_gitignore_above_it` (a pin; every run)

**What failed.** assert_eq on the held paths (the git_repo assertion before it passed). Expected [.mark.txt, mark.txt, node_modules/mark.js]; the index also held build/mark.txt and mark-ignored.txt.

**Cause.** Shown by run: ignore files above the location are not read on zlob. By the source the walker never sets GITIGNORE_PARENTS (zlob.rs:37-49); the flag itself was not tried.

#### `engine::tests::an_index_outside_git_follows_an_ignore_file_above_its_location` (a pin; every run)

**What failed.** assert_eq on the held paths. Expected [mark.txt]; the index held folder/mark-ignored.txt, mark-ignored.txt, mark.txt, skipped/mark.txt.

**Cause.** Same as the one above, for a .ignore: nothing above the location is read on zlob.

#### `engine::tests::an_ignore_file_outside_git_brings_back_the_hidden_entries_it_names` (a pin; every run)

**What failed.** assert_eq on the held paths. Expected [.kept/mark.txt, .mark.txt, folder/.mark.txt, mark.txt]; the index held [mark.txt].

**Cause.** Shown by run: on zlob the hidden skip comes before any rule (SKIP_HIDDEN, zlob.rs:44-46), so a `!` line in a .ignore cannot bring a dot name back. Probe (7) shows extra_ignore rules cannot either.

#### `engine::tests::a_watched_index_outside_git_takes_in_of_what_is_new_what_a_scan_does` (a pin; every run)

**What failed.** First assert_eq, on what the watcher took in. Expected [fresh/mark.txt, mark-last.txt, mark-new.txt, mark-very-last.txt, mark.txt]; the index also held fresh/a/target/debug/mark.txt.

**Cause.** Shown by probe (9): with no rule set the watcher walks a folder that arrives as if it were a location, so `target/debug` is anchored at the new folder: fresh/a/target/debug comes in and fresh/target/debug stays out, and a rescan then holds both. With any non-empty extra_ignore the watcher's list and the rescan's were the same. That the mechanism is background_watcher.rs:879-884 is the research's reading, not something I traced.

#### `engine::tests::a_folder_given_through_a_link_is_searched_where_it_is` (an existing test; every run)

**What failed.** engine.rs:8215 `assert_eq!(names.len(), 1, "{names:?}")` with names empty, reached from line 8245 (found by backtrace): with Follow symlinks on, the search limited to `root/inside/../lib`, the real folder root/src/lib, found nothing by name. The two steps before it passed (the folder searched under the link's names root/inside and root/outside).

**Cause.** Shown by probe (10): with links followed the zlob walker indexed the folder under the link's name only (inside/parser.rs) and not under its own (src/lib/parser.rs), in 5 of 5 scans; today's walker holds it under both, which this test relies on. The research names the mechanism (zlob visits each physical directory once); which name wins was the link's in every scan I saw, on a tree of three files.

## The rule semantics, run

- (1) Expected: Library/Preferences skipped at the top of a location, held one level down. Happened: as expected. Top-level Library/Preferences and Library/Caches out; someone/Library/... and Users/someone/Library/... in.
- (2) Expected: `!Library/Preferences` brings it back. Happened: as expected, files and its subfolder. Also bring it back: `!Library/Preferences/`, `!/Library/Preferences`, `!Library/Preferences ` (space at the end), `!**/Library/Preferences`, `!Preferences`. Do nothing: ` !Library/Preferences` (space in front), `!Library/Preferences/**`, `!Library`, `!Library/Preferences/mark.plist`, `# a comment`, `!`.
- (3) Expected: with the rule, the watcher takes in a new file and a new subfolder with a file there, and a rescan keeps them. Happened: as expected. Library/Preferences/new.plist, NewFolder/inner.plist and a folder moved in (Moved/inner.plist, Moved/deeper/inner.plist) were taken in; Library/Caches/new.txt and Library/Caches/NewFolder stayed out; the list after a rescan was identical.
- (4) Expected: a dot file in the brought-back folder stays out. Happened: as expected, at the scan (Library/Preferences/.mark.plist), under the watcher (.new.plist, NewFolder/.inner.plist) and after the rescan.
- (5) Expected: `**/Library/Caches` leaves the folder out at any depth. Happened: as expected. Also run: `**/Library/Caches`, `**/Library/Preferences`, `**/target/debug` together give exactly what today's walker holds for that tree. Order decides: `**/Library/Preferences` then `!Library/Preferences` brings back the top one only; then `!**/Library/Preferences` brings back all; `!Library/Preferences` then `**/Library/Preferences` leaves all out.
- (6) Expected: `!node_modules` brings node_modules back at any depth, also where a nested repository's .gitignore excludes it. Happened: as expected (top, a/b/, repo/ with `node_modules/` in its .gitignore), and also where a .ignore excludes it. A dot file inside (node_modules/.mark.js) stayed out. The repository's other .gitignore line still applied.
- (7) Expected: disable_git outside a repository brings in hidden files, stops .gitignore, drops the built-in list, keeps .ignore. Happened: as expected. In: .mark.txt, .hidden/, .gitignore and .ignore themselves, the file a stray .gitignore names, the file a nested repository's .gitignore names, node_modules, target/debug, Library/Caches. Out: the file the .ignore names, and repo/.git. With disable_ignore_files as well, that file comes in. disable_ignore_files alone: only the .ignore stops counting. With git off, rules still apply (`node_modules` took it out) and `!mark-dot-ignored.txt` brought back what the .ignore excludes. With git on, `!.hidden`, `!.mark.txt`, `!.hidden/mark.txt` brought back nothing.
- (8) Expected: a rule in the wrong letter case does nothing, on a case-insensitive volume too. Happened: as expected. The volume takes DOCUMENTS for Documents (checked in the test); `!NODE_MODULES`, `!Node_Modules`, `DOCUMENTS`, `documents/`, `!library/preferences`, `!LIBRARY/PREFERENCES` each left the index unchanged; `!node_modules` and `Documents` worked.
- (9, added) Expected from the research's inference: with no rule the watcher walks a new folder as its own root, so it and a scan disagree. Happened: confirmed. Folder `fresh` moved in with target/debug at its top and at a/: the watcher held fresh/a/target/debug/mark.txt and not fresh/target/debug/mark.txt; after a rescan both were held. With one extra rule set (`no-file-has-this-name`) watcher and rescan agreed.
- (10, added) Expected from the research: with links followed, zlob holds a folder under one path only. Happened: confirmed, and the same way in 5 of 5 scans: inside/parser.rs (the link) and outside/parser-far.rs held, src/lib/parser.rs (the real name) not. Without following: src/lib/parser.rs only. Asserted as 'exactly one of the two names'.
- (11, added) Expected: a NUL in a rule is refused, anything else is taken. Happened: Err with text `Filesystem walk failed: extra ignore rules cannot contain NUL bytes`; an empty rule, spaces, `[`, a backslash, a rule with a newline, `**` and `/` were all accepted.

## Where the run adds to the research, or corrects it

- No run contradicted what the two skeptics' write-ups state about either walker. Every prediction of today's behaviour held in the pins, every predicted change showed up on zlob, and all eight rule questions came out as read. What follows are the points where the run adds to or sharpens the research.
- The fffinder-ui-protocol reader concluded that a rule cannot bring back what a .gitignore excludes; check-fffinder called that 'probably wrong'. The run settles it: `!node_modules` brings back a node_modules that a nested repository's .gitignore excludes, and one a .ignore excludes; with git off `!name` also outranks a .ignore.
- The research left open whether the suite passes on zlob and named followed links only as a possible difference ('which path wins can depend on scheduling'). One existing test fails every time, a_folder_given_through_a_link_is_searched_where_it_is, and in every scan seen (3 suite runs, 5 probe scans) the link's name won and the folder's own name was missing from the index.
- The research could not find which macOS the prebuilt libraries were built for and guessed from upstream's MACOSX_DEPLOYMENT_TARGET 13. The linked libzlob.a (both Apple architectures) is marked minos 15.0; fffinder's bundle declares 12.0.
- The task text says to see how existing tests make a git repository: none does (no `git init` and no `.git` fixture that libgit2 would accept anywhere in the tests). The pins run `git init` themselves.
- check-fffinder speaks of 'the 885 tests'; the suite had 902 on search-ui-polish at c125582 before the pins.
- Not in the research, though it follows from its 'the later line wins': `!Preferences`, with no slash, also brings back Library/Preferences at the top.
- Not in the research, about today's walker: a slash-free `!` line in a .ignore brings a hidden file back at every depth (`!.mark.txt` also brought back folder/.mark.txt), while a hidden file inside a brought-back hidden folder stays skipped. My first expectation for that pin was wrong for this reason.
- Every window test and every glob test passed on zlob's matcher (scope globs from folder_glob, `**/*.app/Contents/Info.plist`, case-folded globs), which the research could not say. That covers only what the existing tests exercise.

## For the owner to decide before the design

- What a location without rules should hold once the walker is zlob. The switch alone changes seven things the pins show: (a) target/debug, Library/Preferences, Library/Caches and every other built-in entry with a slash are skipped at the top of the location only, so /Users or / as a location takes in every user's Library folders and nested target/debug folders come in everywhere; (b) a .gitignore that is in no repository starts to exclude files (a ~/.gitignore would); (c) a location that is a folder of a repository loses the .gitignore above it; (d) a .ignore above the location stops applying; (e) a .ignore can no longer bring back hidden entries; (f) with no rule set, the watcher and a rescan disagree about target/debug in a folder that arrives; (g) with Follow symlinks on, a folder is held under one name only.
- Whether fffinder passes its own default list as rules. The probe shows `**/Library/Caches`, `**/Library/Preferences`, `**/target/debug` give exactly today's index for those folders, that a user rule placed after them wins (`!Library/Preferences` for the top one, `!**/Library/Preferences` for all), and that any non-empty rule list makes the watcher agree with a rescan. The price is a hand copy of the library's private list. Points (b) to (e) and (g) are not reachable by rules.
- The owner's own case: on a home-folder location `!Library/Preferences` works, also for files and folders that appear later, but dot files in it stay out (for example .GlobalPreferences.plist). On /Users or / the folder is already in after the switch and the rule matches nothing.
- Whether hidden files should be findable. Only turning git off brings them in, and it brings in everything at once: files .gitignore excludes (in repositories below too), the whole built-in list, and it ends git status for the location. No rule brings back a dot name while git is on.
- What to do about a_folder_given_through_a_link_is_searched_where_it_is: with Follow symlinks on, a search limited to a folder by its real path finds nothing when a link in the location also leads to it. Accept and change the expectation, work around it in the engine, or take it upstream.
- Zig on every build machine. This Mac now has Homebrew's zig 0.17.1 and the build used only the prebuilt library, but fff-search's build script still wants a `zig` it can start; CI (three systems) and the dist release runners have none. Not tried here: a build with no zig on PATH.
- The prebuilt zlob library is marked for macOS 15.0 or later while fffinder's bundle says 12.0. Whether that is acceptable, or the minimum has to rise, or zlob has to be compiled from source for releases, is open; I did not see the linker's own words on it.
- The pins need `git` on the machine that runs the suite, and the watcher pin has run on macOS only. If either is unwanted on CI, say so before the branch lands: the repositories could be made by hand instead (HEAD, objects/, refs/), which I did not try against either walker.
- Rule text the Settings field would have to explain or normalise, as run: a space in front of a rule disables it, a space at the end is trimmed, `/**` at the end does not bring a folder back, letter case must match exactly even on this case-insensitive volume, a parent rule (`!Library`) does not bring back a skipped child, naming a file inside a skipped folder does nothing, and the library reports nothing for a rule that matches nothing (only a NUL is refused).
- Where the pins should live: they are on index-rules-per-location only (36ae9f2), not on search-ui-polish. They pass on today's walker and are tests only, so they could go to the trunk ahead of the rest of this work.

## Not done

- Not compiled or run on Linux or Windows (this Mac cannot). The pins use nothing platform-specific except one #[cfg(target_os = "macos")] test and a cfg! for the Library entries, but they have not run there; the watcher pin in particular.
- Differences the research names that are not pinned: the Windows hidden attribute and linked folders on Windows (cannot be compiled here), the 1024-byte path limit of zlob on macOS (needs a tree deeper than std::fs can make by absolute path), anchored patterns in a global excludes file and a symlinked .gitignore (would depend on or touch the owner's git configuration). Followed links have no new pin because the existing test a_folder_given_through_a_link_is_searched_where_it_is already covers it, and it fails on zlob.
- The build was not tried without ZLOB_BUILD (not needed, it succeeded), not without a zig on PATH, not with --release or the dist profile, and not for any other target.
- Linker warnings were not looked at: rustc hides them on a successful link, and the guide forbids RUSTFLAGS.
- No measurement on a real folder (scan time, memory, index size, watcher load): the home folder and ~/Library were not read or indexed, as instructed.
- The probe's assertions were not each perturbed to see them fail, as the pins were. They were written as predictions before the first full run and all matched; the spelling table in (2) was seen printing both outcomes.
- The second assertion of the watcher pin (the watcher's list equals a fresh scan's) was never reached on zlob because the first one fails; probe (9) shows that comparison instead.
- No design, no Settings work, no engine change, no documentation change, by instruction. docs/manual.md still says what it said.

## Checked afterwards

On `index-rules-per-location` at `36ae9f2`, apart from the agent: format and clippy clean, the whole suite 915 of 915: the 902 of `c125582` and the thirteen pins, none missing.
