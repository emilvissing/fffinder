# Baselines in this container (30 Dec)

## Ours as it was: search-ui-polish at 5d53524, Rust 1.97.0, in /home/user/base-polish
`check.sh`: CHECK OK. 845 tests pass in 16 test binaries; formatting and clippy clean.
Three tests fail, as they always have here, because the container runs as root and is never refused a file:
`a_change_that_could_not_be_written_is_written_with_the_next`, `a_folder_that_cant_be_read_shows_a_lock`,
`config::tests::a_bad_file_that_cant_be_moved_aside_is_not_replaced`.
Full log: /home/user/base-polish/target/polish-check/test.log

## Theirs: main at 404db16, Rust 1.101.0, in /home/user/base-main
`check.sh`: CHECK OK. 445 tests pass in 16 test binaries; formatting and clippy clean (clippy of Rust 1.101).
The same three tests fail for the same reason (root), and no other.
Full log: /home/user/base-main/target/polish-check/test.log

## What the merged tree must have
Ours has 848 tests by name (845 pass, 3 fail as root). Main has 448 (445 and the same 3). 26 of main's are not in
ours: they are upstream's new tests since the merge base, listed in `/home/user/merge-notes/tests-upstream-new.txt`.
No name of ours is missing from the union, so the merged tree must run **874 tests by name: 871 passing and the
three that fail as root**. `/home/user/merge-notes/tests-expected.txt` has all 874 names, one a line. To compare
after a run of check.sh in /home/user/fffinder:

    grep -E "^test .* \.\.\. (ok|FAILED|ignored)$" target/polish-check/test.log | awk '{print $2}' | sort -u \
      | comm -3 - /home/user/merge-notes/tests-expected.txt

prints nothing when the names are exactly those. A name that is missing is a test that was lost; a new name is a
test that was added or renamed, and has to be accounted for.

## After the engine agent (30 Dec, 19:50 UTC)
The engine agent added five tests to the core crate, so the list in tests-expected.txt now has **879 names: 876
passing and the three that fail as root**. A test added later must be added to that file by whoever adds it, and
named in their report.

## After the app agent (30 Dec)
The app agent added two tests to tests/finder.rs, `a_folder_trashed_among_the_results_doesnt_hold_the_search_back` and
`results_in_a_folder_outside_the_search_locations_follow_its_files`, so the list in tests-expected.txt now has
**881 names: 878 passing and the three that fail as root**.

## After the review's fixes (30 Dec)
The agent that settled the three reviewers' findings added four tests and renamed one, so the list in
tests-expected.txt now has **885 names: 882 passing and the three that fail as root**.
Added: `the_icon_size_slider_leaves_the_keyboard_where_it_was` and
`the_keys_work_on_when_a_button_goes_with_the_keyboard_on_it` (tests/controls.rs),
`a_folder_trashed_in_one_window_doesnt_hold_anothers_search_back` (tests/finder.rs), and
`engine::tests::a_folder_that_left_or_came_back_is_told_apart_from_a_rescan` (the core crate).
Renamed, with its body as the app agent left it: `a_button_under_no_results_that_goes_by_itself_leaves_the_files_the_keyboard`
is now `a_button_under_no_results_that_goes_by_itself_leaves_the_keyboard_where_it_was`, which is what it shows since
gpui-kit 1.1 (no mouse button puts the keyboard on that button any more).
