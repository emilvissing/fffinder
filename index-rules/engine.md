# Step 3, the engine side: the walker and the rules, as built and reviewed

Built in the night of 30 to 31 Dec 2026 on the owner's Mac, on `index-rules-per-location`, by two builders and a
reviewer, after the owner's three design decisions (`mac-first-run/STATE.md`, decisions 12 to 14). The rows in
Settings are not part of this: until they exist, a rule is set by editing the rules file. This file is made from
the three agents' reports. Nothing was run in the real app or on a real home folder.

## The two commits, as the review left them

| Commit | What it is |
| --- | --- |
| `037bfb4` | build on fff-search's zlob walker and keep what an index skips |
| `60a4297` | give each search location index rules of its own, set in a file |

Both were rewritten by the reviewer (they were `11374c6` and `fed9ebc`).

## The walker commit: what its builder decided

1. The build needs nothing in the environment. With no ZLOB_BUILD set, zlob's build script printed the link lines for zlob-prebuilt-apple-1.8.4/lib/aarch64-apple-darwin with empty stderr: the prebuilt library, no Zig compile. ZLOB_BUILD=prebuilt only turns a missing library into an error, so I left it out of the docs as a requirement. Zig is a requirement: I ran fff-search's compiled build script alone with CARGO_FEATURE_ZLOB set. With no zig on PATH it panics with "The `zlob` feature is enabled but Zig is not installed"; with a stub named zig that exits 3 it passes.

2. Rule form: `**/<name>/` for every listed name that has a slash and does not start with a dot (19 rules on macOS). The trailing slash makes it folders only, as the first walker's override was. Names without a slash need none because fff-search still skips them at any depth. Dot names need none because the hidden skip comes before any rule. This form was not the one run last night (no trailing slash), so I ran it: the four pins pass, and a later `!Library/Preferences` brings back the top one only, `!**/Library/Preferences` all of them, likewise for target/debug.

3. "In a repository" is asked of fff-search itself: `fff_search::git::backend_info(path).1.is_some()`, which is public and calls the same discover function its scan calls. No new dependency and no second definition of "in a repository". An index in a repository gets no rules.

4. Not asked for: Engine::rescan starts a location's index again, in the same SharedFilePicker, when its rules no longer fit. fff-search re-decides "in a repository" at every scan and fffinder decides when the index starts, so after `git init` in a location plus a rescan the index had hidden files and node_modules but still skipped a/b/target/debug. A launch already corrected it; now Rescan does too. The same picker keeps watch subscriptions (a new file was reported to the engine after the restart, 3 of 3 probe runs and in the committed test). It is about 40 lines and can be cut without touching the rest.

5. The followed-links test accepts either name, which is looser than the task text ("under the link's name"). A probe showed the folder is held under the name the walk reaches first: a link one folder down beat a folder two down 5 of 5, a link four down lost to it 5 of 5, and with both two folders down in different folders the real name won 6 of 8 scans and the link 2. zlob's source calls this a race over "the subtree's placement". The test asserts exactly one of the two names holds the file, and that `..` and the link from outside lead to the folder's own name.

6. The list lives in engine.rs as a private const beside picker_options, with the same cfg gates as fff-search's src/ignore.rs. Temporary indexes go through the same RootIndex::start, so they get the same treatment.

7. Left alone on purpose: the saved-index key (an index saved by 0.6.0 answers until the first scan ends, then the scan replaces it) and the CI and release workflows.

8. Scan cost of the rules, on 80,000 temp files in 4,000 folders named Library: 109 to 137 ms with the rules, 109 to 148 ms without, 12 scans each with a pause between. An earlier run of back-to-back scans had one scan with rules at 3.6 s; it did not recur.

**Tests.**

- an_index_outside_git_skips_every_listed_folder_at_any_depth (new): every name of SKIPPED_FOLDERS for this system, at the top and under a/b, each with a folder below it; the index holds only the files beside them (target/mark.txt, Library/mark.txt, go/pkg/mark.txt and the like) and two folders in other capitals (recased/Node_Modules, recased/Target/Debug). Seen failing two ways: with ignore_options forced to return no rules, the index also held every a/b/<name with a slash> file; with `made-up-name` added to the list, it held made-up-name/mark.txt.
- fff_search_alone_skips_every_listed_folder_at_the_top_of_an_index_only (new): the same tree indexed by fff-search with no rules from fffinder; each listed folder is skipped at the top, and names with a slash are held under a/b. It notices a name leaving fff-search's list, or fff-search starting to skip slash names at depth. It cannot notice a name fff-search adds. Seen failing with `made-up/name` and `made-up-name` added to the copy. It tests the library, so it does not fail without the engine change.
- a_rescan_follows_a_location_into_a_repository_and_out_of_it (new): a watched location outside git; after `git init` and Rescan it holds .mark.txt, node_modules and a/b/target/debug; a file made afterwards is taken in by the watcher and reported to the engine; after .git is removed and Rescan it is back to two files. Seen failing with the re-decision switched off: the index held [.mark.txt, a/b/target/mark.txt, mark.txt, node_modules/mark.js], without a/b/target/debug/mark.txt. Passed 15 of 15 alone.
- The four pins the default rules restore pass unchanged: an_index_outside_git_skips_target_debug_at_any_depth, an_index_outside_git_skips_library_preferences_and_caches_at_any_depth, a_repository_in_a_location_outside_git_keeps_its_own_gitignore, a_watched_index_outside_git_takes_in_of_what_is_new_what_a_scan_does. With the rules forced off on the zlob build all four fail with the values opening.md lists.
- a_folder_given_through_a_link_is_searched_where_the_index_has_it (changed, see pins_changed): 30 of 30 alone after the change. Before the change it failed on zlob at `assert_eq!(names.len(), 1)` with no names.
- Whole suite on the squashed commit 11374c6: `FFFINDER_BIN=/usr/bin/false cargo test --workspace --no-fail-fast` gave 918 passed, 0 failed, twice (915 plus the three new tests). `cargo fmt --all --check`, clippy with `-D warnings` with and without `--features term`: all exit 0, no warnings. `cargo test --lib --features term -- term::`: 24 passed.

**Pins and tests whose expectation changed.**

- an_index_outside_git_holds_what_a_gitignore_there_excludes -> an_index_outside_git_skips_what_a_gitignore_there_excludes. Same tree and files. It now expects [folder/mark.txt, mark.txt]: the .gitignore at the top and the one in folder/ both apply although no repository is there. Accepted by the owner.
- an_index_of_a_folder_in_a_repository_follows_the_gitignore_above_it -> an_index_of_a_folder_in_a_repository_does_not_follow_the_gitignore_above_it. Same tree. git_repo is still asserted true. It now expects [.mark.txt, build/mark.txt, mark-ignored.txt, mark.txt, node_modules/mark.js]: the .gitignore at the repository's top, above the location, is not applied. Accepted by the owner.
- an_index_outside_git_follows_an_ignore_file_above_its_location -> an_index_outside_git_does_not_follow_an_ignore_file_above_its_location. Same tree. It now expects all four files: the .ignore above the location is not applied. Accepted by the owner.
- an_ignore_file_outside_git_brings_back_the_hidden_entries_it_names -> an_ignore_file_outside_git_brings_back_no_hidden_entry. It now expects [mark.txt]. I added one file and one line (mark-ignored.txt, named in the .ignore) so the test still shows the .ignore is read; without it the expectation would also hold if the file were ignored. Accepted by the owner.
- a_folder_given_through_a_link_is_searched_where_it_is -> a_folder_given_through_a_link_is_searched_where_the_index_has_it. The part with links not followed is unchanged. With links followed: root/outside is still found as root/outside/parser-far.rs; the folder that is in the root under two names must be found under exactly one of root/inside and root/src/lib, with the right path; `root/inside/../lib` and the link `into` must find what the folder's own name finds (nothing, in every run here). Before, it expected the folder under both names. This is looser than "under the link's name" in the task text; the reason is in design, point 5.

**Documentation.** docs/manual.md:
- "What the index skips" is rewritten: what is skipped in a location outside git (dot names, the listed folders at any depth, what .gitignore and .ignore files exclude), a table of the full list per system (8 names on every system, the 14 macOS Library folders, the 6 Windows names), the hidden names of fff-search's list, a repository inside such a location, a location in a repository, that Rescan or a launch follows a location into or out of a repository, that ignore files above a location don't count, and the three differences from 0.6.0.
- A Windows paragraph states two more differences as read in the sources and not tried: the hidden attribute no longer hides, and Follow symbolic links no longer goes into linked folders or junctions.
- The Follow symbolic links row says a folder under two names is indexed once, under the name reached first, and that Search Only in the folder finds its files by that name only.
- Building gains Zig, with why, that any version does on the six release targets, 0.17.1 or newer elsewhere, that no environment variable is needed, and that only the macOS build on Apple Silicon has been made this way.
- One sentence under "Sorting and hidden files" said "is itself a git repository"; it now says "is in a git repository".

README.md: the build line names Zig.

Not checked, and the manual says so where it matters: Linux and Windows (not compiled, not run); a whole `cargo build` without zig (only fff-search's build script was run alone without one). CHANGELOG.md is untouched; the entry is in the commit message as `Changelog (Changed): ...`.

**Not done.**

- Nothing was compiled or run for Linux or Windows. The list's cfg gates were written by reading fff-search's src/ignore.rs; no code under cfg(windows), src/win.rs or src/term/ uses anything I changed (grep found no use outside engine.rs).
- The CI workflow and the dist release setup install no Zig and were not changed. As they stand, a build of this branch there stops in fff-search's build script.
- The backlog entry for upstream is not written, because the notes folder is read-only for me. Proposed text: "fff-search/zlob with follow_symlinks: a folder reachable under two names in a walk root is indexed once, under whichever name is discovered first, and between two names at the same depth this changed from scan to scan (6 and 2 of 8). The ripgrep walker held it under both. fffinder's Search Only in a folder then finds nothing through the other name. Ask for both names, or a fixed choice."
- No rules file, no per-location rules, no Settings rows, no change to the saved-index key: those are the later parts.
- No measurement on a real home folder (not allowed). The only timing is the 80,000-file temp tree in design, point 8.
- A whole build with no zig on PATH was not run; that would need a second target directory. Only the build script was run alone.
- The linker's words on the prebuilt library being marked for macOS 15.0 were not looked at (open since last night).

## The rules commit: what its builder decided

1. The file and its names. `index_rules.json` in the settings folder, beside settings.json: `{"locations": {"<path of a search location>": {"rules": [...], "index_hidden_and_ignored": false, "follow_ignore_files": true}}}`. `rules` are the lines; `index_hidden_and_ignored` is the library's disable_git, named after what the owner gets; `follow_ignore_files` (default true) is the inverse of disable_ignore_files. Verb-first like settings.json's show_hidden and follow_symlinks. The `locations` wrapper leaves room for a later field. The key is a path compared by components, so a slash at the end makes no difference; capitals must match search_roots.

2. Engine API: a constructor and a setter, no EngineOptions change. `Engine::new(options)` is as it was and none of the 62 literals changed. New: `Engine::with_index_rules(options, rules)`, `set_index_rules(rules)`, `index_rules()`, `index_rules_of(root)`. The engine holds the rules by path, so `set_roots(&[PathBuf])` keeps its signature and looks each root's rules up itself. That is why the window's index_search_roots and start_held_index needed no change. Launch order: the rules go in with the roots, so no saved index is deleted at launch. Only the 5 RootIndex test literals got the new field.

3. A rules change restarts the index in the picker the root already has (RootIndex::restart), as the walker commit's Rescan does. fff-search then discards the old walk by itself and Watch subscriptions stay. The restart is counted as a rescan in Changes, so a search on screen runs again with no window code (UI test). A plain set_roots with unchanged rules counts nothing, so Ui::reindex's contract holds.

4. Locking: the rules are changed, and read to index by, only while the indexes write lock is held, and keep_saved moved under that lock. Otherwise a set_roots from the window and a set_index_rules from the settings reread could leave indexes built by stale rules or a stale root list.

5. Saved-index key: for a root without rules the bytes are exactly today's (path, then the follow_symlinks byte), so files saved by 0.6.0 stay in use; pinned by a test against stable_name(b"/a\0"). With rules: then 0x00, a non-zero byte for the two switches, and each line ended by 0x00. An index saved by the first walker for a root without rules is still opened: it answers until the first scan ends, then the scan replaces it. I did not add a walker constant to the key, because that would throw away every 0.6.0 file for a difference that lasts one scan.

6. A file that can't be read (not JSON, or a wrong type anywhere): nothing of it is used. At launch every location is indexed without rules; while running the rules stay as they were. It is logged. A missing file means no rules. A field with a misspelt name is ignored silently, as in settings.json.

7. A rule fff-search refuses (a NUL character, its only check, file_picker.rs:1173): the engine checks for it before starting the index and indexes that location as one without rules, switches included, with one warning when the rules arrive. I check up front instead of reacting to the library's refusal so the index, the saved key and Rescan all agree on which rules are in effect.

8. Not asked for: `GET /v1/status` rows gain `index_rules`, the rules each location's index was started with, so `fff status` shows whether an edit took. The log is written nowhere in the window app (a logger exists only under --term), so without this a typo in the file would give no word at all. One line in src/server/mod.rs, documented in docs/protocol.md.

9. Reading again: Settings::reread_file (new window or tab) reads the rules file on a background thread and calls set_index_rules, one read after the other. It does not wait for unwritten settings changes, since the app never writes this file. With persist off (tests, tools) nothing is read.

10. Temporary indexes get no rules. A location inside another is still dropped by normalize_roots, so the outer location's rules count. An entry for a folder that is no location does nothing.

11. The walker commit's test a_rescan_follows_a_location_into_a_repository_and_out_of_it turned out flaky: it timed out 35 of 40 times at 11374c6 when run beside the other index tests ("the watcher takes the file in"). It made its file before the index restarted in place had a watcher. I fixed it in my commit with a wait_for_watcher (0 of 40 afterwards) and left 11374c6 alone.

12. During the squash I held the checkpoints under a temporary tag, compared trees (identical), and deleted the tag. No branch was made.

**Tests.**

- engine a_rule_brings_back_a_folder_the_index_skips_and_its_files_are_found: without a rule only mark.txt is held and a content search finds nothing; with `!node_modules` the folder is back at the top, under a/b and where an a/.ignore excludes it, found by name and by contents, and target/debug stays skipped. Failed with the location's lines not passed to fff-search (mutation M1).
- engine a_rule_brings_back_library_preferences_at_the_top_of_a_location (macOS only): `!Library/Preferences` brings back mark.textClipping and a subfolder, by name and by contents; the dot file in it, Library/Caches and someone/Library/Preferences stay out. Failed under M1.
- engine a_locations_lines_come_after_the_listed_folders_and_the_later_line_wins: leave-out by name and from the top (`/out`), `*-out.txt`, `out/`, `!**/target/debug` (all), `!target/debug` (top only), a later `target` line winning, and a leading space, other capitals, a comment and an empty line doing nothing. Failed under M1.
- engine a_watched_location_takes_in_what_comes_to_a_folder_its_rule_brought_back: with watching on, a new file and a new subfolder in the brought-back node_modules come in, a dot file there and target/debug do not, and a rescan holds the same list. Failed under M1 (timed out waiting for the file). 25 of 25 beside the other index tests.
- engine two_locations_keep_their_rules_apart: one location with `!node_modules`, one with a leave-out line; each holds only what its own rules say. Failed under M1.
- engine new_rules_index_their_location_again_and_no_other: nothing watches, so only a rebuilt index holds a file made later. After set_index_rules the changed location holds the new file and node_modules, the other does not hold its new file, the change count grew, the same rules again and a repeated set_roots rebuild nothing, rules removed give the index of a location without rules, and a switch changed in place works. Failed with set_roots comparing the path only (M4) and with the restart not counted as a rescan (M8).
- engine a_location_keeps_its_rules_when_every_index_is_made_again: the rule survives a Search Engine switch (follow_symlinks), Rescan, and set_roots in another order. Seen failing only under M1; I found no narrower mutation, because the engine holding the rules makes losing them impossible by construction.
- engine a_location_can_hold_hidden_and_ignored_files: with the switch, everything comes in except what the .ignore names and what is in .git, including a nested repository's ignored file and a/b/target/debug; lines still leave out and bring back; a repository location reads git_repo false; without Show Hidden Files a dot file is not listed but a plain file in a dot folder is. Failed with disable_git forced off (M2), with fffinder's default rules still passed (M6), and under M1.
- engine a_location_can_stop_following_ignore_files: alone it brings in only what the .ignore named; with the other switch, everything but .git. Failed with disable_ignore_files forced off (M3) and under M2 and M6.
- engine a_location_whose_rules_are_refused_is_indexed_without_them: a NUL in one line; the location has a status row, holds what a location without rules holds, and index_rules_of gives no rules. Failed without the check (M5): no index at all.
- engine an_index_saved_under_other_rules_is_not_opened: an index saved without rules is not opened under rules and is deleted when the root is indexed by them; the new one has another name and opens at the next launch by the same rules; rules changed while running move the saved file; rules arriving while the roots are held back delete nothing and count once the roots are indexed. Failed with the key ignoring rules, and with the empty-roots guard removed (saved file deleted).
- saved_index a_key_covers_the_rules_and_without_any_is_the_one_it_was: the key without rules equals stable_name of path plus the follow byte; nine rule sets all give different keys, line order included. Failed with the key ignoring rules.
- index_rules a_rules_file_reads_and_writes_back_unchanged: a file in the written form reads into the expected rules and is written back byte for byte. New code, so no before state.
- index_rules a_location_is_found_by_its_path_however_it_ends: a key with a slash at the end matches, other capitals do not, left-out fields take their defaults, a misspelt field is passed over.
- index_rules no_rules_file_means_no_rules; a_rules_file_that_cant_be_read_says_so_and_is_left_alone (a comma too many, a string where a list belongs, an empty file: an error naming the file, and the file untouched); rules_that_change_nothing_are_not_kept.
- index_rules saving_rules_leaves_the_settings_file_as_it_was: settings.json is byte for byte the same after the rules are saved beside it, search_roots is a plain JSON list of paths, and Config reads it back equal. Not seen failing: it guards against rules ever being written into settings.json.
- tests/settings_file.rs a_new_tab_picks_up_hand_edited_index_rules: with writing on, a rules file saved by hand reaches the engine at the next new tab and the location is indexed again; a broken file leaves the rules as they are; a removed file means none. Failed with the reread call taken out.
- tests/finder.rs results_follow_a_search_locations_new_index_rules: a search on screen lists the file in node_modules after the rule arrives, and drops it when the rule goes. Failed under M8 (the list stayed ["atlas", "Project Atlas.txt"]).
- tests/server.rs answers_index_queries_over_a_unix_socket (extended): each status row has index_rules, the defaults for a location without rules, and the location's own after set_index_rules, with the file count following. Failed with the field removed (Null).
- Whole suite on fed9ebc: `FFFINDER_BIN=/usr/bin/false cargo test --workspace --no-fail-fast` gave 938 passed, 0 failed, twice in a row (918 before plus 20 new). `cargo fmt --all --check` exit 0; clippy with `-D warnings`, with and without `--features term`, exit 0; `cargo test --lib --features term -- term::` 24 passed.

**Pins and tests whose expectation changed.**

- a_rescan_follows_a_location_into_a_repository_and_out_of_it (from the walker commit, name unchanged): expectations unchanged. It now waits for the watcher of the index started in place before it makes its file. Before, it timed out 35 of 40 times at 11374c6 beside the other index tests; after, 0 of 40.
- The helper held_by (from the pin commit): it now drops hits that are not in the location asked about, so it can be used with two locations. With one location it returns what it did; no pin's expectation changed.
- saved_index a_key_covers_the_root_and_its_options: same assertions, with the new third argument (no rules).
- tests/server.rs answers_index_queries_over_a_unix_socket: existing assertions unchanged; the index_rules assertions were added.
- No other pin or existing test changed. The four pins the default rules restore and the five the walker commit renamed pass as they stood.

**Documentation.** docs/manual.md:
- New section "Index rules" after "What the index skips": what rules are; that Settings has no controls yet and the file is edited by hand; the file's name, place and shape with the example that brings Library/Preferences back for a home folder; the three fields; how a line is read (slash from the top, no slash anywhere, `**/`, `*`, later line wins, after fffinder's own rules, wins over .gitignore and .ignore files); what a line can't do (dot files and folders, other capitals, a leading space, naming the folder above or something inside, a NUL, saying that it matched nothing); what each switch brings in and costs; when rules take effect; what a broken file does and how to check with `fff status`; what 0.6.0 and older do with the file.
- "What the index skips" no longer says no setting changes it, and says temporary indexes take no location's rules. "Sorting and hidden files", Settings › Search locations, the search_roots row of the settings.json table, the settings folder's file list and the `fff status` row each got a sentence or a link.

docs/protocol.md: the status example and a paragraph for `index_rules`, and that `git_repo` is false for a location with index_hidden_and_ignored.

README.md: one sentence on the line about what the index skips.

Read in fff-search's source or taken from last night's spike, not run by me, and in the manual: a rule also outranks a `.gitignore` (the spike ran it; I ran the `.ignore` case); a space at the end of a line is dropped; `!Library`, `!Library/Preferences/**` and naming a file inside do nothing (spike); the Git column, the git: filters and git ranking going quiet with the first switch (I ran only git_repo false); `/` as the separator on Windows. The manual says nobody has measured the first switch on a real home folder.

CHANGELOG.md is untouched; the entry is in the commit message as `Changelog (Added): ...`.

**Not done.**

- The Settings rows, by instruction. One in-app text is now inexact and I could not touch it: the Search Syntax footer in src/finder/dialogs.rs:1142 says "Hidden files are only indexed inside git repositories."
- No window says that the rules file could not be read or that a rule was refused. It is logged, and the window app writes its log nowhere (a logger is installed only under --term). `fff status` showing the rules in effect is the only visible check.
- Nothing compiled or run for Linux or Windows. My change has no per-system code except one macOS-only test; grep found no use of what I changed in src/win.rs or src/term/.
- No measurement on a real home folder (not allowed): scan time, memory, saved index size and watcher load with Library folders or with index_hidden_and_ignored are unknown.
- While a location is restarted for new rules, searches of it find nothing until the scan ends: the old index does not keep answering, and its saved index is deleted at once.
- A hand-edited search_roots is still not applied to the engine until restart or the next change in Settings (as before); only the rules file is applied at a new tab.
- I did not close a narrow race in the saved-index thread: rules changed A to B and back to A within one scan can, in a window of microseconds, save B's content under A's name; the scan that follows overwrites it.
- The backlog entry for upstream and any note in fffinder-notes: that folder is read-only for me.
- CI and the release workflow still have no Zig (from the walker commit); untouched.
- I did not create an index_rules.json in the owner's real settings folder, and read nothing there.

## The review

### 037bfb4 build on fff-search's zlob walker and keep what an index skips (was 11374c6; rewritten by me, not pushed)

Holds after review: **yes**.

**Shown to fail without the change.** Done with temporary switches in the source, manifest kept on zlob, then removed (git status clean). (1) Default rules not passed: 10 core tests failed, 240 passed. The four pins failed with the values opening.md lists (an_index_outside_git_skips_target_debug_at_any_depth, ..._library_preferences_and_caches_at_any_depth, a_repository_in_a_location_outside_git_keeps_its_own_gitignore with repo/target/debug/mark.txt extra, a_watched_index_outside_git_takes_in_of_what_is_new_what_a_scan_does), and an_index_outside_git_skips_every_listed_folder_at_any_depth held every a/b/<name with a slash> file. (2) Rescan without the repository re-decision: a_rescan_follows_a_location_into_a_repository_and_out_of_it failed, the index lacking a/b/target/debug/mark.txt after git init. (3) in_repository forced false: an_index_of_a_repository_holds_node_modules_and_target_debug failed (target/debug and Library folders skipped in a repository) and the rescan test failed. fff_search_alone_skips_every_listed_folder_at_the_top_of_an_index_only does not fail without the engine change, as its author said: it tests the library. My two new tests both fail on the rule form the commit had (`**/<name>/`): the link test held a/b/target/debug/mark.txt, the file test held a/b/target/debug.

**Found.**

- A real gap in 'keep today's index': with Follow symbolic links on, a link named as a listed folder with a slash (target/debug, Library/Caches) below the top of a location was walked into and its files indexed. The rule ended in a slash, which asks for a folder and passes over a link to one. At the top of a location fff-search's own entry (no slash) skipped it, and the first walker skipped it at any depth (read in the ignore crate, not run). Seen in a probe: a/b/target/debug -> a folder outside was held.
- A fifth behaviour change that neither agent listed and the owner has not seen: outside git, a plain file that has the name of a listed folder (a file named venv or node_modules anywhere, a file debug in a folder target) is skipped. fff-search's own names on zlob don't ask for a folder; the first walker skipped folders only. For names without a slash fffinder cannot change this.
- The commit's own test a_rescan_follows_a_location_into_a_repository_and_out_of_it was flaky at 11374c6 (the rules agent measured 35 of 40 failures beside other tests); its fix sat in the later commit, so the walker commit did not pass on its own.
- The manual did not say that in a repository the .git/info/exclude and the global git excludes file count only when the location is the repository's top folder. Run: at the top both apply; two folders down neither does; outside git the global file applies only inside a nested repository.
- Checked and found right: SKIPPED_FOLDERS against fff-search 0.12.1 src/ignore.rs entry by entry with the same cfg gates (15 on every system, .local/state off Windows, 14 on macOS, 6 on Windows); the manual's table against the same. in_repository agrees with fff-search's own view in every case I could make: linked worktree (.git file), bare repository, folder two down in a repository, a link to such a folder, an empty .git folder, a dangling .git file. A location whose own path holds a listed name (x/target/debug, y/Library/Caches, z/node_modules) indexes and is watched normally. A temporary index outside git gets the default rules, one in a repository gets none. The watcher's list equals a rescan's.

**Repaired.**

- The rule is now `**/<name>` with no slash at the end, as fff-search's own entries are, so a link by a listed name is skipped at any depth when links are followed. New test an_index_that_follows_links_skips_a_link_named_as_a_listed_folder (unix).
- New test an_index_outside_git_skips_a_file_named_as_a_listed_folder pins the file behaviour, at the top and under a/b. The manual says it under the table and as a fourth difference from 0.6.0; the commit message says the owner has not accepted it yet and the Changelog paragraph now names five differences.
- The watcher wait of the rescan test moved from the rules commit into this one. The walker commit alone now gives 920 passed, 0 failed for the whole suite, and its core tests passed 12 of 12 runs.
- Manual: two sentences on .git/info/exclude and the global excludes file. Doc comment of ignore_options says why the rule has no slash at the end. Commit message updated for all of this.

### 60a4297 give each search location index rules of its own, set in a file (was fed9ebc; rewritten by me, not pushed)

Holds after review: **yes**.

**Shown to fail without the change.** Reversing the whole non-test source does not compile the tests, so I used one temporary switch per part, each run against the 250 core tests or the three UI programs, then removed (git status clean). Lines not passed to fff-search: 9 tests failed (the bring-back tests, the order test, the watched test, two_locations_keep_their_rules_apart, new_rules_index_their_location_again_and_no_other, and others). disable_git forced off: both switch tests and the rules-change test failed. disable_ignore_files forced off: a_location_can_stop_following_ignore_files failed. Listed-folder rules still passed with the first switch on: both switch tests failed. set_roots comparing the path only: new_rules_index_their_location_again_and_no_other ('a search on a window is told') and the saved-index test failed. NUL check removed: a_location_whose_rules_are_refused_is_indexed_without_them failed with no index at all (status 0 rows). Restart not counted as a rescan: the rules-change test failed, and tests/finder.rs results_follow_a_search_locations_new_index_rules failed with the list still ["atlas", "Project Atlas.txt"]. Rules dropped at construction: 10 tests failed. Key ignoring rules: a_key_covers_the_rules_and_without_any_is_the_one_it_was and an_index_saved_under_other_rules_is_not_opened failed. Empty-roots guard removed: the saved-index test failed with the saved file deleted. Settings reread call removed: tests/settings_file.rs a_new_tab_picks_up_hand_edited_index_rules failed (rules still empty). index_rules taken out of /v1/status: tests/server.rs answers_index_queries_over_a_unix_socket failed (Null). Not provable by a test: that launch reads the file (src/lib.rs run() is not reachable from tests).

**Found.**

- A false sentence in the manual: with index_hidden_and_ignored, 'git:modified and the other git filters find nothing'. Run: git:modified and git:untracked find nothing, but git:clean finds every file in the location, as it does in any location outside git.
- An overstatement in the manual: 'a folder that is brought back comes with everything in it'. Run with !target/debug: a dot file, a node_modules and a nested target/debug inside the brought-back folder all stay out.
- The commit message described a fix to the walker commit's test, which belongs there.
- A comment line over 100 characters in the header of tests/settings_file.rs.
- Looked for and not found: a lock taken in two orders (read index_roots, set_index_rules, set_search_settings, rescan, the saved-index thread; then ran 8 threads for 4 s calling set_index_rules, set_roots, set_search_settings, rescan, search, status, save_indexes and pending at once, with saved indexes and watching on: all ended, the index afterwards was that of the last rules, two saved files). New file I/O or index locks on the window's thread: none; the settings reread only spawns a background task, the server reads the rules on its own thread, Rescan already ran in the background.
- Run and as designed: a location with a slash at the end matches either way; a location given through a link, or in other capitals, takes rules only under the path as search_roots has it; rules A to B to A end on A's index and A's saved file name; a location removed and added again keeps its rules; after a Search Engine switch the saved index is kept across a relaunch by the same rules and deleted at once by other rules; a location inside another is dropped and only the outer one's rules count; rules work in a repository location (leave out, and bring back what its .gitignore excludes); after a rules restart the watcher still takes files in, the engine is told, and the watcher's list equals a rescan's for all three kinds of rule; a rule with a NUL from a JSON file leaves the location indexed without rules.
- Rules file forms, run: {} reads as no rules; [] also reads as no rules, silently (serde takes a list for the struct); a null where a map, list or entry belongs, a number for a switch, a // comment and a byte order mark are all refused with the file named; an entry given twice counts the last; a relative path as a name does nothing; an unknown top-level field is passed over.
- fffinder 0.5.1 (tag v0.5.1 is in the repository): its config code reads settings.json and window.json only, never lists the settings folder, and has no saved-index code at all, so it neither reads nor disturbs index_rules.json or the saved indexes. Only 0.6.0 deletes saved indexes of locations with rules, as the manual says. config.rs is unchanged on this branch, so settings.json is written as before.

**Repaired.**

- Manual: the git filters sentence now says git:modified, git:untracked and git:staged find nothing and git:clean finds every file; the brought-back sentence now says what stays out inside.
- Commit message: the paragraph about the rescan test removed, since that fix is in the walker commit now.
- tests/settings_file.rs header rewrapped.

**The final checks, by the reviewer.** On the final tip 60a4297, after the last amend: `cargo fmt --all --check` exit 0; `cargo clippy --workspace --all-targets -- -D warnings` exit 0; the same with `--features term` exit 0; `FFFINDER_BIN=/usr/bin/false cargo test --workspace --no-fail-fast` three times, each 940 passed, 0 failed (938 before plus my two tests); `cargo test --lib --features term -- term::` 24 passed. The walker commit 037bfb4 on its own (its tree checked out into the working folder, then restored): fmt exit 0, clippy exit 0, clippy with term exit 0, whole suite 920 passed, 0 failed once, and its core tests 12 of 12 runs. Baseline before I changed anything, at fed9ebc: fmt exit 0 and the whole suite with 0 failed.

## For the owner

- Decision needed: outside git, a plain file that has the name of a skipped folder is now left out of the index too (a file named venv or node_modules anywhere, a file named debug in a folder target). 0.6.0 indexed such files. For names without a slash this comes from fff-search and fffinder cannot change it. For names with a slash I chose it over the alternative, which is what the walker commit had: files kept, but with Follow symbolic links on a link named Library/Caches or target/debug below the top of a location (as under /Users) is walked into. Say if you want the other way round.
- With index_hidden_and_ignored on, `git:clean` finds every file in that location (the other git filters find nothing). The manual says so now.
- In a repository location, .git/info/exclude and your global git excludes file count only when the location is the repository's top folder, not for a folder below it. Outside git the global file counts only inside a repository nested in the location. The manual says so now.
- Still inexact and not mine to touch tonight: the Search Syntax footer in src/finder/dialogs.rs says 'Hidden files are only indexed inside git repositories.' It belongs with the Settings rows.
- The backlog entry for upstream is not written: the notes folder is read-only for me. The walker agent's text stands: with follow_symlinks, zlob indexes a folder reachable under two names once, under whichever name it reaches first, and between two names equally far down the choice changed from scan to scan; ask for both names or a fixed choice.
- Unchanged from the two agents and still yours: a ~/.gitignore now applies to a home folder index; CI and the release workflow need a `zig` before this branch builds there; the prebuilt zlob library is marked for macOS 15.0 while the bundle declares 12.0; the switch names index_hidden_and_ignored and follow_ignore_files can be renamed for free only until a rules file exists on a disk; /v1/status rows gained index_rules and Rescan re-reads whether a location is in a repository, both added unasked.
- A rules file that holds `[]` reads as 'no rules' without a word, and a file saved with a byte order mark is refused. No window says when the file could not be read; `fff status` is the only check until Settings has rows.
- A plain-named file inside a hidden folder is listed without Show Hidden Files once index_hidden_and_ignored brings it in (pinned by the rules agent's test). With ~/.cache and ~/.Trash indexed that may not be what you want.
- To try it: make index_rules.json in the settings folder with {"locations": {"<your home path as in search_roots>": {"rules": ["!Library/Preferences"]}}} and start a build of this branch. I did not create the file and read nothing in your settings folder or home folder.

## What the review did not reach

- Nothing compiled or run for Linux or Windows. By reading: the list's cfg gates match fff-search's, no code under cfg(windows), cfg(not(macos)), src/win.rs or src/term/ uses anything the two commits changed, and my link test is unix-only. a_rescan_follows_a_location_into_a_repository_and_out_of_it deletes .git under a live watcher, which may fail on Windows; not run there.
- The first walker was not run for comparison. That it skipped a link named as a listed folder at any depth, and indexed a file by such a name, is read in the ignore crate's source.
- No run on a real home folder, by instruction: scan time, memory, saved index size and watcher load with Library folders or with index_hidden_and_ignored are unknown, as are macOS access prompts for Library/Messages and Containers.
- That launch itself reads index_rules.json (src/lib.rs) has no test; I read the code only. The app was never run.
- Manual sentences I did not run: Rank recent git changes higher doing nothing under the first switch, the Git column staying blank (only git_repo false and the filters were run), a space at the end of a rule being dropped and `!Library`, `!Library/Preferences/**` and naming a file inside doing nothing (run in last night's spike, not by me), `/` as the separator on Windows, and git:staged (it found nothing with and without the switch, so the run shows little).
- A whole build with no zig on PATH, the linker's words on the macOS 15.0 mark of the prebuilt library, and the CI and release workflows: not looked at.
- The narrow saved-index race the rules agent named (rules A to B to A within one scan can save B's content under A's name for a moment) is still open. In my run of five quick A/B flips the final saved file was A's and the index was A's, but I did not try to hit the window.
- zlob's 1024-byte path limit on macOS, anchored patterns in a global excludes file and a symlinked .gitignore are not pinned or probed.
- The doc comment of ignore_options has one short line in the middle of a paragraph after my edit; cosmetic, left as is rather than rewrite both commits again.
