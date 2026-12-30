# The docs agent's report (CHANGELOG.md, README.md, docs/)

## status

done

## summary

The four documentation files are resolved in the working tree of /home/user/fffinder and have no conflict markers. Nothing is staged or committed: /home/user/fffinder/CHANGELOG.md, /home/user/fffinder/README.md and /home/user/fffinder/docs/manual.md still show as UU until someone runs git add. I edited no other file and ran no cargo command.

- CHANGELOG.md: ours' 49 entries are under [Unreleased]; everything from "## [0.6.0]" down equals main's byte for byte.
- README.md: main's short README, with two of ours' three changes put back; the third has no place there and is in the manual.
- docs/manual.md: three marker blocks (two of them in the same table) merged with both sides' text.
- docs/protocol.md: git's merge read whole and left as it is.
- Four sentences of ours corrected, one of them by the conflict itself. Nine questions are left for the agent who merges the app.

Final checks: the rg for markers finds nothing; all 159 links, images and heading anchors in the four files resolve; every table has the same number of cells per row; code fences are closed; there are no doubled blank lines. The checker I used is /home/user/merge-notes/scratch/docs/checkmd.py (run it from /home/user/fffinder with the four file names).

## for_the_app

1. Settings > Search engine, order of the two new switches. The manual lists Save indexes on disk before Allow typos (docs/manual.md lines 1037-1038) and `save_index` before `typos` in the `search` record (lines 1141-1142), as crates/fffinder-core/src/config.rs has the fields in the working tree now. The `switches` array in src/finder/dialogs.rs is still in conflict (ours' "typos" against theirs' "save-index"). Put "save-index" before "typos" there, or swap the manual's rows to the dialog's order. Both come after the five that rebuild the indexes, so manual line 1045 and the dialog's caption "The first five switches rebuild the indexes." hold either way.

2. A search while the index is being built (docs/manual.md lines 130, 337 and 390; CHANGELOG.md line 34). Check in the merged app: (a) a search answered from a saved index runs again by itself when the scan ends and keeps the selection and the scroll position, which line 337 promises for a search that runs again while the index is being built and line 390 (upstream's) describes as running again on its own; (b) "Indexing…" still shows for a search with nothing to list while a location is scanned, also when the saved index answered with nothing, stays put while the search is tried again, and gives way to No Results after the scan; (c) a folder outside the search locations still says "Indexing…" while its temporary index is built, since it has no saved index. I left line 337's "while the index is being built". Upstream's rerun now comes when a saved index opens or a location finishes, not every 600 ms; if no rerun happens during the build any more, "when an index is ready" is the truer wording.

3. Recents at launch (docs/manual.md lines 139 and 404; CHANGELOG 0.6.0's entry). The corrected line 139 and line 404 ("It waits for the index to be ready") assume that ours' read_recents waits with main's wait_ready, which returns once a saved index is open, and that Recents is read again when the scan ends (poll_index_status does that on both sides). If Recents in the merged app still waits for the scan, 0.6.0's "searches and Recents work at once" is untrue for the branch.

4. Watching and the Trash (docs/protocol.md line 106, docs/manual.md line 1033, CHANGELOG 0.5.2's first entry, CHANGELOG.md line 26). These hold only if ours' own subscription to each index's watcher (RootIndex::follow, Engine::follow_changes) is not counted by is_watched. Otherwise every trashed folder is left for the watcher as soon as a search or Recents has shown, and "leave them at once" is untrue. With Watch folders for changes off, check that an item moved to the Trash leaves a search and Recents in another tab at once and that Put Back brings it back (upstream's index_changed). Decide whether forget and remember count as changes for other windows; the manual's Watch row says the indexes "and with them search results and Recents" follow.

5. fff-search 0.12.1. Sentences that describe how the library matches rest on tests: docs/manual.md line 376 (accents: two accented letters, three when the first word has twelve letters or more), line 382 (Ranking and limits), line 1038 (Allow typos), and the [Unreleased] entries at CHANGELOG.md lines 27, 28, 37, 62 and 63. Where a test's expectation has to change for 0.12.1, its sentence changes with it. Two things I checked by reading: the limits 20,000, 2,000 and 5,000 are fffinder's own constants, and the library's typo allowance (query length / 4, clamped to 2..6) is the same in both versions, so "lets a word go without two of its letters or more" in line 28 still describes it.

6. GPUI Kit 1.1. The same rule applies to what ours' text says about the kit's behaviour: tooltips that show shortcuts (docs/manual.md line 122), the tab bar's scrolling, drops and middle clicks (167), double-clicks (285), the Back and Forward menus (876), and which part has the keyboard after a click, a menu or a dialog (888).

7. examples/screenshot.rs (docs/manual.md line 1345, ours' text). "It draws with Metal on macOS and with wgpu on Linux, where Mesa's software drivers will do" and the `--do STEP` steps must still be true once the example is ported to gpui-kit 1.1, where windows open in a task and gpui_renderer_wgpu replaces gpui-pre-wgpu.

8. `--here` and `in_folder` (docs/manual.md lines 76 and 79, docs/protocol.md line 131). With windows opening in a task and requests waiting for the first window, `--here` from a second launch and `"in_folder": true` must narrow the search of the window the request has just opened.

9. Move to Trash (docs/manual.md line 514, "selects the next item"; CHANGELOG.md line 55, "Move to Trash selects the next item in the first column too"; manual lines 157-158 on what the status bar counts). Check after upstream's drop_rows is merged with ours' selection code and listed_len.

## changelog

Headings now: "# Changelog" and its intro; "## [Unreleased]" with "### Added" (9 entries), "### Changed" (8) and "### Fixed" (32), which are ours' 49 in ours' order; then "## [0.6.0] - 2026-12-24", "## [0.5.2] - 2026-11-19", "## [0.5.1] - 2026-11-09" and the older sections as on main, with main's two new link definitions at the foot. [Unreleased] has no link definition, as on both sides.

The three entries from 66c919b (quoted words, the Allow typos switch, globs following the letter case setting) are under [Unreleased]: Added 1 and 2, Changed 1. Main has none of them, and 66c919b is not an ancestor of main. Comparing every entry line: none of the 49 is in main's file, none of main's 114 entries is under [Unreleased], and no entry or first sentence appears twice.

Check of the released sections: `diff <(sed -n '/^## \[0\.6\.0\]/,$p' CHANGELOG.md) <(git show main:CHANGELOG.md | sed -n '/^## \[0\.6\.0\]/,$p')` prints nothing, and cmp on the same two streams agrees. The four lines above [Unreleased] equal main's too. Against ours' [Unreleased] at HEAD the section differs only in the two sentences listed under sentences_corrected (lines 26 and 58).

## readme

1. **ours**: The Filters bullet under "Inside the app": "Save a search and its filter in the sidebar as a Smart Folder." became "Cmd+S saves a search, with its filter, in the sidebar as a Smart Folder." (60df179 moved Save to the scope bar and added Cmd+S).
   **outcome**: Kept. Main's README still has the bullet, shortened, under "Nushell" > "In the app" (README.md line 79). Its first sentence is main's; its second, main's "Save one in the sidebar as a Smart Folder.", is replaced by ours' sentence, because in ours a Smart Folder is a saved search and Cmd+S with no search showing saves nothing. docs/manual.md has it as well: line 667 and the shortcut table at line 909.

2. **ours**: A row in the search syntax table: `"tax exemption"` | Quoted words, matched in the name as written. The table's first column was widened for it.
   **outcome**: Kept. Main's README still has the table (README.md lines 48-56). The row is back as the second row, the first column is widened by two as ours had it, and the other rows read as on main ("Fuzzy words. Every word must match.", "Either extension."). docs/manual.md line 361 has the row too.

3. **ours**: The Settings paragraph: "the `nu` to use" added to the list of what Settings chooses.
   **outcome**: Dropped. Main's README has no Settings section any more; git had lined the paragraph up against main's "In the app" bullets, which was a false match. docs/manual.md has it under Settings > Nushell (line 1056, Choose…, with Find Automatically and Look Again on the next line) and as `nu_path` in the settings.json table (line 1128).

## manual

docs/manual.md had three marker blocks, not two; two are in the Settings > Search engine table.

1. Line 1033, the "Watch folders for changes" row. Both sides rewrote it. It now has ours' first sentence ("…and with them search results and Recents.") and upstream's exception after "Off, they update on Rescan" (items fffinder moves to the Trash or deletes leave at once, items it puts back return at once). This is the only line of the file that is in neither side.
2. Lines 1037-1039. Upstream's new row "Save indexes on disk" comes first, then ours' "Allow typos", then ours' "Letter case in searches", which replaces the base row "Letter case in content search" that upstream had left untouched.
3. Lines 1141-1142, the `search` record: `save_index`, then `typos`.

The order in 2 and 3 follows crates/fffinder-core/src/config.rs as the engine agent has resolved it in the working tree (preload_files, save_index, typos, case). It also keeps the index switches together and puts Allow typos beside the letter case row.

Overlaps without a conflict: both sides had changed "Changing one of the five switches" to "the first five switches" in the same words (line 1045), and it stays true with seven switches. Upstream's other changes came in whole by git's merge: line 86 (later launches search the saved index), line 390 (When the index is ready), line 1217 (`indexes/` in the data folder) and line 1256 (Rust 1.95). Checked line by line: every line either side added or changed is in the result, except the two versions of the Watch row. Against ours the file differs by upstream's eight changes and my one correction at line 139.

docs/protocol.md (no conflict): read whole. It has upstream's version 0.6.0 in the status example, the `scanning` sentence about the saved index, and the paragraph on Trash and `removed` events under /v1/watch. It has ours' `scope` spellings, the sentence on /v1/selection for a place just gone to, and `in_folder` in /v1/open. Nothing in it contradicts the other side as text; whether line 106 holds depends on the engine (see for_the_app).

## sentences_corrected

1. **file**: /home/user/fffinder/CHANGELOG.md (line 26, [Unreleased] > Changed, "Search results and Recents follow files that other programs add, remove, or rename…")
   **was**: A search by contents still waits for Refresh (Cmd+R), and with Watch folders for changes off everything waits for Rescan.
   **now**: A search by contents still waits for Refresh (Cmd+R), and with Watch folders for changes off what other programs change waits for Rescan.
   **why**: 9b3b536 and 1db94a1, released in 0.5.2. With watching off, what fffinder itself moves to the Trash or deletes now leaves the index and the list at once, and what Put Back, Undo or Redo brings back returns at once. "everything waits for Rescan" contradicted 0.5.2's first and third entries.

2. **file**: /home/user/fffinder/CHANGELOG.md (line 58, [Unreleased] > Fixed, "After going to another place…")
   **was**: That lasted up to a minute for Recents while the index was being built, and as long as it took for a folder on a slow network volume: …
   **now**: That lasted up to a minute for Recents before the index was ready, and as long as it took for a folder on a slow network volume: …
   **why**: 3fcaae6, released in 0.6.0. Recents now reads the saved index within a moment while the index is being built (main's wait_ready returns once a saved index is open). The long wait is left only where no index is ready: a first launch, saving turned off, a new search location.

3. **file**: /home/user/fffinder/docs/manual.md (line 139)
   **was**: A place that takes longer than about a sixth of a second to read, as Recents does while the index is being built, or a folder on a slow network volume, shows placeholders from then until it has been read.
   **now**: A place that takes longer than about a sixth of a second to read, as Recents does before the index is ready, or a folder on a slow network volume, shows placeholders from then until it has been read.
   **why**: 3fcaae6, for the same reason. The new wording matches the Recents section ("It waits for the index to be ready") and upstream's heading "When the index is ready".

4. **file**: /home/user/fffinder/docs/manual.md (line 1033, the Watch folders for changes row; settled by the conflict)
   **was**: Keep the indexes current while fffinder runs, and with them search results and Recents. Off, they update on Rescan.
   **now**: Keep the indexes current while fffinder runs, and with them search results and Recents. Off, they update on Rescan, except that items fffinder moves to the Trash or deletes leave them at once, and items it puts back from the Trash return at once.
   **why**: 9b3b536 and 1db94a1. The exception is upstream's own wording, taken whole.

## doubts

1. Nothing is staged. CHANGELOG.md, README.md and docs/manual.md are resolved in the working tree but still show UU, as the engine agent's config.rs does. I left the shared index alone while others work; whoever makes the commit runs git add.

2. The correction at CHANGELOG.md line 26 is a judgment. Read strictly inside its entry, "everything" meant everything other programs do, which is still true. I changed it because 0.5.2's notes, two sections down, say that with watching off what Put Back brings back returns at once, "instead of after a Rescan".

3. README: I took the Filters bullet to be the passage ours' Cmd+S change belongs to, so main's "Save one in the sidebar as a Smart Folder." gave way to ours' sentence. Under a stricter reading (main rewrote the sentence, so ours' wording has no place) it would be dropped; the manual has it either way.

4. Left as they are, though upstream's saved index touches them. (a) docs/manual.md line 130, first two sentences, base text that upstream kept: with a saved index "Indexing…" also shows for a search that found nothing in the saved index while the scan runs. (b) docs/manual.md line 764, ours: "a chooser indexes every search location itself each time it opens" is still true, but on main a chooser also opens the saved indexes, so it can answer at once. (c) CHANGELOG.md line 34: "\"Indexing…\" blinked the same way while the index was being built" is still true for letters typed, though 3fcaae6 ended the retry every 600 ms that also made it blink.

5. Not caused by the merge and not changed: the `search` record's `case` row (docs/manual.md line 1143) still says "Content search case", while the Settings row has been "Letter case in searches", for content searches, quoted words and globs, since 66c919b.

6. Rust 1.95 is main's number, kept as told in README.md line 39 and docs/manual.md line 1256. /home/user/merge-notes/STATE.md notes that main needs at least Rust 1.100 in this container. The crates that ours' two additions bring (the image codecs, icu_normalizer) declare at most 1.88, so ours does not raise it by their declarations.

7. I ran no cargo command. Every statement about behaviour comes from reading both sides' code, commits and records, not from the merged app. The for_the_app list says where that matters.
