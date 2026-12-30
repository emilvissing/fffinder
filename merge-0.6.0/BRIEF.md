# Merging upstream's release 0.6.0 into search-ui-polish

Read this whole file before you do anything. It is the shared brief for every agent that works on this merge.
Your own message says which part is yours.

## What this is

fffinder is a Finder-style file browser written in Rust: a GPUI Kit window (`src/`) on top of a search engine
crate (`crates/fffinder-core`, which wraps the `fff-search` crate), with a Nushell module (`nu/fff.nu`), a control
server (`src/server`) and a terminal mode (feature `term`, `src/term`).

The owner keeps a fork. Its branch `search-ui-polish` holds 47 improvements to search and to the UI. Upstream
(`main`) has moved on since the branch was cut, and the owner asked for `main` to be merged into the branch. The
goal is ONE merge commit on the local branch `search-ui-polish` in which the work of both sides is whole and works
together: formatted, clippy-clean, and with every test of both sides passing. Nothing is pushed by you.

## The two sides

The merge base is `f5e8c16`. `/home/user/merge-notes/commits.txt` lists both sides' commits.

**Ours** (`HEAD`, `search-ui-polish`, `5d53524`): 50 commits. `66c919b` adds quoted exact words, case-folded
globs and an Allow typos switch. Then come 47 improvements, one commit each, and a commit that writes them into
CHANGELOG.md. Every improvement was written by one agent and then attacked, fixed and landed by another, and has a
record: `/home/user/polish-tools/done/<id>.json` (what changed for a user, what was left out, its tests, what the
review fixed, doubts). `/home/user/merge-notes/records.txt` maps commits to record ids, and
`cd /home/user/polish-tools && ./show.py <id> 8000` prints a record readably. It was verified with gpui-kit 0.8.1,
fff-search 0.11.0 and Rust 1.97: 845 tests pass.

**Theirs** (`main`, `MERGE_HEAD`, `404db16`, release 0.6.0): 15 commits. In short:

- `9b3b536`, `1db94a1`: items moved to the Trash or deleted leave the list and the index at once
  (`Leaving::gone`, `Engine::forget`); Put Back, Undo and Redo bring them back into the index
  (`Engine::remember`); `forget` finds an item however its path is spelled. New tests in `tests/file_ops.rs`.
- `21f3322`: fff-search 0.11.0 to 0.12.1. No source change was needed upstream, but the library may behave
  differently (scores, typo matching, what it hands over).
- `3fcaae6`: indexes are saved on disk and restored at launch (`crates/fffinder-core/src/saved_index.rs`,
  `RootIndex::read`/`write`/`searchable`/`pending`, the setting `search.save_index` with its switch in Settings).
  "The search on screen now runs again when a better index is ready, instead of every 600 ms during a scan."
- `06fce3f`: gpui-kit 0.8.1 to 1.1.0 with GPUI's renamed crates, resvg 0.46 to 0.51, windows 0.62 to 0.101, hayro
  0.8 to 0.10. Its message: "GPUI now opens windows in a task, so open_window returns one. Requests on the control
  socket wait for the first window, and a second Quick Look press before its window is there still cancels it.
  GPUI's window trait returns the HWND of windows 0.62, so the term feature names that release for that one type.
  Menu headers are no longer menu items to assistive technology, which the sort menu test now expects."
- `4851ffa`: the README is shortened to what the manual doesn't cover.
- Releases 0.5.2 and 0.6.0 (CHANGELOG sections, version numbers), and follow-ups to the owner's own Full Disk
  Access fix, which both sides have.

`git show <commit>` has each commit's full message; upstream's messages explain their changes well. Read the ones
that touch your files.

## State of the working tree

`/home/user/fffinder` is on `search-ui-polish` with `git merge --no-commit --no-ff main` under way. Thirteen files
have conflict markers, in zdiff3 style (ours, then the common ancestor after `|||||||`, then theirs):

    CHANGELOG.md  Cargo.toml  README.md  docs/manual.md
    crates/fffinder-core/Cargo.toml  crates/fffinder-core/src/config.rs  crates/fffinder-core/src/engine.rs
    src/finder/dialogs.rs  src/finder/mod.rs  src/finder/quick_look.rs  src/finder/trash.rs  src/lib.rs
    tests/controls.rs

Seventeen more files were merged by git without a conflict (`git status --short` shows them as `M` or `A`). A
merge without a conflict can still be wrong in meaning: the code one side added may call or assume what the other
side changed. The whole result is yours to get right, not only the marked hunks.

Do NOT run `git merge --abort`, `git reset`, `git stash`, `git rebase` or `git checkout` of a branch. The commit at
the end must be a true merge with two parents, which it is as long as `.git/MERGE_HEAD` is there when it is made.

## Rules for a resolution

1. **Both sides survive.** For each hunk read ours, the ancestor and theirs, and then the whole function on each
   side (`git show HEAD:<file>`, `git show main:<file>`, `git diff f5e8c16 main -- <file>` for what upstream did,
   `git diff f5e8c16 HEAD -- <file>` for what ours did, `git log -L` or `git blame` to find the commit and its
   reason). Do not pick a side. Write the code that does what both commits were for.
2. **Where they cannot both hold**, upstream's released behaviour stands for what upstream's commit is about, ours
   for what our commit is about, and you say so in your report under judgment calls. This should be rare.
3. **Dependencies are upstream's.** gpui-kit 1.1.0, fff-search 0.12.1, hayro 0.10, resvg 0.51, windows 0.101 and
   the renamed GPUI crates stay exactly as on `main`. Ours adds two things that must stay: seven formats of the
   `image` crate (`bmp`, `gif`, `ico`, `jpeg`, `png`, `tiff`, `webp`; commit `1acaff3`) and `icu_normalizer` in
   `crates/fffinder-core` (commit `362de8f`). Cargo.lock starts from main's (`git checkout main -- Cargo.lock`)
   and gets only what those two additions need, by a plain `cargo metadata` or `cargo build`, never by
   `cargo update`. Check that no second copy of a crate is added for our sake.
4. **Port, don't rewrite.** Code that ours added was written against the old libraries. See how upstream ported
   its own code (`git show 06fce3f -- src tests examples`) and port ours the same way. Change no behaviour that
   the merge doesn't force.
5. **Tests are the contract.** Every test of both sides stays and passes. Never delete a test, mark it
   `#[ignore]`, or loosen an assertion to get it to pass. A test's expectation may change only where a change on
   the other side truly changes what is right (upstream's own example: menu headers are no longer menu items to
   assistive technology), and then the test keeps its point. List every such change in your report with the
   commit that justifies it. When a test of ours fails because a library now behaves differently, find out what
   exactly changed (both versions' sources are in `~/.cargo/registry/src/*/`: `fff-search-0.11.0` and
   `fff-search-0.12.1`, `gpui-kit-0.8.1` and `gpui-kit-1.1.0`, `gpui-component-0.8.1` and `gpui-component-1.1.0`,
   `gpui-pre-0.3.10` and `gpui-0.3.0`), then first try to keep the behaviour our record, the manual and the
   changelog promise by adapting our code. Change the expectation, and the documentation with it, only when the
   library leaves no other way, and report it.
6. **Documentation.** CHANGELOG.md: every released section (`[0.6.0]`, `[0.5.2]`, `[0.5.1]` and older) is exactly
   as on `main`. Ours' entries stay under `[Unreleased]`, in the order they have, under Added, Changed and Fixed.
   README.md: main's shortened README is the base; an addition of ours goes back in only where main's README still
   has the passage it belongs to, and whatever of ours no longer has a place there must be in docs/manual.md
   (check that it is). docs/manual.md and docs/protocol.md keep both sides' text. Where a sentence of ours has
   become untrue because of what upstream did, correct it minimally and list it in your report.
7. **House style** for code, comments and prose is in `/home/user/polish-tools/GUIDE.md`. Read its parts on code,
   comments, documentation and tests. Comments say what the code does and why, in plain sentences; nothing about
   this merge belongs in a code comment.

## Where the two sides meet

These are the places where both sides changed the same mechanism. Think each one through, read both sides' code,
and say in your report what you decided. They are the likeliest home of a fault that compiles and passes.

1. **Which index a search reads.** Upstream's `RootIndex` holds a saved index beside the live one: `read()` and
   `write()` give the saved one while the first scan runs, `searchable()` and `pending()` say what there is to
   search and what is still to come, and upstream changed its own search code from `picker.read()` to `read()`
   (see `git diff f5e8c16 main -- crates/fffinder-core/src/engine.rs`). Ours rewrote and added much search code
   against the old `picker.read()`: `search`, `search_root`, the spellings of a search for accented names,
   `root_spelling` and `index_spelling`, `changes_for`, the app names, `list`, `grep_cancellable`, `prepare`,
   temporary indexes for folders outside the search locations. Every place where the merged engine reads or
   writes an index must follow upstream's rule, whoever wrote the line. Go through all of them.
2. **Indexing, and when a search runs again.** Upstream reruns the search on screen when a better index is ready
   (`Engine::pending`, counted before the search) in place of a rerun every 600 ms. Ours changed the same code in
   `start_search` and around it: answers that are shown or not (`Stale::shows_in`), quiet reruns and their pacing
   (`results_behind`, `Behind`), the message and the placeholders while a search has no answer yet
   ("Indexing…", `search_waiting`), a Return or Down Arrow that waits for the results (`enter_results`), the
   content search's cancellation (`AbortOnDrop`, `grep_cancellable`). Both must hold: a saved index answers at
   once and the search runs again when the scan ends, and none of ours' behaviours is lost.
3. **Watching.** Upstream counts live `Watch` subscriptions on a root (`watches`, `is_watched`) and leaves an
   index that has a watcher to it in `remember`. Ours subscribes the engine itself to every index's watcher
   (`RootIndex::follow`, `Changes`, `ChangeLog`, `changes_for`, `only_written_since`) so that search results and
   Recents follow files that come and go. Decide what `forget` and `remember` mean for ours' change counts, and
   what ours' subscription means for `is_watched`.
4. **The Trash.** Upstream drops trashed and deleted rows at once and forgets them in the index. Ours changed what
   is selected after Move to Trash (also in the column view), how rows are kept when a place is left
   (`left_behind`), what the status bar counts (`listed_len`), and how a filter's answer maps to rows.
5. **Quick Look's window and start-up.** Windows open in a task now. Ours has its own changes where Quick Look
   opens and closes (`forget_presses`, which window a key acts in, previews read again), and where the app starts
   or takes a request (`--here`, `in_folder`, `search_here`, which must narrow the search of the window that has
   just opened).
6. **Settings.** Upstream added the "Save indexes on disk" switch and `search.save_index`. Ours added the
   Allow typos switch, the Nushell rows (Choose…, Find Automatically, Look Again) and other rows.
7. **The test harness and the examples.** `tests/common/mod.rs` and `examples/screenshot.rs` changed on both sides.
8. **fff-search 0.12.1 against what ours assumes about 0.11.0.** Ours leans on details of the library: scores that
   go by the characters of the search (`score_scale`), which hits it hands over and how many, its typo matching,
   its globs, `get_dirs()`. Our tests pin most of these. A failing one is a question about the library first.
9. **GPUI Kit 1.1 against what ours assumes about 0.8.1.** Ours leans on when the kit gives the keyboard back
   after a dialog, on how menus take arrow keys and clicks, on context menus, tooltips and scroll handles. Our UI
   tests pin most of these.

## Tools and environment

- Rust: `/home/user/fffinder` uses Rust 1.101.0 (a rustup directory override, so plain `cargo` there is right).
  The new `main` does not compile with the container's default 1.97.
- Four CPUs, shared with other agents and with two baseline runs that may still be going. Run cargo with `-j2`
  (or `CARGO_BUILD_JOBS=2`). Never start two cargo runs of your own at once.
- Nushell 0.116.1 is at `/usr/local/bin/nu`.
- `/home/user/polish-tools/check.sh`, run from `/home/user/fffinder`: `cargo fmt --all --check`, clippy with
  `-D warnings`, and every test. It ends with `CHECK OK` or with what failed, and writes its logs to
  `target/polish-check/`. It knows three tests that fail here only because the container runs as root
  (`a_folder_that_cant_be_read_shows_a_lock`, `a_change_that_could_not_be_written_is_written_with_the_next`,
  `config::tests::a_bad_file_that_cant_be_moved_aside_is_not_replaced`). If a test of upstream's fails for the same
  reason, say so; `/home/user/merge-notes/baselines.md` will list what fails on each parent in this container,
  once the baseline runs have finished.
- CI also runs `cargo clippy --workspace --all-targets --features term -- -D warnings` and
  `cargo test --lib --features term -- term::`.
- Two reference checkouts, read-only for you. `/home/user/base-polish` is ours as it was (`5d53524`, Rust 1.97,
  the old libraries, built with its own target directory): run a test there to see how it behaves on ours alone.
  `/home/user/base-main` is `main` as it is: run a test there with
  `CARGO_TARGET_DIR=/home/user/fffinder/target cargo test -j2 ...` to see how it behaves on theirs alone.
- UI tests are headless and use a fake clock. `tests/common/mod.rs` is the harness.
- Scratch files go in a folder of your own under `/home/user/merge-notes/scratch/`, never in the repository.

## What not to touch

Nothing is pushed, no branch is made, moved or deleted, and no other worktree is edited
(`/home/user/base-polish`, `/home/user/base-main`, `/home/user/polish-tools`). Do not edit files that are another
agent's part while that agent may be working; your message says which those are.
