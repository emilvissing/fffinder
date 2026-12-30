# The app agent's report (src/, tests/, examples/, the merge commit)

## status

green

## commit

a1a22efb302721a2cb325ae9696739bc1161d7e4

## summary

The merge is committed on search-ui-polish as a1a22ef with two parents (5d53524 and 404db16), nothing pushed. On that commit check.sh ends with CHECK OK (fmt, clippy, 878 tests passing in 16 binaries, the three known root-only failures), the term clippy is clean, 24 term tests pass, the Nushell checks pass, and the test names equal /home/user/merge-notes/tests-expected.txt (881 names: the 879 plus two tests I added). /home/user/polish-tools/xcheck.sh also type-checks and lints that commit for x86_64-pc-windows-gnu and aarch64-apple-darwin, with and without the term feature.

The six conflicted files are resolved by rule 1. Ours' src compiled against the new libraries without any port beyond the conflicts; one test needed the new open_window. Nine tests failed on the first run and all were ours: three because upstream's drop_rows reloaded the columns without ours' selection (fixed in the code), four because gpui-kit 1.1 turns a menu of more than 20 entries into a scrolling one capped at half the window's height (the harness now scrolls to the item, as a person would), and two because a 1.1 button no longer takes the keyboard on a right click (expectations changed, see tests_changed).

Three things I added that are in neither parent, each for a fault the merge would otherwise have brought and each with evidence: (1) the window that trashes a folder from its own search results no longer counts a miss in ours' pacing for the engine's rescan-like count (engine doubt 1; reproduced first: two folders in a row held the search back, new test); (2) a search whose index does not report changes yet goes on asking until it does, because upstream's rerun comes within 25 ms of the scan's end where ours' came up to 600 ms later, and with upstream's timing alone a 20,000-file folder outside the search locations stopped following its files (A/B probe, new test that fails 3 of 3 without the change); (3) `--here` and "in_folder" narrow the window inside its build closure (new pub fn open_window_here), since a window now opens in a task and narrowing after the await could come after the first answer.

Probes that cannot be tests (they depend on a scan's real time) are kept with their output described in /home/user/merge-notes/scratch/app/probes/README.md; pictures of the merged window are in /home/user/merge-notes/scratch/app/shots/. I also ran the real debug app under Xvfb: first launch with --here, a second launch handed over with --here, a third without it.

## checks

```json
{
 "fmt": true,
 "clippy": true,
 "clippy_term": true,
 "tests_passed": 878,
 "test_binaries": 16,
 "term_tests_passed": 24,
 "names_match_expected": true,
 "nu_check": true,
 "failed_as_root_only": [
  "a_folder_that_cant_be_read_shows_a_lock",
  "a_change_that_could_not_be_written_is_written_with_the_next",
  "config::tests::a_bad_file_that_cant_be_moved_aside_is_not_replaced"
 ]
}
```

## meets

1. **topic**: Brief 2: indexing, and when a search runs again
   **decision**: start_search counts engine.pending(scope) before the search and, after an answer with `indexing`, waits off the UI thread until it drops, then searches again: upstream's rule, in place of ours' rerun every 600 ms (rule 2, 3fcaae6; the index is committed in one step at the scan's end, fff-search 0.12.1 src/scan.rs:250-270, so the periodic reruns found nothing new). Around it ours holds: the rerun of a search that was asked for is one that was asked for (Behind::as_of), a quiet one stays quiet with Stale::Everything, new_search is taken by the first answer so a rerun keeps selection and scroll, `partial` replaces results that came from an index being built, AbortOnDrop still stops a replaced content search, results_pending still makes Return wait when nothing is listed and an index is being built.
   **evidence**: mod.rs:2350-2531. Tests of ours that pass unchanged: indexing_stays_while_the_search_is_tried_again, a_folder_whose_index_is_still_being_built_doesnt_say_no_results, a_search_run_again_for_the_index_shows_no_sign_of_running, a_search_that_runs_again_keeps_its_place, return_before_the_results_are_in_waits_for_them and its siblings, the content-search cancellation tests. Probe /home/user/merge-notes/scratch/app/probes/saved_index_probe.rs on 240,000 files: with pending 1 the window showed 302 results from the saved index without the file added while closed; after the scan 303 with it, the selected row still selected, the scroll offset unchanged.

2. **topic**: What the window shows while a saved index has answered and the scan still runs
   **decision**: Its hits are the results, Return moves into them at once, and the sidebar says Indexing with the scan's count. When the saved index found nothing the file area says "Indexing…" with the count, and Return waits; after the scan the search runs again and shows what it finds or No Results. This is what main does too (main:src/finder/mod.rs:3248) and what ours' empty_message does unchanged.
   **evidence**: Probe output: 'NOTHING at open ... pending 1: names [], title Some("Indexing…"), skeleton false, indexing Some(188354)', then 'names ["zzqq new.txt"]' after the scan, then 'No Results' for a query with nothing.

3. **topic**: What a rerun started by upstream's wait means for ours' pacing
   **decision**: It is never counted as a miss. For a search that was asked for the rerun resets the bookkeeping, as before. For a quiet one the answer that sends it into the wait is not judged (ours' `retry`), and the rerun is marked results_behind.excused, so coming out as it was leaves the misses where they were. Before the merge the last rerun of ours' own loop was judged, so a rescan that changed nothing counted one miss in a window whose status poll was not running; the window whose poll runs reset it within 400 ms anyway. Selection and scroll: untouched, the rerun is not a new search.
   **evidence**: mod.rs:2514-2518 and Behind::caught_up at mod.rs:489-499. No test can stage a quiet search on a scanning index without timing (ours' record live-search-results says the same of `partial`); this is by reading.

4. **topic**: Brief 4 and engine doubt 1: the Trash, and the acting window's own quiet rerun
   **decision**: Reproduced first: with the engine counting an emptied folder like a rescan, the window that trashed two folders from its results ran its search again twice, found what it already showed, and was held back three looks for the next real change (0 or 1 folder: no delay). Now index_changed records the engine's count (own), a look whose news includes counts before it marks the pending rerun excused, and an excused rerun that comes out as it was adds no miss. The rerun still happens, so nothing is skipped; the engine's counts are untouched.
   **evidence**: New test a_folder_trashed_among_the_results_doesnt_hold_the_search_back (tests/finder.rs:1040) failed before the change with ["atlas", "Project Atlas.txt"] and passes after. trash.rs:536-539, mod.rs:1797-1801.

5. **topic**: Brief 4: what is selected after Move to Trash, left_behind, listed_len, the filter
   **decision**: Upstream's drop_rows drops rows at once; ours' next item comes from selection_list() and is selected by path in the rows, in the first column (select_row_in_columns inside select_paths) or in the further column in use (reload_columns_selecting). When the window left its place in the same update (its own folder went to the Trash) the rows left behind stay their moment and the parent is read: no empty file area in between. listed_len and the filter's keep set follow because drop_rows goes through rebuild_rows.
   **evidence**: the_next_item_is_selected_in_the_column_one_left_for_the_trash, escape_lets_go_of_the_item_selected_in_a_column and what_undo_puts_back_in_an_earlier_column_leaves_the_one_in_use failed with theirs' reload_columns and pass; upstream's eight new tests in tests/file_ops.rs pass, a_selection_made_while_the_index_catches_up_holds with its 10 iterations. Probe of trashing the folder the window is in: states seen were atlas's row, then the same row under the parent's name, then the parent's three items, never zero rows.

6. **topic**: Brief 5: Quick Look's window and start-up
   **decision**: forget_presses runs when Quick Look's window is released, inside upstream's task. --here and in_folder narrow the window in its build closure, so the unscoped search's task is replaced before its first poll and can never answer.
   **evidence**: a_window_opened_with_here_shows_nothing_from_outside_its_folder now also asserts the scope is Folder the moment the window is there; with the `if here` block removed it fails with 'left: Computer right: Folder'. Real debug app under Xvfb with the demo folder: `fffinder DEMO/Projects --query readme --here` listed only the two READMEs under Projects; a second launch `DEMO --query roadmap --here` exited 0 and the running window showed DEMO's two Roadmap.md; a third launch `DEMO/Product --query roadmap` without --here stayed narrowed (Product/Roadmap.md only).

7. **topic**: Brief 6: Settings
   **decision**: Seven switches, Save indexes on disk then Allow typos; ours' Nushell rows and the rest came through git's merge unchanged.
   **evidence**: dialogs.rs:78-84; settings_search_engine clicks both switches; picture /home/user/merge-notes/scratch/app/shots/m-settings.png beside ours-before p-settings.png (same layout, one more switch).

8. **topic**: Brief 7: the harness and the examples
   **decision**: Git's merge of tests/common/mod.rs, examples/screenshot.rs and examples/drive.rs is right: upstream's block_test and awaited opening on ours' versions. One change of mine in the harness (click_menu_item scrolls).
   **evidence**: All 16 test binaries build and pass; the screenshot example rendered nine pictures here with wgpu on lavapipe, with key:, type:, click: and hover: steps.

9. **topic**: Brief 9: GPUI Kit 1.1 against what ours assumes
   **decision**: Two differences reach ours. (1) A button leaves the keyboard where it is for every mouse button, so the state ours' two tests set up with a right click no longer exists; expectations changed. (2) A menu of more than 20 entries scrolls at min(half the window, 450 pt); the item menu has 22, on main as well. I left the app as upstream ships it and taught the harness to scroll. Everything else ours pins (keyboard after dialogs, arrow keys and clicks in menus, history menus, tooltips with shortcuts, tab bar scrolling and drops, double clicks, scroll handles, which window a key acts in) passes unchanged.
   **evidence**: Probe: after a right click 'button=Some(false) search=Ok(Some(true))'. Picture /home/user/merge-notes/scratch/app/shots/item-menu.png: in a 1100x700 window the item menu ends at Nushell Actions; Rename, Duplicate, Make Symbolic Link, Compress and Move to Trash are below its edge. Upstream's own Actions menu avoids this with `.scrollable(true).max_h(window.viewport_size().height - ui(16.))` (src/finder/toolbar.rs:1065).

10. **topic**: A folder outside the search locations (found while checking the wait; in no report)
   **decision**: Only a search asks a temporary index to report its changes, and fff-search watches a folder only after scan and post-scan. Ours' rerun came up to 600 ms after the scan, upstream's within 25 ms. A/B on the merged tree with the window's clock in step with the real one: with upstream's wait a 20,000-file outside folder never showed a new matching file in 20 s (300 and 3,000 files did, after 3 s); with ours' old timing it did after 3 s. Now a search whose follow_changes() said no goes on asking every 400 ms for up to half a minute in its own task (follow_once_watched, shared with the status poll, which already did this for the search locations).
   **evidence**: mod.rs:2523-2529 and 4452-4470; probe /home/user/merge-notes/scratch/app/probes/outside_live_probe.rs; new test results_in_a_folder_outside_the_search_locations_follow_its_files passes 12 of 12 alone and in every full run, and fails 3 of 3 with the branch removed.

11. **topic**: Engine for_the_app 2: roots_indexing is gone
   **decision**: start_search uses engine.pending(scope) as main does, counted in the background before the search and polled off the UI thread.
   **evidence**: mod.rs:2414, 2508.

12. **topic**: Engine for_the_app 3: SearchRequest and the responses' fields
   **decision**: Nothing to do: ours' literals have ours' fields and main's server literal was merged by git.
   **evidence**: The workspace builds; tests/server.rs passes.

13. **topic**: Engine for_the_app 4: order of save_index and typos
   **decision**: The dialog follows config.rs.
   **evidence**: dialogs.rs:78-84; tests/settings_file.rs passes.

14. **topic**: Engine for_the_app 5: `indexing` is true also when a saved index answered
   **decision**: Kept as truthful: see the second entry.
   **evidence**: Probe output quoted there.

15. **topic**: Engine for_the_app 6: wait_ready, Recents and the status poll
   **decision**: Both pieces of the poll are there as git merged them: at the scan's end the search runs again and Recents is read again, then the indexes are asked to report until they do (now through follow_once_watched).
   **evidence**: mod.rs poll_index_status; probe: Recents showed 500 items from the saved index with pending 1 and no placeholders, and after the scan was read again with the new file first.

16. **topic**: Engine for_the_app 7 and 8: forget and remember move the counts
   **decision**: Other windows follow through ours' looks with no app code. The acting window's miss is handled (above). No UI test pinned 'no search runs again'.
   **evidence**: Probe /home/user/merge-notes/scratch/app/probes/other_window_probe.rs with watching off: a second window's search lost a file and then a folder trashed in the first within two looks, and had them back two looks after Undo.

17. **topic**: Engine for_the_app 9, 11, 12
   **decision**: Nothing to do. prepare is called by tests only; no test pins the order of `fff dirs <query>`; save_indexes at quit and stable_name are main's lines, merged by git.
   **evidence**: tests/controls.rs:2255, tests/server.rs and tests/nu_module.rs pass; lib.rs:136.

18. **topic**: Engine for_the_app 10 and 15: globs
   **decision**: No UI or Nushell test typed a glob that relied on the old matching. The manual's glob row says the new rule.
   **evidence**: Probe in the merged window: `*notes*` listed files by name in any folder and no folder; `*notes*/` nothing; `**/*notes*/` the folder; `Projects/*` only what is directly in Projects. docs/manual.md:363.

19. **topic**: Engine for_the_app 14
   **decision**: Settled: the reruns after forget and remember disturb no test of ours once drop_rows keeps ours' column selection; pending and Stale/Behind combine as described; when a scan ends the wait's rerun comes first and the status poll's run_search replaces or follows it, as on both parents; clippy with the term feature is clean; macOS and Windows type-check with xcheck.sh.
   **evidence**: /home/user/merge-notes/scratch/app/xcheck-3.out: XCHECK OK at a1a22ef for both targets, check and clippy, with and without term.

## resolutions

1. **file**: /home/user/fffinder/src/finder/dialogs.rs
   **where**: search_engine_controls, the `switches` array
   **decision**: Ours added the Allow typos switch, theirs Save indexes on disk, both after the five that rebuild the indexes. Both are there, "save-index" before "typos" as config.rs and the manual have them, and the array is 7 long. Upstream's caption "The first five switches rebuild the indexes." came in by git's merge and is true of both.

2. **file**: /home/user/fffinder/src/finder/quick_look.rs
   **where**: toggle_quick_look_window, the task that waits for the window
   **decision**: Theirs opens the window in a task with quick_look_opening; ours added forget_presses() where the window's view is released. Upstream's task is taken whole and ours' call with its comment sits in its observe_release, after forget_pdf_surface. The file differs from main by those three lines only.

3. **file**: /home/user/fffinder/src/lib.rs
   **where**: run(): the first window
   **decision**: Ours called search_here on the Finder that open_window returned, in the same update, so that the search a window opens with is narrowed before it answers. Theirs makes open_window return a task and answers socket requests only after the first window is there. Merged: upstream's spawn (activate, ask for disk access, then the request loop), with the window opened by open_window_scoped(start, query, args.here, picker, cx), which narrows inside the window's build closure (lib.rs:559). Awaiting the task and narrowing afterwards would have been the literal port, but the first search runs on a background thread and could answer first.

4. **file**: /home/user/fffinder/src/lib.rs
   **where**: handle_request, UiRequest::Open (two hunks)
   **decision**: Ours' in_folder field and open_request(.., in_folder, ..) for a window that is open, and for none ours' search_here after open_window. Theirs' `opening` task and replied_once_open. Merged: both, the no-window arm calls open_window_scoped(start, query, in_folder, None, cx).

5. **file**: /home/user/fffinder/src/lib.rs
   **where**: open_window
   **decision**: open_window keeps upstream's signature and doc and calls the private open_window_scoped with here = false; the new pub fn open_window_here calls it with true, for the launch paths and the test that stands for them. tab_bar.rs, workspace.rs, examples/drive.rs and tests/settings_file.rs call open_window as on main.

6. **file**: /home/user/fffinder/src/finder/trash.rs
   **where**: imports; trash_now's next item; item_after
   **decision**: Imports are the union (FileEntry, Gone, Leaving, ViewMode). The next item is item_after(&this.selection_list(), &tried): ours' list (the rows, or the column in use), theirs' `tried` paths. item_after keeps ours' signature over &[&Path] and uses theirs' inside_any.

7. **file**: /home/user/fffinder/src/finder/trash.rs
   **where**: selection_list against items_changed, drop_rows, index_changed
   **decision**: Both sides added functions at the same spot; all four are there. In them I changed three things so that ours' behaviour holds: drop_rows calls reload_columns_selecting(select) where theirs called reload_columns (ours' 7e8df53: the next item is selected in the column in use), and selection_changed after select_paths; items_changed takes the files_changed path also when rows_left_behind() (ours' ddefe96: rows of the place the window left are not rebuilt from, the place it went to is read); index_changed records the engine's count (results_behind.own) when what left is out of the rows already.

8. **file**: /home/user/fffinder/src/finder/trash.rs
   **where**: tests module (two hunks)
   **decision**: Theirs' three new tests (deleting_from_the_trash_notes_what_left, what_left_the_trash_is_where_it_came_from, an_index_update_says_whether_there_is_anything_to_learn) and ours' four item_after tests with ours' `items` helper. The base's `rows` helper is gone with its only users, as on ours.

9. **file**: /home/user/fffinder/src/finder/mod.rs
   **where**: end of load_listing_unless, and select_paths
   **decision**: Ours' rule stays word for word in effect: nothing is selected when another item that is still listed has the selection after a rename, the first selected row is selected in the first column too, and selection_changed runs whatever was found. Upstream's select_paths is used under `if !another`, and for that I changed the helper: it calls select_row_in_columns and leaves selection_changed to its two callers (mod.rs:1710). drop_rows calls selection_changed after it.

10. **file**: /home/user/fffinder/src/finder/mod.rs
   **where**: start_search (four hunks)
   **decision**: One function with all of it: ours' quiet reruns with Stale, Behind and `partial`, the hits map, the cancellable content search, searched_folder(), search_waiting, new_search and select_in_results; theirs' `pending` counted in the background before the search and the wait `while pending(scope) >= pending.max(1)` in place of ours' loop of 24 x 25 ms. The rerun after the wait is ours' call (quiet stays quiet with Stale::Everything). Two additions of mine in its tail: results_behind.excused for a quiet rerun, and the follow-up asks when the indexes don't report yet (see meets).

11. **file**: /home/user/fffinder/tests/controls.rs
   **where**: imports
   **decision**: Union: ours' Kbd, Focusable, KeyContext, TestAppContext and theirs' point, px.

12. **file**: /home/user/fffinder/tests/controls.rs
   **where**: two hunks around a_smart_folders_filter... and the_files_get_the_keyboard_when_a_dialog...
   **decision**: Git had lined ours' two new tests up against the base's settings_text_sizes and settings_search_engine, which ours had moved further up the file. Ours' tests stand whole where they are; theirs' two changes are applied to ours' moved copies: the scroll before nu-text-bigger (controls.rs:3258) and the click on "save-index" with its assertion, before "typos" (controls.rs:3293).

## ports

1. **what**: ours' narrowing for --here and in_folder
   **where**: /home/user/fffinder/src/lib.rs:525-566 (open_window_scoped), 157, 312
   **like_upstream**: 06fce3f's lib.rs hunk makes open_window return a task and has run() await it. Narrowing can't follow that shape and keep ours' promise (before the first search has answered), so it moved into the build closure that hunk already has.

2. **what**: ours' forget_presses when Quick Look's window goes
   **where**: /home/user/fffinder/src/finder/quick_look.rs:302-304
   **like_upstream**: 06fce3f's quick_look.rs hunk (cx.defer replaced by a task that awaits the window); ours' line moved into its observe_release.

3. **what**: the test that opens a window with --here
   **where**: /home/user/fffinder/tests/finder.rs:2429 (a_window_opened_with_here_shows_nothing_from_outside_its_folder)
   **like_upstream**: 06fce3f's tests/settings_file.rs hunk: the task from open_window is run with foreground_executor().block_test(opening).

4. **what**: the harness's click_menu_item scrolls a long menu to its item
   **where**: /home/user/fffinder/tests/common/mod.rs:889-925
   **like_upstream**: No hunk to follow: upstream has no test that clicks an item below a menu's edge. Cause: gpui-component 1.1.0 src/menu/popup_menu.rs:33 and 1742-1746 (SCROLLABLE_ITEM_COUNT = 20 forces `scrollable`), 1786-1789 (cap: half the window's height or 28.125 rem); the item menu has 22 entries.

5. **what**: two tests on the buttons under No Results
   **where**: /home/user/fffinder/tests/controls.rs:1947 and 1991
   **like_upstream**: Like 06fce3f's own change of sort_menu_items (the kit changed what is right). Cause: gpui-component 1.1.0 src/button/button.rs:945-952, on_any_mouse_down prevents the focus for every button, where 0.8.1 src/button/button.rs:858-865 did it for the left button only.

6. **what**: a comment of ours that named the right click
   **where**: /home/user/fffinder/src/finder/mod.rs, run_empty_action
   **like_upstream**: None: the comment said a right click puts the keyboard on the button, which 1.1 no longer does. The code it explains is unchanged.

7. **what**: examples/screenshot.rs, examples/drive.rs and the harness's two window openings
   **where**: /home/user/fffinder/examples, /home/user/fffinder/tests/common/mod.rs:204-227
   **like_upstream**: Git applied 06fce3f's hunks to ours' versions without conflict; I read both histories, they compile, and I ran the screenshot example (below). Nothing else of ours in src/ needed a change to compile: the first build of the library after the conflicts had no error and no warning.

## tests_changed

1. **test**: a_button_under_no_results_takes_no_keyboard_away_with_it (tests/controls.rs)
   **change**: The middle part clicked the button with the right button and expected the keyboard on it, then on the files after a click. Now: the search field is clicked first (the forty Tabs before it leave the keyboard on some control), the right click must leave the button without the keyboard, and after the click the search field still has it, where Down Arrow moves into the results (files focused, Budget.csv selected). The Tab part and the last part are unchanged. The point holds: the button takes no keyboard away.
   **justified_by**: 06fce3f (gpui-kit 1.1.0): gpui-component 1.1.0 src/button/button.rs:945-952 prevents the focus on a press of any mouse button; 0.8.1 did only for the left one.

2. **test**: a_button_under_no_results_that_goes_by_itself_leaves_the_files_the_keyboard (tests/controls.rs)
   **change**: Same steps. After the right click the button's focused() is Some(false) where it was Some(true), and once the toolbar's button has widened the search and the button is gone, the keyboard is still in the search field (asserted on the field) where it had moved to the files; Down Arrow then gives the files the keyboard and selects Budget.csv, as before. The name now says more than the test can show: no mouse or key puts the keyboard on that button any more, so ours' focus-lost recovery for it can't be driven from a test.
   **justified_by**: 06fce3f, same lines.

3. **test**: a_window_opened_with_here_shows_nothing_from_outside_its_folder (tests/finder.rs)
   **change**: It called open_window and then search_here in one update. It calls open_window_here and runs the task with block_test, and it now also asserts, before anything settles, that the scope is Folder and Budget.csv is not listed. Stronger, not looser.
   **justified_by**: 06fce3f: open_window returns a task, so the window is not there when it returns.

4. **test**: click_menu_item in tests/common/mod.rs, used by a_press_on_another_item_that_ends_a_rename_leaves_that_item_selected, a_press_on_another_row_that_ends_a_rename_leaves_that_row_selected_in_its_column, a_click_on_another_result_that_ends_a_rename_leaves_that_result_selected, a_press_on_a_file_that_ends_a_rename_in_the_tree_leaves_the_file_selected
   **change**: When the item is past the menu's edge the helper turns the wheel over the menu by the distance needed, then asserts it is visible and clicks, as before. No assertion of the four tests changed.
   **justified_by**: 06fce3f: gpui-component 1.1.0 src/menu/popup_menu.rs:1742-1746 and 1786-1789.

5. **test**: settings_search_engine, settings_text_sizes, sort_menu_items (tests/controls.rs, upstream's own changes on ours' copies)
   **change**: The click on "save-index" with its assertion, the scroll before nu-text-bigger, and the menu labels without the "Sort By" header. The first two I placed by hand in ours' moved copies; the third git merged.
   **justified_by**: 3fcaae6 and 06fce3f.

## tests_added

1. a_folder_trashed_among_the_results_doesnt_hold_the_search_back (tests/finder.rs:1040): two folders trashed from the window's own results, then a new matching file must show after two looks. Fails without results_behind.own/excused.

2. results_in_a_folder_outside_the_search_locations_follow_its_files (tests/finder.rs:1503): a 3,000-file folder outside the search locations with watching on; after the search has answered from the built index, the index must come to report (tried for up to ten seconds, like ours' results_follow_what_a_watched_index_reports) and a new matching file must be listed. Fails 3 of 3 without the follow-up asks.

## tests_failing

## changed_in_others_parts

1. docs/manual.md:337 (the docs agent's question 2): "A search that runs again as it is, as with Refresh, while the index is being built, or when files it lists come and go" now reads "when a search location finishes indexing" in place of "while the index is being built". The merged app reruns when an index is ready, not every 600 ms during the build.

2. docs/manual.md:363 (the engine agent's item 15): the glob row got one sentence: "`*` and `?` stop at a `/`, and a glob without a `/`, such as `*notes*`, is matched against the names of files alone, in any folder." The README's and the Search Syntax dialog's rows are unchanged; their example behaves as before.

3. Nothing in crates/fffinder-core, the manifests or Cargo.lock: `git diff main -- Cargo.lock` is still the one icu_normalizer line after every build.

4. Shared notes, not the repository: /home/user/merge-notes/tests-expected.txt has my two test names (881), and /home/user/merge-notes/baselines.md has a paragraph saying so.

5. checkmd.py on the four documentation files after the edits: 0 problems.

## docs_settled

1. 1. Order of the switches: the dialog has Save indexes on disk before Allow typos (src/finder/dialogs.rs:78-84), as manual lines 1037-1038 and 1141-1142. No text changed.

2. 2. A search while the index is built: (a) answered from a saved index it runs again by itself when the scan ends, keeps the selection and the scroll offset (probe, 240,000 files); (b) "Indexing…" shows also when the saved index found nothing, stays while the search is tried again, and gives way to the result or No Results after the scan (probe and ours' two tests); (c) a folder outside the search locations still says "Indexing…" while its index is built (ours' test passes). Text: line 337 changed as above; lines 130 and 390 and CHANGELOG line 34 stand.

3. 3. Recents at launch: read_recents waits with main's wait_ready, so with a saved index Recents showed 500 items while pending was 1, no placeholders, and was read again when the scan ended with the new file first (probe). No text changed.

4. 4. Watching and the Trash: the engine's own subscription is not counted by is_watched (engine report), upstream's tests pass in the harness, which has watching off, and a search in another window followed a trashed file, a trashed folder and Undo within two looks (probe). Protocol line 106, manual line 1033 and the changelog lines stand.

5. 5. fff-search 0.12.1: no expectation of an app test changed, and the engine agent changed one glob assertion. Manual line 363 says what a glob is matched against now; lines 376, 382 and 1038 and CHANGELOG lines 27, 28, 37, 62, 63 stand on tests that pass unchanged.

6. 6. GPUI Kit 1.1: the tests behind lines 122, 167, 285, 876 and 888 pass unchanged. The two differences found (a right click no longer puts the keyboard on a button; menus of more than 20 entries scroll) are described by no sentence of the manual. No text changed.

7. 7. examples/screenshot.rs: true as written. It rendered here with wgpu on Mesa's lavapipe (I installed mesa-vulkan-drivers and libegl1 with apt for that), and key:, type:, click: and hover: steps replayed. No text changed.

8. 8. --here and in_folder: the window a launch or a request opens is narrowed as it is made (test with a mutation check, and the real app under Xvfb for a first, a second and a third launch). The arm for an app running with no window (macOS) calls the same function and was not run. No text changed.

9. 9. Move to Trash: "selects the next item", also in the first column and in the column in use, and the status bar's counts hold after upstream's drop_rows (the_next_item_is_selected_after_moving_one_to_the_trash, the_next_item_is_selected_in_the_column_one_left_for_the_trash and the status bar tests pass). No text changed.

## judgment_calls

1. Rule 2, upstream's: the search on screen runs again when an index is ready, not every 600 ms. Ours' record (live-search-results) promised quiet reruns 'every 600 ms or less' during a rescan or build; the index changes only when a scan commits, so nothing visible is lost but the timing that the next call depended on.

2. New code in neither parent: follow_once_watched after a search whose indexes don't report yet. It restores what ours' 600 ms gave by luck and goes further (a folder whose post-scan takes up to half a minute becomes live, where ours covered about 600 ms). I chose ours' existing loop over a single late ask because the loop is how the window already treats the search locations.

3. New code in neither parent: Behind.own and Behind.excused. An excused rerun that comes out as it was leaves the misses as they are; one that came out fresh resets them as always.

4. A quiet rerun started by the wait is excused too, as the task text asked. Before the merge the last rerun of a rescan that changed nothing counted one miss in windows whose status poll wasn't running. Now it doesn't, which also makes those windows agree with the one whose poll resets the bookkeeping at the scan's end.

5. open_window_here is a new public function, so that the launch, the request and the test share one way that narrows in the build closure. The alternative, a `here` argument on open_window, would have changed seven of upstream's call lines.

6. select_paths no longer calls selection_changed; its two callers do. In drop_rows that makes the call unconditional, which is what ours' listing reload did after a trash; it is idempotent.

7. items_changed reloads instead of dropping rows while rows are left behind. For up to 150 ms the inert rows of a folder that went to the Trash stay on screen, as ours' rule has it for any place the window leaves; upstream alone would empty the file area at once.

8. The item menu's new scrolling is left as upstream ships it and the harness scrolls. Giving the menu the height upstream's Actions menu has would show it whole again, but it would change released behaviour that no commit of ours is about.

9. The two button tests keep their steps and change the expectations the kit changed, rather than adding a step that puts the keyboard in the files so that the old assertions still read true.

10. Manual line 337 says 'when a search location finishes indexing', the manual's own wording at line 130, rather than the docs agent's suggested 'when an index is ready'.

11. Environment: I installed mesa-vulkan-drivers and libegl1 with apt to run the screenshot example, ran xcheck.sh three times (its worktree /home/user/fast/xcheck is now detached at a1a22ef), and ran the debug app under Xvfb on display :99, stopped afterwards.

## doubts

1. Attack the tail of start_search first (src/finder/mod.rs:2502-2530). It has three ways on: the wait and rerun, the follow-up asks, or nothing. The follow-up loop lives in search_task for up to 30 s after an answer and asks every 400 ms; for the search locations it duplicates the status poll's asks while fff-search is finishing. A newer search drops it. I found the fault it mends by reasoning about timing, not from a failing test, so look for a sibling: anything else of ours that leaned on a rerun coming late.

2. The excused bookkeeping is reasoned, and only its own-trash half is tested. A look that lands between the engine's count and index_changed (microseconds, both on the UI thread's queue) would still count one miss. An excused rerun also covers any outside news that arrived with it, so one real miss can go uncounted. The half for the wait can't be staged in a test at all.

3. The new test results_in_a_folder_outside_the_search_locations_follow_its_files depends on a real watcher within ten seconds, like ours' existing watcher test. It would also have failed on ours before the merge: under the harness's clock the old 600 ms was no protection, the behaviour held in real time only. On macOS and Windows it has never run.

4. Nothing ran on macOS or Windows. xcheck.sh type-checks and lints both, links nothing. The arm of handle_request for an app with no window (macOS only) is exercised nowhere, as before the merge.

5. gpui-kit 1.1 beyond the tests: I looked at nine pictures (search, No Results, Settings, Search Syntax, tabs, a tooltip, the Actions and item menus, columns in dark) and compared Settings with ours before the merge. That is not a visual review. The item menu cut at half the window's height is the one thing I saw that a user will dislike, and it is upstream's.

6. The saved-index behaviour in the window (answers at once, reruns at the scan's end, selection and scroll, Indexing…, Recents) rests on probes that need a 240,000-file tree and real time, kept in /home/user/merge-notes/scratch/app/probes with a README. No permanent test in the app covers a saved index; the engine has the engine agent's.

7. drop_rows against rows_left_behind: when the window has left its place, what left the disk is not dropped from the rows on screen; they go within 150 ms or when the new place is read. A reviewer for upstream may read 'leave the list at once' more strictly.

8. The two button tests now assert through ui.snapshot("search").focused(), a kit test-support fact I had not seen used for the search field in this suite before; it answered Some(true)/Some(false) correctly in a probe.

9. Inherited and unchanged: the engine agent's doubts 2 to 9 (among them upstream's own gap: an item trashed during the first scan can come back until a Rescan). The glob change is in the manual and in the commit message but in no changelog entry, since the released sections are main's and say only 'Updated fff-search'. README and manual still name Rust 1.95 while this tree needs 1.100 or later here.

## left_undone

1. The item menu (22 entries) scrolls at half the window's height since gpui-kit 1.1, on main too. Not changed. If the owner wants it whole again: `.scrollable(true).max_h(window.viewport_size().height - ui(16.))` on the menu in item_menu (src/finder/menus.rs), as actions_menu has at src/finder/toolbar.rs:1065, and the harness's scrolling then never triggers.

2. No changelog entry for what a glob matches now, or for the scrolling menus: the commit template says none, and the released sections must equal main's.

3. Nothing pushed, no tag, no branch touched but search-ui-polish's tip.

4. Not deleted: the engine agent's /home/user/target-core (2.3 GB) and /home/user/merge-notes/scratch/core, which it offered for deletion; a reviewer may want its probes. Mine are in /home/user/merge-notes/scratch/app (5 MB: probes, pictures, logs of check.sh and xcheck.sh, the commit message).

5. The apt packages mesa-vulkan-drivers and libegl1 stay installed in this container; the proposed cloud environment's setup script would need them for /home/user/polish-tools/shot.sh to work.

6. /home/user/polish-tools/demo does not exist in this container and I did not create it there (that worktree is not mine); my copy of the demo folder is /home/user/merge-notes/scratch/app/demo/Studio, with /home/user/merge-notes/scratch/app/shot.sh as the matching script.
