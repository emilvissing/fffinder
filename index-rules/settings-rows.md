# Step 3, the Settings side: a location's index rules on its row

Built in the night of 31 Dec 2026 on the owner's Mac, on `index-rules-per-location`, on top of the engine side
(`engine.md`). The owner had said to go on with what was left of the usage limit; the design choices below were
made by the session and its builder, not by the owner, and each is easy to change. Nobody has seen it drawn: it
was built and tested through the test window's element tree, and the app was never run.

## State

- `e46ec3c` set a search location's index rules on its row in settings: **reviewed, and on the fork** on
  `index-rules-per-location` since 02:41 on 31 Dec (a plain push). It replaces the builder's `70917aa`.
- The fork also has a branch `index-rules-settings-unreviewed` at `70917aa`. It was pushed as a checkpoint while the
  review ran, so that the work existed off the Mac, and is superseded. Whether it is deleted is the owner's call.
- Checked after the review, apart from the reviewer: format, clippy with and without `term`, the whole suite three
  times (956 of 956: the 940 of `60a4297` and sixteen new, none gone), the 24 `term` tests.

## What the builder made

WHAT IT LOOKS LIKE AND DOES (Settings > SEARCH LOCATIONS). Nothing was rendered to pixels and the app was never run: all of this is from the element tree in tests.

Closed (the default, and again every time Settings opens):
- Each location row is now: folder icon, path, status text, X, and one new control. The status text got an id so tests can read it: `("root-status", ix)`, label "4 files" / "indexing… N" / "N files, finishing…" (unchanged wording).
- New control `("root-rules", ix)`: ghost, extra-small, icon only: ChevronRight closed, ChevronDown open (the app's disclosure pair in views/sidebar/groups), tooltip "Index rules: what this folder’s index holds". It sits AFTER the X.
- Measured: with the rules closed, 13 controls below the list (add-root, rescan, follow-symlinks, typos, threads-more, ap-dark, ui-text-bigger, choose-nu, terminal-app, use-nu-env, nu-text-bigger, sidebar-list, settings-done) have exactly the bounds they have with 60a4297's dialogs.rs; only remove-root moved 28 px left. The existing Settings tests pass untouched.

Open (one location at a time, under its row, inside the same bordered list; container id `root-rules-open`, 356 px tall at 100%, 412 px at 110%):
1. `root-rules-git`, muted 11 pt line. In a repository: "This folder is in a git repository. Without rules, its index holds hidden files too, and leaves out what .gitignore and .ignore files in it exclude." Outside (macOS): "This folder is not in a git repository. Without rules, its index leaves out hidden files and folders, folders such as node_modules and Library/Caches, and what .gitignore and .ignore files in it exclude." (other systems: "...node_modules and target/debug...").
2. Label "Rules, one a line", then `root-rules-input`: a wrapper div around the kit's Textarea (mono, small, auto-grow 3 to 8 rows, placeholder "e.g. !Library/Preferences"; "e.g. !node_modules" off macOS). Hint under it: "A line leaves a folder or file out, as a line of a .gitignore does. A line that starts with ! brings back one the index skips, as !Library/Preferences does. Hidden files and folders come back only with the switch below."
3. `root-rules-hidden`: switch "Index hidden and ignored files". Under it: "Hidden files, files a .gitignore leaves out, and the folders the index skips by itself all come in, so the index can get much larger. The Git column and the git: filters stop working for this folder."
4. `root-rules-ignore-files`: switch "Follow .ignore files" (on by default). Under it: "Leave out what .ignore files in this folder exclude."
5. `root-rules-state` (muted line, left) and `root-rules-apply` (button "Apply", right). The line reads "Rules take effect with Apply, which scans this folder again." / "Changed, not applied yet. Apply scans this folder again." / "Applying…". Apply is disabled while nothing differs from the rules in use.
- `rules-file-unreadable`: a line in the danger colour under the list, shown only while index_rules.json exists and could not be read: "<path>/index_rules.json can’t be read, so the rules in it aren’t in use. Apply on a folder’s index rules keeps it as index_rules.bad.json and writes a new file."

Behaviour: nothing reaches the engine or the disk before Apply (typing and switches only change the draft). Apply -> Settings::set_index_rules, off the window's thread, chained after any pending reread: read index_rules.json, set this location's entry (LocationRules::save_change), write the file whole through write_file (temp file + rename), then engine.set_index_rules(what the file now holds), which restarts that location's index only; then the window polls the index status, so the row counts the new scan, and a search on screen reruns through the engine's rescan count (no new window code for that). Return in the field makes a new line and Settings stays open; Tab goes to the first switch, Shift+Tab back; Escape closes Settings; Done still has the keyboard on opening and Return there closes. The wheel over the field scrolls the dialog.

CHOICES THAT WERE NOT GIVEN TO ME, each easy to change:
1. The opener is after the X, not before it. Reason: return_in_settings_closes_it_and_removes_no_search_location asserts that Tab from Done reaches ("remove-root", 0) first, and existing tests had to pass untouched. Changing it is one line in dialogs.rs plus that test.
2. Icon-only chevron, no text label. Reason: with the X before it a labelled button read oddly; the price is discoverability (tooltip and manual only).
3. The git-case line is first, not fourth as the brief listed it: it is the baseline the controls change. It is worded "Without rules, ..." so it stays true whatever the switches say.
4. One location open at a time, plain ids for the open part. Closing the rules, opening another row's, or reopening Settings drops an unapplied draft without asking.
5. Unreadable file: Apply moves it aside as index_rules.bad.json (bad-2 and so on), exactly as an unreadable settings.json is treated (same function), starts the new file from the rules the engine has in use (so rules read before the file broke are kept), and says so twice: the line before Apply, a warning notification after. The alternative was to disable Apply until the file is fixed by hand.
6. A write that fails applies nothing (warning notification with the error, the draft stays, Apply stays enabled). Reason: rules only the engine had would be silently undone by the next reread of the file.
7. Apply hands the engine the whole file as it then is, so a hand edit of another location made since the last read takes effect with the same Apply.
8. Settings now rereads index_rules.json each time it opens (only when writing is on), so the rules shown are the file's and the unreadable line is current. This applies hand edits at that moment, which was not asked for.
9. The rules shown come from engine.index_rules() when the row opens; no second copy is kept.
10. Whether the folder is in a repository is asked of the disk in the background when the row opens (new pub Engine::in_repository, a one-line wrapper of the engine's private function), because RootStatus.git_repo reads false once the first switch is applied. Until the answer arrives the status's word is shown, so the line does not jump.
11. Lines are tidied when read from the field: spaces at both ends dropped (a leading space disables a rule in fff-search), empty lines dropped, NUL characters removed (the one thing fff-search refuses). Comment lines are kept. The field's text is not rewritten after Apply.
12. Example rule and folder names follow the system (Library/... only on macOS), by cfg!() so every branch compiles everywhere.
13. Removing a location closes its open rules and keeps its entry; Reset and Index Entire Disk leave the rules file alone (I found no reason to touch it); a folder added has no rules unless the file has an entry for it.
14. With writing off (tests, tools) Apply gives the rules to the engine only.
15. What follows Apply (notification, status poll) is detached, so it still happens if the rules or Settings are closed right after the click.
16. A public test accessor Finder::open_index_rules(cx) -> Option<(PathBuf, IndexRules)>, because a wrapper div cannot report the field's text.
17. Search Syntax footer now ends: "Hidden files are indexed only where the search location is in a git repository, or where its index rules in Settings bring them in."
18. Not bound: Cmd+Return as Apply (not asked; the dialog's handling of a secondary Enter was not explored).

## Tests

- None of the new window tests compile at 60a4297 (the ids and Finder::open_index_rules do not exist there), so 'seen failing' below means: with one temporary change to the source, run, then restored (git status clean after each). 19 such changes were run.
- core index_rules::a_change_to_one_location_keeps_the_rest_of_the_file: an entry for another path stays when one location is set, default rules remove only that entry, the first change creates the file, no temp file is left. New function; NOT seen failing by a mutation at this level.
- core index_rules::a_change_keeps_a_file_that_cant_be_read_beside_the_new_one: the typo file is at index_rules.bad.json byte for byte, the new file holds the rules in use plus the change, a second bad file goes to index_rules.bad-2.json. Not mutated at this level; the same behaviour failed at window level (see settings_says_... below).
- core index_rules::a_change_that_cant_be_written_leaves_the_file_as_it_was (unix): in a folder set to 0500 both a good and a broken file are left byte for byte and an error comes back. Not mutated.
- core engine::a_location_can_hold_hidden_and_ignored_files (extended by two lines): Engine::in_repository is true for the nested repository and false for the plain folder although the index with the switch reports git_repo false. Not mutated.
- controls a_locations_index_rules_stay_closed_until_asked_for: no part of the rules exists when Settings opens; opening shows all six parts with the defaults (hidden off, .ignore on, Apply disabled, 'not in a git repository'); add-root moves down by exactly the panel's height and Done does not move; closing puts four controls below back to the pixel; Settings reopens closed; no unreadable line without a file. Failed with the open rules kept across reopening ('assertion failed: !ui.exists("root-rules-open")').
- controls a_rule_applied_in_settings_brings_back_a_folder_the_index_skips: with a search for 'quarterly' on screen, typing !node_modules changes the state line and enables Apply but the engine's rules, the index and the results stay as they were; after Apply the engine has the rule, the file is indexed, the row reads '5 files' (was '4 files'), the search behind Settings lists quarterly.js by itself, Settings stays open; emptying the field and Apply takes it out again. Failed four ways: engine not given the rules; status not polled after Apply (row label); the field's text ignored; typing applied at once (state line read 'Rules take effect with Apply').
- controls rules_applied_as_they_are_closed_still_reach_the_index: Apply, then the rules and Settings closed before anything ran: the file is indexed and the window's own file count goes 4 to 5. Failed with the follow-up task owned by the open rules ('left: 4 right: 5'). An earlier form that only closed Settings did not fail under that change, so I sharpened it.
- controls each_index_rules_switch_does_what_it_says_once_applied: .secret, node_modules/quarterly.js and a Roadmap.md named in a .ignore. First switch + Apply: [in, in, out]; second switch off too: all in; second alone: [out, out, in]; both back: no rules entry and all out. A switch alone changes nothing before Apply. Failed with either switch left out of the applied rules, with a switch applying at once ('a switch waits for Apply too'), and with the engine not given the rules.
- controls index_rules_say_whether_their_location_is_in_a_git_repository: after `git init` the line starts 'This folder is in a git repository. Without rules, its index holds hidden'; with the first switch applied every status row has git_repo false and the reopened line still says in a repository. Failed with the disk's answer thrown away (line fell back to the index's word).
- controls applying_one_locations_index_rules_leaves_the_other_location_alone: two locations; an added one opens with no rules; a rule applied to the second does not bring back the first's node_modules; opening the first's rules replaces the second's and shows none; a file made later in each folder shows that only the applied location was indexed again; the second's rules are unchanged and are shown when its row opens; removing it closes its rules and keeps its entry, and adding it again brings them back. Failed with the other location's rules dropped on Apply, with open rules left after the row was removed, with the engine not given the rules, with the text ignored.
- controls return_in_the_rules_field_makes_a_new_line_and_tab_leaves_the_field: Return gives two lines and Settings stays open; Tab puts the keyboard on root-rules-hidden and typing there changes nothing; Shift+Tab returns to the field; nothing was applied; Escape in the field closes Settings; the draft is gone on reopening; Return on opening is still Done. Failed with the plain fixed-rows layout in place of auto-grow ('assertion failed: on(&mut ui, "root-rules-hidden")': Tab stayed in the field), with drafts kept across reopening, and with typing applied at once.
- controls index_rules_can_be_reached_at_a_bigger_text_size_in_a_small_window: 1100x700 (the size a window opens at) at 110%: the wheel over the field scrolls the dialog by exactly the delta; field, both switches, state line and Apply are visible and above Done; all are clicked and the applied rules are {!node_modules, hidden on, .ignore off}; Done is visible and closes. It failed only under the mutations that break applying; the reachability part itself was NOT seen failing by a mutation.
- settings_file index_rules_applied_in_settings_are_written_to_their_file (writing on, harness temp settings folder): a file with an entry for /somewhere/else is byte for byte the same after typing and a switch, and the engine has only what the file had; after Apply the file holds the location's three fields and still the other entry (2 entries), the engine equals the file, settings.json is byte for byte unchanged, and a new tab's reread leaves the rules and the search finds the file. Failed with the write skipped, with typing applied at once ('nothing is written before Apply'), with the first switch left out, and with the file not read when Settings opens.
- settings_file settings_says_when_the_index_rules_file_cant_be_read_and_apply_keeps_it: no line without a file; with '{ a typo' the line is visible and names index_rules.json and index_rules.bad.json; the file is untouched until Apply; after Apply index_rules.bad.json holds '{ a typo', the new file holds the rule, the engine equals it, one notification was added, the line is gone. Failed with the file not looked at on opening, with the flag never set, with the set-aside skipped, and with the write skipped.
- settings_file index_rules_that_cant_be_written_are_not_applied (unix): settings folder at 0500: no file appears, the engine's rules stay empty, one notification, Apply still enabled; after 0700 the same Apply works. Failed with a failed write applied anyway ('Settings says so: left 0 right 1') and with the write skipped.
- Stability: the 8 controls tests and the 12 settings_file tests were run 20 times each, 0 failures of 40 runs.
- No test for the Search Syntax footer sentence: it is text in an element without an id; I changed the words only.

## Documentation

docs/manual.md:
- "Index rules": the opening no longer says Settings has no controls or that fffinder never writes the file. It now says the rules are set in Settings > Search locations with Apply, that fffinder keeps them in index_rules.json, that Apply writes it and hand or script edits still work, and that the rest of the section describes the file and how a rule is read. The file's shape, fields, the 'how a line is read' and 'what a line can't do' lists are kept as they were, plus one sentence that Settings leaves a NUL out of what it applies.
- Same section: the file is also read each time Settings opens; a new paragraph on what Apply does to the file (reads first, changes its own entry, keeps the others and hand edits, removes an all-default entry); the unreadable-file paragraph now says Settings shows a line naming the file and what Apply then does (index_rules.bad.json, bad-2), and that a misspelt field is still passed over silently, so `fff status` stays the check for hand edits.
- "Settings": 'Changes apply and save right away' now excepts a location's index rules, which wait for Apply.
- "Search locations": the row sentence names the arrow; Add Folder…, Reset and Rescan each say what happens to rules; the old 'no controls yet' paragraph is replaced by a table of the open part (the first line, Rules, the two switches with their index_rules.json names, Apply), a paragraph on Apply (nothing before it, why, what it writes, one folder scanned again, the row, the search on screen, a failed write), one on Return, Tab, Escape and dropped drafts, one on the X keeping the entry, and one on the unreadable-file line. It also says that `!` leaves out in the search field and brings back in a rule.
- "Files, folders, and environment variables": index_rules.json 'once a search location has index rules', and index_rules.bad.json.
README.md: the Limits line now ends 'set on its row in Settings' (was 'set in a file for now').
In-app: the Search Syntax footer sentence (see design, point 17). The manual has no copy of that sentence to keep in step.
CHANGELOG.md untouched; the entry is in the commit message as `Changelog (Added): ...`.
Manual sentences I wrote without running them myself: 'until the scan ends a search finds nothing in that folder' (taken from the engine notes), and everything about Linux, Windows and --term.

## For the owner

- To try it (I never ran the app): open Settings, click the arrow after the X on your home folder's row, type !Library/Preferences in the field, press Apply. The row should count a new scan and a search for a preferences file should find it. That writes index_rules.json in your real settings folder for the first time; I did not create it and read nothing there.
- Decide: where the arrow sits (after the X now, because of an existing test's Tab order) and whether it should carry a word such as 'Rules'.
- Decide: what Apply does when index_rules.json can't be read. Now: keeps it as index_rules.bad.json, writes a new file from the rules in use plus the ones applied, and says so before and after. Alternative: refuse until the file is fixed.
- Decide: whether a draft that is not applied should be kept or asked about when the rules or Settings are closed. Now it is dropped silently.
- Decide: whether Settings opening should reread index_rules.json (it now does, which also applies waiting hand edits), and whether Apply should take the whole file or only its own location's entry into the engine.
- Decide: the wording. Every string is in src/finder/root_rules.rs (the two git lines in without_rules, the hint, the two switch labels and explanations, the state line, the unreadable-file line) and is quoted in full in `design`.
- The order of the open part differs from the brief's list: the git line comes first, then field, switches, Apply.
- Left alone and still inexact: the Index Entire Disk tooltip says 'Search everything'.
- Reset and Index Entire Disk do not touch index_rules.json. After Reset a home folder that had rules still has them; the manual says so.
- Added without being asked: the id ("root-status", ix) on each row's status text, pub Engine::in_repository, pub Finder::open_index_rules for tests, and the reread of the rules file when Settings opens.

## Not done

- The row saying 'indexing…' during the new scan has no test: a fixture scans in an instant. What is tested is that the status is polled after Apply (the row's count goes from '4 files' to '5 files'); the 'indexing…' text itself is the section's existing code path.
- Nothing compiled or run for Linux or Windows. By reading: the new code has no cfg attributes (only cfg!() expressions), nothing in src/win.rs, src/term/ or under cfg(windows) / cfg(not(macos)) uses what changed (grep found no use), set_aside_bad_file's one other caller discards the new return value with `?;`, and the two permission tests are unix-only. The tests use cmd("a") to select all in the field, as tests/basics.rs does.
- The multi-line field was not tried in --term (terminal mode shows Settings too). Clippy with --features term passes and the 24 term tests pass, which says nothing about typing or pasting several lines there.
- No picture was looked at and the app was never run, by instruction. Spacing, the chevron beside the X, the danger-coloured line and the 356 px panel are unseen by anyone.
- A rule that fff-search refuses (a NUL written into the file by hand) still gets no word in the window: the location is indexed without rules and the row shows nothing. Settings itself can no longer produce one.
- A misspelt field name in a hand-written file is still passed over silently; Settings shows the defaults for it.
- The Index Entire Disk tooltip ('Search everything; ...') is still inexact and I left it: it was not in the task.
- No Cmd+Return for Apply, no summary of a location's rules on its closed row, no way to set rules from Nushell or the socket.
- Windows smaller than 1100x700 (the minimum is 850x470) were not tried with the rules open; the dialog body scrolls, and the wheel over the field was shown to scroll it.
- The engine-side items the notes list as open are untouched: no search results from the old index while a location is restarted, the narrow saved-index race, Zig in CI.

## Doubts the builder left for the reviewer

- Discoverability: the only sign that rules exist is an unlabelled chevron after the X, with a tooltip. I did not add a word to the section's hint line because it is one full line already and a second line would move every control below it.
- The chevron sits after the X only to keep an existing test's Tab order. If the owner prefers it before the X or at the row's start, that test's 'Tab reaches the controls' assertion has to change with it.
- An unapplied draft is dropped without a word when the rules are closed, another row is opened, or Settings is closed and opened again. The state line says 'Changed, not applied yet', but nothing stops the loss.
- Moving an unreadable file aside on Apply: a person with many locations' rules behind one stray comma gets a new file holding only the rules the engine had in use (none, if the file was already broken at launch) plus the one applied. Their text is safe in index_rules.bad.json and they are told before and after, but disabling Apply until the file is fixed would be the more cautious rule.
- Apply gives the engine the whole file, so it can restart another location whose entry was edited by hand since the last read. The brief says 'that location's index and no other'; that holds unless such an edit is waiting. Likewise opening Settings now applies waiting hand edits.
- Leading spaces are trimmed from a rule line, which changes its meaning from what fff-search would do with it (a rule that does nothing becomes one that works). A file name that really starts with a space cannot be written as a rule in Settings.
- The first switch's explanation says the git: filters 'stop working'. The review found that git:clean then finds every file; the manual's Index rules section says so in full, the switch's line does not.
- The line about git says 'what .gitignore and .ignore files in it exclude' for a repository location. For the repository's top folder .git/info/exclude and the global excludes file count too; the line leaves that to the manual.
- With two windows, the other window's Settings rows do not recount when this window applies rules (only the applying browser polls), and a row already open there keeps comparing against the rules it opened with. Search results follow in every window.
- Two processes (a --pick chooser and the app) that apply rules at the same moment can overwrite each other's entry: read, change, write is not locked. settings.json has the same property.
- The opener's open state is not reported to tests or to assistive technology: the kit's Button snapshot gave selected = None either way, so the test checks the panel instead.
- The 'reachable at 110%' test passes for the layout as it is; I did not find a way to show it failing short of breaking Apply.
- One more test now needs `git` on the machine that runs the suite (index_rules_say_whether_their_location_is_in_a_git_repository); the engine pins already do.
- The follow-up after Apply is a detached task where the house pattern is a task field that a newer change replaces. I chose detach so a failed write is always reported; say if the field pattern is wanted.

## The review

Holds after review: **yes**.

**Shown to fail without the change.** Done on 70917aa with one temporary change per part, each run against the rules tests of tests/controls.rs and tests/settings_file.rs, then restored (git status clean after each).

1. Rule not applied on Apply (engine.set_index_rules taken out of Settings::set_index_rules): 5 controls tests failed, among them each_index_rules_switch_does_what_it_says_once_applied ('engine.index_rules().of(&fx.dir).index_hidden_and_ignored'), applying_one_locations_index_rules_leaves_the_other_location_alone, rules_applied_as_they_are_closed_still_reach_the_index, and the bigger-text test (left: no rules, right: the three applied).
2. File not written (the persist branch forced off): all three new settings_file tests failed: index_rules_applied_in_settings_are_written_to_their_file (file entry left at defaults), settings_says_when_the_index_rules_file_cant_be_read_and_apply_keeps_it (no index_rules.bad.json), index_rules_that_cant_be_written_are_not_applied (the engine got the rule although nothing could be written). The 8 controls tests passed, as they should with writing off.
3. Part open by default (show_settings opens the first location's rules): a_locations_index_rules_stay_closed_until_asked_for failed, and so did 7 tests that existed before (settings_dialog_controls, settings_nu_choice, settings_terminal_choice, settings_text_sizes, nushell_colors_and_editor, what_waited_for_a_nu_runs_with_the_one_chosen_in_settings, and two in tests/settings.rs). So closed by default is what keeps the old tests passing.
4. Return closing Settings from the field (the field swapped for the kit's one-line Input): return_in_the_rules_field_makes_a_new_line_and_tab_leaves_the_field failed at 'Return in the field isn't Done'.

My two new tests were also seen failing without their fix: a_change_keeps_what_the_file_holds_that_isnt_rules with the typed rewrite of the file put back, and index_rules_of_a_location_inside_another_say_whose_rules_count with the new line switched off (the line then read 'This folder is not in a git repository…').

**Found.**

- FAULT, fixed: Apply destroyed hand-written text without a word when the file could be read but held more than fffinder understands. The file was read into the typed rules and written back from them, so a top-level note, a misspelt field in another location's entry, and above all rules under a misspelt wrapper ("location" for "locations", which reads as 'no rules' with no warning line) were gone after the first Apply. Seen in a probe with writing on: {"note":…, "locations": {"/somewhere/else/": {"rules":["a"], "follow_ignore_file": false, "why": "x"}}} came back without note, follow_ignore_file and why.
- FAULT, fixed: a search location inside another one (home and ~/Projects both listed) has no index of its own, and its rules panel behaved as if it had: it showed the git line, took rules, Apply wrote them and went quiet, and nothing was ever scanned by them. The research had named this ('state that in Settings for a nested row'). The manual's Index rules section already said such an entry does nothing; the window did not.
- Not a fault, measured: with every part closed, 53 of the 54 elements the dialog reported at 60a4297's dialogs.rs have identical bounds at HEAD; only remove-root moved 28 px left (x 1020 to 992). Two elements are new on the row: ("root-rules", 0) and ("root-status", 0). `git diff 60a4297 HEAD -- tests` has 0 removed lines: no existing test body changed.
- Keyboard, run: Tab order is Done, close, remove-root, the arrow, then when open the field, first switch, second switch, Apply (only while enabled), then Applications and Add Folder…; Shift+Tab is the exact reverse. Return on a switch toggles it and leaves Settings open, Space too. Return on Apply applies and leaves Settings open; Escape there closes. Return or Space on the arrow opens and closes the rules. Cmd+A, Cmd+V of nine mixed lines (CRLF, blank lines, leading and trailing spaces, an inner tab, non-ASCII, a comment), Cmd+Z and Cmd+Shift+Z all work in the field; a pasted 5,000-character line cost 19 ms and the field stayed 544 px wide; 40 lines keep the field at 8 rows.
- Observed, left as is: after Apply by keyboard the button is dimmed while it still has the keyboard, and a second Return then closes Settings (a dimmed button passes Return to the dialog, where it is Done). Nothing is lost, the rules were applied.
- Observed, left as is: rules written by hand with a space in front, an empty line or a NUL show 'Changed, not applied yet' with Apply enabled the moment their row opens, because the field's text is tidied before it is compared. Apply then writes the tidied lines, which turns a line with a space in front from one that does nothing into one that works.
- Observed, left as is: with more than 8 lines the wheel over the field scrolls the field, not the dialog (with fewer it scrolls the dialog, as the builder's test shows).
- Apply, run: twice with nothing changed starts no scan (a file made in between is not indexed); blank lines typed leave Apply dimmed; a second Apply clicked before the first ran is ignored and the state line then says 'Changed, not applied yet'; Apply then the location removed leaves the entry with the engine, no index, no notification, no crash; a second tab's Settings shows the rules the first tab applied; with writing off Apply reaches the engine and no index_rules.json appears.
- The file, run with writing on in the harness's temp settings folder: a location whose path has a space, a double quote, a backslash, single quotes and non-ASCII letters round-trips; Apply makes the settings folder and the file when the folder is gone; a byte order mark, an empty file and a folder named index_rules.json all show the line and are kept as index_rules.bad.json with one notification; '[]' reads as no rules and is replaced without a word (it holds nothing); a file corrected by hand while the line shows is read by Apply, no file is set aside and the line goes; removing an unreadable file and reopening Settings clears the line.
- Threads, by reading: the file is read and written only in background_spawn inside Settings::reread_index_rules and Settings::set_index_rules; Engine::in_repository runs in the background; engine.set_index_rules runs in the background. New on the window's thread: one engine.index_rules() when a row opens, which takes the engine's rules lock. That lock has two sites (engine.rs 1079 and 1111) and neither holds it across I/O or an index lock.
- Wording against opening.md: no sentence in the panel, the manual or the Search Syntax footer says a rule brings back a dot file (the hint and the manual both send that to the switch), none promises another letter case or a parent's name working, and the repository line says 'files in it', which is right for a location below a repository's top (the .gitignore above is not applied). 'The git: filters stop working' is short for what the manual says in full (git:clean then finds every file).
- Small, left: if an unreadable file is moved aside and the write that follows fails (disk full), the notification says only that the rules could not be written and the red line stays until the next reread, although the file is now index_rules.bad.json. The text is safe.
- Small, left: a hand edit that Settings applies when it opens restarts an index without a status poll, so the row's count is stale until the next poll (the new-tab reread of 60a4297 has the same property).
- Small, left: the two tests that make a folder unwritable (mode 0500) fail when the suite runs as root, as the existing a_change_that_could_not_be_written_is_written_with_the_next does.
- Terminal mode and other systems, by reading only: nothing in src/term/, src/win.rs, or under cfg(windows) / cfg(not(macos)) uses what changed; the new code has cfg!() expressions only; --term delivers Return and Tab as the same key names and a paste as inserted text, so the field should behave the same there. Clippy with --features term is clean.

**Repaired.**

- crates/fffinder-core/src/index_rules.rs: LocationRules::save_change_to now edits the file as JSON instead of rewriting it from the typed rules. Only the location's own entry changes; everything else is written back as read, in the file's order: other entries, unknown fields, a misspelt wrapper, a note. The entry keeps its place and the spelling of its path (a slash at the end stays); a second entry for the same folder is dropped; all-default rules take the entry out. A file whose rules can't be read is still moved aside and the new one starts from the rules in use. New private helpers read_text, rules_in, read_whole, whole, set_entry. It relies on the workspace's serde_json 'preserve_order' feature, which Cargo.toml already asks for; the doc comment says so.
- New core test a_change_keeps_what_the_file_holds_that_isnt_rules: compares the whole file text before and after, so one assertion shows the entry changed in place and nothing else did; then that default rules remove only the entry; then that a '[]' file is replaced.
- src/finder/root_rules.rs: for a location inside another, the first line of the open rules now reads 'This folder is inside <outer>, which is a search location too. That folder’s index holds this one’s files, by that folder’s rules. Rules set here do nothing until this folder is indexed by itself.' It goes by the index status rows, not by the list of locations, so an outer folder that is missing on disk does not trigger it. The controls stay usable, since the entry counts once the folder is indexed by itself.
- New window test index_rules_of_a_location_inside_another_say_whose_rules_count (tests/controls.rs, beside the two-location test): the inner row has no file count and its line names the outer folder; a rule applied on it brings nothing back; the same rule on the outer row does; with the outer location removed the inner one is indexed by the rule it was given and its line is the git line again.
- docs/manual.md: the Apply paragraph of 'Index rules' now says the rest of the file is written back as it was, also what fffinder doesn't read, and that the entry keeps its place and spelling; the 'first line' row of the Settings table has the inside-another case.
- Commit message: a paragraph for the location inside another, the Apply paragraph rewritten for what stays in the file, one clause added to the Changelog paragraph. Three checkpoint fixups were squashed into the one commit with `git rebase --autosquash 60a4297`; 60a4297 and below untouched.

**The final checks, by the reviewer.** On the final commit e46ec3c, tree clean:
- cargo fmt --all --check: exit 0
- cargo clippy --workspace --all-targets -- -D warnings: exit 0
- the same with --features term: exit 0
- FFFINDER_BIN=/usr/bin/false cargo test --workspace --no-fail-fast: three runs in a row, each exit 0 with 956 passed, 0 failed (954 of the builder plus my 2)
- cargo test --lib --features term -- term:: : 24 passed, 0 failed
- The 9 rules tests of tests/controls.rs and the 4 of tests/settings_file.rs run 20 times: 0 failed runs.

**For the owner, from the review.**

- The review changed two things beyond the builder's design, both easy to cut. (1) Apply now edits index_rules.json in place and keeps everything it doesn't understand; a newly written entry goes at the end of the file, not in path order. (2) A location inside another one gets its own first line in the rules panel. Say if you would sooner have such a row's controls dimmed, or no arrow on it at all.
- Decide, unchanged from the builder: where the arrow sits (after the X, because an existing test fixes the Tab order; the X moved 28 px left) and whether it should carry a word; what Apply does with an unreadable file (now: kept as index_rules.bad.json, new file from the rules in use, said before and after); whether an unapplied draft may be dropped silently when the rules or Settings close; whether opening Settings should reread the file, which also applies waiting hand edits.
- Decide: rules written by hand with a space in front, an empty line or a NUL show 'Changed, not applied yet' as soon as their row opens, and Apply writes the tidied lines. I left it: it nudges toward a file that works, but it reads as if you had changed something.
- Know: after Apply by keyboard, a second Return closes Settings, because the dimmed button passes Return on to Done.
- Know: Reset and Index Entire Disk were not clicked in any probe of mine, on purpose: in a test they would have pointed an index at your home folder or at /. That they leave the rules file alone is by reading the code (they only call set_search_roots).
- Every string of the panel is in src/finder/root_rules.rs (without_rules, inside_another, the hint, the two switch explanations, the state line, the unreadable-file line). Nobody has seen the panel as pixels: no screenshot was taken and the app was never run, by instruction.
- Still open from the builder's list and not touched: the Index Entire Disk tooltip ('Search everything'), no Cmd+Return for Apply, no summary of a location's rules on its closed row, the second window's open row not following an Apply made elsewhere, and the notes folder's engine.md still listing the Settings rows and the footer as open.

**What the review did not reach.**

- Linux and Windows: nothing compiled or run. Read only, as listed under found.
- Terminal mode: the multi-line field was not typed into under --term. Clippy with the feature and the 24 term tests pass, which says nothing about typing there.
- Two windows on the same settings: only two tabs in one window were run. That a row open in another window keeps comparing against the rules it opened with is from reading.
- The row reading 'indexing…' during the scan Apply starts: a fixture scans too fast to catch it. Read only: the follow-up polls the status at once and the poll loops while any location scans.
- Typing while a real scan runs: only typing between the click on Apply and its follow-up was run.
- Reset and Index Entire Disk with rules present: not clicked (see for_the_owner).
- Text at 200% and windows below 850x470: at 850x470 with text at 100% and at 150% every control of the open rules was reached by the wheel and used; my probe did not finish the 200% case.
- Whether the wheel passes on to the dialog once a long rules field is at its end.
- The colour of the unreadable-file line, the spacing, the arrow beside the X: element bounds only, no picture.
- Two processes applying rules at the same moment (the read, change, write is not locked; settings.json has the same property).
