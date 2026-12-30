# The engine agent's report (manifests, Cargo.lock, crates/fffinder-core)

## status

done

## summary

The manifests, Cargo.lock and crates/fffinder-core are merged, staged (git add, no commit) and free of conflict markers. The crate builds with Rust 1.101; `cargo fmt -p fffinder-core -- --check` is clean; clippy `-D warnings --all-targets` is clean for Linux and also for x86_64-pc-windows-gnu (macOS could not be checked here: libz-sys needs a macOS C compiler). 215 tests in the crate: all 210 names of both parents (ours 195, main 132, 117 shared) plus 5 new ones of mine. 214 pass as root; the one failure is `config::tests::a_bad_file_that_cant_be_moved_aside_is_not_replaced`, which fails on both parents here because the container runs as root, and the whole test binary passes 215/215 when run as user nobody (setpriv). Run five times in a row with the same result.

What I did beyond the marked hunks, and why: (1) Every index a search reads goes through upstream's RootIndex::read/write; the one hunk where that mattered was ours' grep_cancellable loop. A new test compares 20 kinds of ours' searches, list and content search on a saved index whose scan never ends with the same searches on the scanned index: identical answers, `indexing` true, `pending` 1. (2) Engine::forget and Engine::remember now count in ours' change counts (Engine::changes) what no watcher tells a search: without that, a folder trashed in the app is never reported (the watcher finds nothing left to report once the index forgot it, verified with a live watcher), and a file put back is reported by fff-search's watcher as written to, not as new. (3) One test expectation of ours changed because fff-search 0.12.1 changed what a glob matches (`*` no longer crosses `/`, a glob without `/` matches the name only and no folder). (4) `roots_indexing` is gone (upstream replaced it with `pending`); ours' copy of the test that used it now asserts `pending(None)` as main's does.

Library study: I built a probe that runs the same 775 searches, lists and content searches through ours' engine with fff-search 0.11.0 (path dependency on /home/user/base-polish) and through the merged engine with 0.12.1, over a fixed tree of 47,842 files. 742 answers are identical to the hit, score, highlight and order. The 33 that differ are 29 searches with globs and 4 `list(dirs, query)` calls (order among equal scores). Scores, typo matching, ties and counts did not change.

## for_the_app

1. State: Cargo.toml, Cargo.lock, crates/fffinder-core/** are resolved AND staged (git add). .git/MERGE_HEAD is intact. Do not re-resolve them. If a build of the root package changes Cargo.lock beyond main's plus the one `icu_normalizer` line under fffinder-core, something is wrong.

2. `Engine::roots_indexing()` is gone. Ours' start_search retry (HEAD:src/finder/mod.rs:2473-2476) must use upstream's `engine.pending(scope.as_deref())`: count it before the search, and after an answer with `indexing` wait off the UI thread `while engine.pending(scope) >= pending.max(1)` (main:src/finder/mod.rs:1410, 1456). pending returns 0 when every index the search reads is scanned, 1 when a saved index answers and the scan is still to come, 2 when a scan runs and nothing saved is open (also during any rescan and for a temporary index). With ours' root_spelling each call canonicalizes the folder on disk and takes the change log's mutex as well as index locks: keep it off the UI thread, as main does.

3. `SearchRequest` has ours' fields `sort: Option<SortOrder>`, `full_metadata: bool`, `last_opened: bool`. Main's literals (main:src/finder/mod.rs:1390, src/server/mod.rs:407) need them or `..Default::default()`. `SearchResponse` has `truncated`, `sort_chooses`; `GrepResponse` has `more`; `Engine::grep_cancellable(&req, Option<&Arc<AtomicBool>>)` is unchanged from ours.

4. `SearchSettings` field order is: follow_symlinks, watch, git_recency, content_index, preload_files, save_index, typos, case, max_file_size_mb, time_limit_secs, threads. Both `save_index` and `typos` default to true; `index_options()` is still the first five. The Settings dialog needs both switches; if settings.json key order is pinned anywhere (tests/settings_file.rs, manual's `search` record table), save_index comes before typos.

5. `SearchResponse.indexing` and `GrepResponse.indexing` are true whenever the live scan runs, also when a saved index answered. Ours' is_busy / 'Indexing…' / search_waiting logic (`indexing && rows.is_empty()`) will therefore show the indexing message for a search the saved index answers with nothing, until the scan ends. I think that is truthful (the scan may still bring results) but it is your call; `pending(scope) == 1` tells 'a saved index answered'.

6. `Engine::wait_ready` now returns as soon as every root is searchable, which with a saved index is at once. Ours' read_recents (wait_ready, follow_changes, recents) then shows Recents from the saved index and its follow_changes() answers false while the scan runs. Keep both pieces of the status poll that both sides have: on `was_scanning && !scanning` rerun the search and reload Recents (the engine does not count the end of the first scan as a change), and afterwards the FOLLOW_TRIES loop that asks follow_changes() until it is true.

7. `Engine::forget` and `Engine::remember` now move `Engine::changes()`. A Finder with a name search on screen will at its next look get from changes_for: the path, for a file that left an index without a reporting watcher or a file that came back; `None` (anything may have changed) after a folder was forgotten, or after a folder came back to an index whose watcher does not report to the engine. Recents sees its count move too. This is what makes searches and Recents in other windows follow Move to Trash, Delete, Put Back and Undo, with watching on and off, and it needs no app code. Side effect to expect: the window that did the trashing dropped its rows already, so after a FOLDER was trashed its own quiet rerun comes out unchanged and counts as one miss in ours' Behind pacing. If a UI test pins 'no search runs again' after a trash or put back, this is the cause; do not remove the engine counts, tell the orchestrator.

8. `Engine::remember` still returns 0 for an index that has a watcher (upstream leaves it to the watcher), so main's `if changed > 0 { index_changed }` in trash.rs does not fire with watching on. With ours' check_index_for_changes running, the restored file now reaches searches on screen through the counts about one look later.

9. `Engine::prepare(scope, timeout)` is ours' version: it finds the index the search goes to (root_spelling) and waits for that index's live scan, not for a saved index. Only tests call it (tests/controls.rs:2251 on ours).

10. Globs changed with fff-search 0.12.1, for every caller of the engine: `*` and `?` no longer cross `/`; a glob without `/` is matched against the name of a file at any depth and matches no folder (so Kind Folder with `*notes*` finds nothing; `**/*notes*/` does); a glob with a `/` is matched from the search location's top (`Mine/*` is only what is directly in Mine; `oth*/` only a top-level folder). `src/**/*.rs`, `*.pdf`, `!*.log`, `**/Brand?guidelines/** colors` behave as before, so the Search Syntax dialog's examples (src/finder/dialogs.rs) and the manual's are still right. If a UI or nu test types a glob that relied on `*` crossing a slash or on a bare glob matching a folder, change the glob, not the engine.

11. `Engine::list(true, Some(query), limit)` (fff dirs with a query) returns folders with equal scores in another order than with 0.11.0 (0.12.1 breaks ties by index order), so a limit can cut different ones. `list(false, ...)` and every `Engine::search` came out identical in my comparison. A server or nu test that pins the order of `fff dirs <query>` may need a look.

12. Unchanged and still there for the harness: `Engine::report_change_for_test(was, now)`, `follow_changes()`, `changes() -> (u64, u64)`, `only_written_since(seen)`, `changes_for(req, numbers, lists)`. Upstream's additions as on main: `save_indexes()` (call at quit, main:src/lib.rs:137), `saved_index::stable_name` (used by main's src/thumbnails.rs), `EngineOptions.db_dir` now also holds `indexes/`.

13. Five new test names in the core crate to add to /home/user/merge-notes/tests-expected.txt (874 becomes 879): engine::tests::what_the_engine_forgets_and_remembers_counts_as_a_change, engine::tests::a_file_the_watcher_reports_is_left_for_it_to_count, engine::tests::what_comes_back_where_a_watcher_takes_it_in_is_counted, engine::tests::a_saved_index_answers_every_search_as_the_scanned_one_does, engine::tests::a_restored_root_reports_its_changes_once_it_is_scanned. All 210 expected core names are present.

14. Could not settle without the app: whether the extra quiet reruns after forget/remember disturb any of ours' UI tests about reruns; how start_search should combine `pending` with ours' Stale/Behind (both mechanisms can fire when a scan ends; the second replaces the first); what the window should say while a saved index answers with no hits; `cargo clippy --workspace --all-targets --features term` and the macOS build of the crate.

15. For the docs (second agent's files, I did not touch them): the merged manual line 1033 and CHANGELOG line 26 already say that with watching off only what other programs change waits for Rescan, which matches the engine now. The manual's glob row ('A glob against the path inside the search location') says nothing of the new rule for a glob without a slash; a sentence there would be worth having.

16. Leftovers of mine you may delete at the end: /home/user/target-core (2.3 GB, my target directory, also holds the probe binaries) and /home/user/merge-notes/scratch/core (231 MB: the three versions of engine.rs, both diffs, the fff-search diffs, the probe sources under probe/, battery.tsv, the fixture tree, out.old.txt and out.new.txt). To rerun the comparison: /home/user/target-core/debug/probe-old and probe-new, each with `fixture/tree battery.tsv`, then compare.py.

## meets

1. **topic**: 1. Which index a search reads
   **decision**: Rule applied: what a search looks through goes through RootIndex::read()/write(); what scans, watches or reports progress stays on the live picker. Every index access in the merged engine.rs, by line: read() at 1464 search_root (so words, quoted words, globs, folder filters, each accent spelling, near misses, both passes of a sorted search, one-folder searches however spelled, temporary indexes), 1671 glob, 1709 recents, 1804 grep_cancellable (the conflict), 1990 list, 2162 folder_stats_for, 2450 remember; write() at 2304 track_open, 2361 and 2389 forget, 2465 remember. Live picker on purpose: 119/123 restore_and_save (wait_for_scan, save), 221 and 235 RootIndex::follow (base path and watch subscription), 261 scanning, 269 status, 884 save_indexes, 1009 prepare (waits for the scan, as upstream left it), 1016 rescan, 1180 report_change_for_test (stands in for the live watcher), 2249 Engine::watch, 2535 Drop. No index is read by root_spelling, index_spelling, changes_for, app_hits, strict_words (they use root paths, the change log or the app list). A temporary index has no saved index, so read() gives its live picker. `indexing`: search (1281) and grep (1780) set it from scanning() of the live picker, so it is true whenever the hits may come from a saved or half-scanned index; in a sorted search the answer that is returned carries the flag of the pass its hits came from (the early returns hand back the unsorted pass's response whole). `pending(scope)` uses ours' root_spelling, so it counts the index the search really goes to. Pinned by the new test a_saved_index_answers_every_search_as_the_scanned_one_does (engine.rs:9453): 20 requests (word, two words, capital, quoted, `*.md`, `notes/** todo`, `/notes/ todo`, `todo !notes/`, résumé typed both ways and without accents, a near miss, one letter, an app, Kind Folder, Kind Document, files_only, a size sort that chooses, a folder, the same folder spelled `other/../notes`), a folder outside the roots, list with and without a query, grep, grep_cancellable and grep in a respelled folder give the same answers from a saved index with a scan that never ends as from the scanned index, with indexing true and pending 1 (0 for the temporary index). Sizes and dates are in the snapshot (fff-search 0.12.1 src/index/snapshot.rs:388), so date tie-breaks, sorts and Recents work on a saved index; git status is not (None until the scan).
   **changed_outside_hunks**: None in search code: git had already merged upstream's root.read() into ours' search_root, list, recents, glob, folder_stats_for and track_open, and I checked each. Added the test at engine.rs:9453. Engine::pending got one doc sentence (it asks the disk where the folder is and takes index locks, so it is not for a window's thread), because with ours' root_spelling it canonicalizes the folder on every call.

2. **topic**: 2. Indexing, and when a search runs again (engine side)
   **decision**: `Engine::roots_indexing` no longer exists; `Engine::pending(scope: Option<&Path>) -> usize` is upstream's, unchanged in body. It sums, over the indexes a search of `scope` reads, scanning + not-searchable: 0 = everything scanned; 1 = a saved index answers while the scan runs; 2 = a scan runs with nothing saved open (first launch, saving off, a temporary index, or any rescan). `wait_ready` returns once every root is searchable (saved index open or scan done). `is_scanning`, `status()` and `SearchResponse/GrepResponse.indexing` speak of the live scan. The engine does NOT count the end of the first scan as a change in Engine::changes(): the app's status poll (`was_scanning && !scanning`, same code on both sides) already reruns the search and reloads Recents then, and `pending` drops.
   **changed_outside_hunks**: engine.rs:7496, ours' copy of the test searches_a_folder: `engine.roots_indexing()` to `engine.pending(None)`, exactly as main's copy of that test has it (3fcaae6 removed roots_indexing). The doc sentence on pending mentioned above.

3. **topic**: 3. Watching
   **decision**: (a) Ours' subscription is not a watcher in upstream's sense. `watches`/`is_watched` count Watch handles given out by Engine::watch (fff watch clients, who want a `removed` for every file of a trashed folder). If the engine's own subscription counted, forget would leave every folder to the watcher whenever watching is on, and upstream's 'leaves the index at once' would be lost in the default setup. So `follow` does not touch `watches`. (b) forget and remember are noted as changes where no watcher tells a search. Facts, checked with a live watcher on 0.12.1: after forget took a file out, the watcher still reports Removed (remove_file_by_path is true for a tombstoned file); after forget emptied a folder, the watcher reports nothing; a file that returns to a path the index held is reported Modified (counted for Recents only by ours' Changes::note, on 0.11.0 too); the files of a folder that returns are reported Created. Hence: forget counts a file as Removed unless the index's watcher already reports to the engine (new RootIndex::follows), and counts a folder it emptied like a rescan (changes_for answers None: any search may have listed a file in it), always. remember, in an index without a watcher, counts each file it brought back as Created; in an index left to its watcher (upstream's rule, unchanged: it still returns 0 there) it counts each file item as Created, and a folder like a rescan only when the watcher does not report to the engine. More than 512 files are one rescan-like count. This holds with watching on and off and for a saved index. (c) A restored index has no watcher and reports nothing by itself; forget/remember reach it through write() and count as above. (d) `follow` never goes through read(): it asks the live picker, which has no watcher until its scan and post-scan are done, so it answers false until then exactly as before, and the app's existing retry loop subscribes afterwards. New test a_restored_root_reports_its_changes_once_it_is_scanned shows a restored root's changes are counted after its scan.
   **changed_outside_hunks**: Upstream's Engine::forget (engine.rs:2348): collects the files it took out and how many a folder pass removed, then counts as described; the return value is the same sum as before. Upstream's Engine::remember (2437): the match on has_watcher became `found: Option<Vec>`; the watcher branch calls the new count_returned (2497), the other branch counts the files handle_create_or_modify accepted. New: RootIndex::follows (209), Changes::note_own (742). Doc comments updated to say what is counted: is_watched, struct Changes and `listed`, Engine::changes, changes_for's Returns, forget, remember. Tests added: what_the_engine_forgets_and_remembers_counts_as_a_change (5811), a_file_the_watcher_reports_is_left_for_it_to_count (5887), what_comes_back_where_a_watcher_takes_it_in_is_counted (5920), a_restored_root_reports_its_changes_once_it_is_scanned (9669). Upstream's test a_saved_index_answers_until_the_scan_ends got `followed: Arc::default()` in its RootIndex literal (new field, would not compile otherwise).

4. **topic**: 4. The Trash (engine side)
   **decision**: API as on main, signatures untouched: `Leaving::note(paths) -> Leaving`, `Leaving::gone(self) -> Gone`, `Gone::paths()`, `Gone::is_empty()`, `Engine::forget(&self, gone: &Gone) -> usize`, `Engine::remember(&self, back: &[PathBuf]) -> usize`, both re-exported types in lib.rs. Both still run off the UI thread and now also take the change log's mutex for a moment after the index locks are released. Their return values mean what they meant (files that left or came back into an index; remember still returns 0 for an index with a watcher).
   **changed_outside_hunks**: See item 3.

5. **topic**: 8. fff-search 0.12.1 against what ours assumes about 0.11.0
   **decision**: One test of ours failed, and the cause is the library's globs; see library_findings. I did not emulate the old glob matching: the change is what upstream's commit 21f3322 brings, upstream's own search and `fff files` get it too, and ours' promise in the record (folder-filter-any-kind) is that a token like `oth*/` is still read as a glob, which holds. The assertion keeps its point with a glob that says the same under the new rule. Everything else ours leans on is unchanged: per-character scores (neo_frizbee is 0.13.3 in both locks), the typo budget, how many hits come back and in what order, constraints, get_dirs, the watch API and the watcher's event kinds.
   **changed_outside_hunks**: engine.rs:6446, ours' test folder_filters_narrow_searches_that_can_list_folders: `find("archive oth*/", Folder)` became `find("archive oth*/*/", Folder)`, same expected result ["todo-archive"], with a comment that a `*` stops at a slash.

## resolutions

1. **file**: Cargo.toml
   **where**: [dependencies] image / resvg
   **decision**: Ours wanted the seven image formats for its own thumbnails (1acaff3); theirs moved resvg 0.46 to 0.51 and dropped the remark that GPUI builds it (06fce3f). Merged: ours' image line and comment, theirs' resvg line and comment. Everything else in the file is main's. Checked that ours' comment 'all of which GPUI already builds' is still true: gpui 0.3.0 asks for bmp, gif, ico, jpeg, png, tiff, webp and more unconditionally (~/.cargo/registry/src/*/gpui-0.3.0/Cargo.toml:369).

2. **file**: crates/fffinder-core/Cargo.toml
   **where**: [dependencies] hayro / icu_normalizer
   **decision**: Theirs: hayro 0.8 to 0.10. Ours: icu_normalizer 2 with compiled_data (362de8f). Both kept. Ours' comment 'The app's UI kit builds it already, with these features' still holds: icu_normalizer 2.4.0 gets compiled_data from idna_adapter 1.2.2 <- idna 1.1.0 <- url 2.5.9 <- gpui 0.3.0 (cargo metadata, resolve features).

3. **file**: Cargo.lock
   **where**: whole file
   **decision**: `git checkout main -- Cargo.lock`, then `cargo metadata --offline`: cargo added the one line `"icu_normalizer",` to fffinder-core's dependencies. Nothing else differs from main's. No `cargo update`.

4. **file**: crates/fffinder-core/src/config.rs
   **where**: struct SearchSettings and its Default
   **decision**: Ours added `typos` (Allow typos), theirs `save_index`, both after `preload_files`. Order is now preload_files, save_index, typos, case: theirs' struct doc says 'the ones after `save_index` apply to each search', which is true of typos. Ours' wider doc on `case` ('content search, quoted words, and globs') kept. Both default to true.

5. **file**: crates/fffinder-core/src/engine.rs
   **where**: use lines (four hunks)
   **decision**: Union of both: ours' listing, Constraint, FuzzyQuery, ParserConfig, Score, SearchResult, WatchEventKind, Cow, VecDeque, Range, Mutex; theirs' saved_index::{Key, SavedIndexes}, DirItem, Deref, DerefMut, AtomicUsize. MixedSearchConfig stays out: ours no longer uses fuzzy_search_mixed.

6. **file**: crates/fffinder-core/src/engine.rs
   **where**: struct RootIndex and RootIndex::start
   **decision**: Theirs added `saved` (the saved index) and `watches` (live Watch subscriptions), ours `followed` (the engine's own subscription). All three fields, in that order.

7. **file**: crates/fffinder-core/src/engine.rs
   **where**: impl RootIndex: follow against restore_and_save, read, write, searchable, pending, spellings, is_watched
   **decision**: Both sides added methods at the same spot. All are there: theirs in theirs' order, then ours' `follow` after `is_watched`. `follow` is byte for byte ours and deliberately asks the live picker (self.picker), not read(): the watcher belongs to the live index.

8. **file**: crates/fffinder-core/src/engine.rs
   **where**: Engine::grep_cancellable, loop over the indexes
   **decision**: Ours changed the loop to `for (ix, root) in indexes.iter().enumerate()` (to say when roots were left out), theirs changed `root.picker.read()` to `root.read()`. Merged: ours' loop, theirs' read. Mutating this line back to root.picker.read() fails my new saved-index test (0 content hits instead of 3) and no other test.

9. **file**: crates/fffinder-core/src/engine.rs
   **where**: tests: scope_follows_the_base_spelling
   **decision**: RootIndex literal with all three new fields.

10. **file**: crates/fffinder-core/src/engine.rs
   **where**: tests: after scope_follows_the_base_spelling
   **decision**: Ours inserted a_folder_is_searched_by_the_names_its_index_has here and moved highlights, roots_are_normalized and subsequence further down unchanged; theirs inserted spells_an_item_the_way_fff_spells_the_root and folders_are_spelled_as_fff_stores_them before those three. Merged: theirs' two tests, then ours' test; the three base tests stay once, where ours has them (checked identical to base and to theirs' copies). RootIndex literals got the other side's fields.

11. **file**: crates/fffinder-core/src/engine.rs
   **where**: tests: no_roots() helper
   **decision**: git lined ours' new helper up against the tail of base's searches_a_folder, where theirs changed `roots_indexing()` to `pending(None)`. The helper is ours as it was; theirs' change is applied where ours' copy of that test now lives (engine.rs:7496).

## tests

```json
{
 "passed": 214,
 "failed": [
  {
   "name": "config::tests::a_bad_file_that_cant_be_moved_aside_is_not_replaced",
   "why": "Fails only because the container runs as root, which is never refused a file; it fails the same way on both parents here (BRIEF.md, baselines.md). Run as user nobody (setpriv --reuid=65534) the same test binary passes all 215 tests, this one included."
  }
 ]
}
```

## tests_changed

1. **test**: engine::tests::folder_filters_narrow_searches_that_can_list_folders (ours)
   **change**: The last assertion searched Kind Folder for `archive oth*/` and expected ["todo-archive"]; it now searches `archive oth*/*/` and expects the same. The point is kept: a token with a slash at its end that has a `*` is read as a glob, not as a folder filter, and matches folders. The new query passes with 0.11.0 as well (probe).
   **justified_by**: 21f3322 (fff-search 0.11.0 to 0.12.1): 0.12.1 compiles globs with literal_separator(true), so `oth*/` no longer reaches `other/todo-archive/` (src/index/constraints.rs:593-606 against 0.11.0 src/index/constraints.rs:517-520).

2. **test**: engine::tests::searches_a_folder (base test, ours' copy)
   **change**: `assert_eq!(engine.roots_indexing(), 0)` became `assert_eq!(engine.pending(None), 0)`, as in main's copy of the same test.
   **justified_by**: 3fcaae6 removed Engine::roots_indexing and put Engine::pending in its place.

3. **test**: engine::tests::scope_follows_the_base_spelling, a_folder_is_searched_by_the_names_its_index_has (ours), spells_an_item_the_way_fff_spells_the_root, a_saved_index_answers_until_the_scan_ends (theirs)
   **change**: RootIndex struct literals got the other side's fields (`saved`, `watches`; `followed`). No assertion changed.
   **justified_by**: 3fcaae6 and 1db94a1 added saved and watches; 153eb8f added followed.

4. **test**: five new tests (listed under for_the_app)
   **change**: Added, none replaced. Three pin the change counts of forget and remember, one compares a saved index with the scanned one for every kind of search, one shows a restored root reporting changes after its scan.
   **justified_by**: The meeting of 9b3b536/1db94a1/3fcaae6 (forget, remember, saved indexes) with 153eb8f (change counts) and the rest of ours' search code.

## library_findings

1. Globs (the one change that reaches ours). 0.11.0 src/index/constraints.rs:517-520 and 540-557: `globset::Glob::new(pattern).compile_matcher()`, globset's defaults, so `*`, `?` and sets match `/` and the pattern is matched against the whole path inside the root. 0.12.1 src/index/constraints.rs:591-606 (compile_globset), used by compile_one at 529 and match_globset_pattern at 557: a pattern without `/` becomes `**/pattern`, and every pattern is built with `.literal_separator(true)`. Effect measured with the probe on 44,776 indexed files: `*serde*` 1,283 matches before, 127 now (names only); Kind Folder `*serde*` 93 before, 0 now (a folder's path ends in `/`, which a bare glob can no longer match); `README*` 0 before (it had to match from the top of the path), 1,010 now; `Mine/*` 55 before, 3 now; `main *src*` 20,238 before, 0 now; `**/src/*.rs main` 16,217 before, 4,441 now. Unchanged: `*.toml`, `*.md *.txt`, `src/**/*.rs`, `**/tests/**`, `!*.rs lib`, `*TaxEx*`, `*taxex*`, `**/Brand?guidelines/** colors`, `Mine/**`, `*.{toml,lock} cargo`, globs with accents, and ours' own scope glob from folder_glob (`Docs/Tax Returns [[]2024[]]/**`).

2. Scoring and typos: unchanged. neo_frizbee is 0.13.3 with the same checksum in both lockfiles. The typo budget is the same formula, `(first word's length / 4).clamp(2, 6)` (0.11.0 src/file_picker.rs:1113 and 1200, 0.12.1 src/file_picker.rs:1352 and 1439). The filename, exact-name, combo and path-alignment bonuses in score.rs were restructured (0.12.1 src/score.rs:707-930 against 0.11.0 src/score.rs:598-880) with the same arithmetic. In the probe every search by words (53 queries in five kinds, with typos on and off, capitals, near misses, accents in both spellings, quoted words, folder filters, one letter, six one-folder scopes, sorts that choose, limits of 5 to 2,000) returned the same hits with the same scores, highlights and order.

3. Two-word searches: 0.12.1 src/score.rs:78-111 matches the longer second word first ('reverse_pair') and the first word among the survivors; 0.11.0 src/score.rs:54-97 always started with the first. The matches and scores are the same (the library's own test longer_second_part_preserves_matches_and_first_part_positions, and 14 two-word queries in the probe).

4. Order and number of hits handed over: files are still sorted by total, then modified; 0.12.1 adds the item's address as a last tie-break (src/score.rs:1275-1285 against 0.11.0 src/score.rs:1023-1042), so equal hits now come in a fixed order. Folders had no tie-break in 0.11.0 (src/score.rs:557-600) and get index order in 0.12.1 (src/score.rs:676-682). total_matched is counted the same. A top-k shortcut per chunk exists in 0.12.1 (src/score.rs:945-975) but only below 2,048 wanted items; ours always asks for at least 4,000 (fetch + TIES_AHEAD), so through_ties sees what it saw. Visible only in Engine::list(true, Some(query)), which keeps fff's own order.

5. Watcher: src/watcher/watch.rs differs only in two test lines, so WatchEvent, WatchEventKind, WatchOptions and the 128-event batches are as they were, and SharedFilePicker::watch is identical (0.11.0 src/shared.rs:292-319, 0.12.1 src/shared.rs:265-292): it fails with WatcherNotReady until the watcher exists, and the watcher is still installed after the scan AND the post-scan (0.11.0 src/scan.rs:225-248, 0.12.1 src/scan.rs:286-322). So ours' follow and its retry timing mean what they meant.

6. Watcher event kinds that matter for forget and remember, same in both versions: a file that appears at a path the index still holds as deleted is reported Modified, not Created (`existed` check: 0.11.0 src/watcher/background_watcher.rs:621-631, 0.12.1 :689-699); the files of a directory that appears are reported Created (0.11.0 :861-872, 0.12.1 :968-979); remove_file_by_path returns true for an entry that is already deleted, so the watcher still reports Removed for a file forget took out first (0.11.0 src/file_picker.rs:1813-1821, 0.12.1 :2109-2118); a folder removal reports only files it deletes itself. `has_watcher()` is the option the picker was built with, not whether a watcher runs (0.11.0 src/file_picker.rs:672, 0.12.1 :836).

7. Saved indexes (new in 0.12.1): FilePicker::new_from_snapshot forces watch off (src/file_picker/layer_ops.rs:425-455), computes the base path the same way as a scanned picker, keeps each file's size and modified time (src/index/snapshot.rs:382-392), clears git status and frecency (src/types.rs:379-390) and marks files for a fresh read at content-search time. A saved picker's scanning flag is never set.

8. Content search: the retry that takes a filter for text when nothing matched is still there with the same condition and is still switched off by an empty raw_query, which ours relies on (0.11.0 src/grep/grep.rs:222-262, 0.12.1 :228-300). Batches now grow until a match and reset (0.12.1 src/grep/grep.rs:610-625 and 685-689 against 0.11.0 :571-594); the abort flag is looked at as before. Ours' tests on limits, the shared time limit and cancellation pass unchanged.

9. get_dirs(): same signature and still includes deleted entries (0.11.0 src/file_picker.rs:756, 0.12.1 :954). Ours added no use of it; upstream's holds_folder relies on scanned folders coming first and sorted.

10. fff-query-parser 0.12.1 differs from 0.11.0 by one refactored expression in src/config.rs:203-210; ours' WithFolders parser config reads queries as before.

## judgment_calls

1. forget and remember count in ours' change counts. This is new behaviour in upstream's two functions, not a pure merge. Without it a folder trashed in the app is never reported to searches in other windows when watching is on (measured: the counts stay where they were after the watcher ran), which would take away what ours had before the merge, when the watcher reported each file.

2. remember also counts a file that comes back to an index it leaves to the watcher. That goes one step beyond both parents: before the merge a put-back file was reported as written to on ours' side too, so searches on screen did not relist it. I added it because otherwise the merged app would follow Put Back with watching off and not with watching on, and because the task asked for both. The count is made before the watcher has taken the file back in; ours' app waits for a look without news before it searches again (Behind::due), which is seconds against the watcher's 50 ms.

3. A folder that forget emptied is counted like a rescan (changes_for gives None) instead of one entry per file: listing the files would cost a second pass over the index under the write lock. The price is one quiet rerun per search on screen.

4. A folder with no indexed file in it is not counted when it is forgotten (only its folder entries leave the index). That equals what the watcher did before the merge.

5. Glob semantics are the library's. I changed one assertion instead of rewriting user globs back to the old meaning (possible only by expanding every `*` into alternatives). Rule 2: the library update is upstream's commit.

6. save_index goes before typos in SearchSettings, following upstream's struct doc. This fixes the key order in settings.json for new files.

7. The end of the first scan is not counted as a change; the app's status poll and pending already tell the window. Counting it would have meant changing upstream's restore_and_save.

8. Engine::pending keeps upstream's body and so calls ours' root_spelling, which canonicalizes the folder and records the spelling for changes_for on every call, also in the 25 ms retry poll. Correct, off the UI thread, a few syscalls a call.

9. Engine::prepare still waits for the live scan, as upstream left it; only tests call it.

10. I staged my files (git add) so the conflicts in my part read as resolved. No commit.

11. Five new tests, placed beside the tests they belong to. Two of them set RootIndex::followed by hand to pin a rule without a live watcher; two use a live watcher with upstream's 10 s wait_until, like upstream's own watcher tests.

## doubts

1. The acting window after trashing a folder: its rows are gone already, the engine's rescan-like count makes its own search run again quietly, the answer is unchanged, and ours' Behind counts a miss (next rerun 1, 3, 7 looks later until a quiet minute). Several folders trashed in a row from a results list slow that window's following of outside changes for a while. Also check ours' UI tests that assert a search is NOT run again.

2. remember for an index with a watcher counts before the watcher has revived the file. If a window searched again within about 50 to 100 ms of the count it would miss the file and nothing would tell it again (the watcher's own report is Modified). Ours' app waits at least one 2 s look; a different caller of changes() would not be protected.

3. forget leaves the count of a single file to the watcher when RootIndex::followed is set. If the OS event never arrives (inotify watch limit reached, event loss without a rescan), nothing counts it. Before the merge the index would not have changed either in that case.

4. A race can count a file twice: forget reads `follows` as false, the engine subscribes a moment later, the watcher then reports the same removal. Harmless for searches (the second changes_for finds the file no longer listed), one redundant Recents reload.

5. Upstream's own gap, unchanged and not fixed: an item trashed while the first scan runs is taken out of the saved index only. If the walker had already passed it, the scanned index still holds it when it takes over, and the watcher starts after the scan, so the item can come back into results until a Rescan.

6. Pre-existing in ours with 0.11.0 and still so: when another program (not fffinder) puts a file back at a path the index held as deleted, the watcher says Modified and searches on screen are not told. Only fffinder's own Put Back and Undo are covered by the new count.

7. changes_for answering None after every forgotten folder also clears the kept list of changed files (count_rescan), so file changes from just before it are answered with None as well. Correct, coarser.

8. Engine::pending in the 25 ms poll: canonicalize on a dead network mount would block that background thread; it also moves the folder to the front of the 16 remembered respellings each call.

9. The saved-index test assumes a scanned and a restored index score alike. True in a temp folder outside git (no frecency, no git status); inside a git repository the restored index has no git status until the scan and hits would differ in git_status.

10. Not verified here: the crate on macOS (C dependencies do not cross-compile in this container), `--features term`, and anything in src/, tests/, examples/. The Windows check was clippy for x86_64-pc-windows-gnu, not a run.

11. Rust formatting and clippy were run for the core crate only; the root package still had conflict markers.

12. The glob change is user-visible and in no changelog entry: upstream's says only 'Updated fff-search from 0.11.0 to 0.12.1'. Kind Folder with a bare glob such as `*notes*` now finds nothing.

13. Upstream's quirk kept as on main: the doc line 'fff returns `/`-separated relative paths on every OS.' now sits on folder_prefix (engine.rs:3740) instead of join_rel.

## lock

Started from main's (`git checkout main -- Cargo.lock`), then a plain `cargo metadata --offline`, which added exactly one line: `"icu_normalizer",` in the dependency list of fffinder-core. `git diff main -- Cargo.lock` shows that line and nothing else; it is also byte for byte what git's own merge had produced. The image features needed no change: every optional dependency of image for the seven formats is already in main's lock because gpui 0.3.0 turns them on. Check for second copies: a script compared the (name, version) list of all [[package]] entries of main's lock and the merged one: 986 in each, identical lists. icu_normalizer is there once (2.4.0, already pulled in by idna_adapter 1.2.2 <- idna 1.1.0 <- url 2.5.9 <- gpui 0.3.0, with compiled_data on), image once (0.25.10). No `cargo update` was run. Building, testing and clippy for Linux and for x86_64-pc-windows-gnu left the file unchanged.
