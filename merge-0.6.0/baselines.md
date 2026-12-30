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
