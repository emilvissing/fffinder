# Handover: where the work stands

Written on 30 Dec 2026 and last updated at 21:40 UTC, so that the work can be picked up from another machine or another session.
It is updated as the merge goes on; the time above says how old it is.

## The fork (emilvissing/fffinder)

| Branch | At | What it is |
| --- | --- | --- |
| `main` | `404db16` | Upstream's release 0.6.0. Synced with fdncred/fffinder on 30 Dec (a fast-forward of 17 commits). The tags `v0.5.2` and `v0.6.0` were not copied: pushing a version tag starts `release.yml` on the fork if Actions is on. |
| `search-ui-polish` | `5d53524` | The 47 improvements and their changelog, as finished on 20 Nov. It stays here until the merge below is verified and pushed. |
| `exact-words` | `66c919b` | Three commits, all of them in `search-ui-polish`. Two are upstream by now (the Full Disk Access fix); the third, quoted words, is not. |
| `search-ui-polish-notes` | this branch | Notes, records, tools, the backlog (`later.md`). No code. |

## In progress: merging `main` into `search-ui-polish`

Asked for by the owner on 30 Dec ("Merge main in"). A merge, not a rebase; it is pushed with a plain push once
the whole suite passes.

What conflicted: 13 files, 34 places. Upstream brought the Trash leaving the index at once, saved indexes,
fff-search 0.12.1, GPUI Kit 1.1 with renamed crates, a shortened README and two releases.

| Part | State |
| --- | --- |
| Manifests, `Cargo.lock`, `crates/fffinder-core` | Done. 215 tests in the crate, 214 pass and one fails only as root. Report: `reports/engine.md`. |
| `CHANGELOG.md`, `README.md`, `docs/` | Done. Report: `reports/docs.md`. |
| `src/`, `tests/`, `examples/`, the port to GPUI Kit 1.1, the merge commit | Done. The merge commit exists in the cloud container (`a1a22ef`, not pushed). On it: formatting and clippy clean, 878 tests pass and three fail only as root, the `term` feature's checks pass, the Nushell scripts check, and it type-checks for Windows and macOS. Report: `reports/app.md`. |
| Review of the merge by three independent readers, then fixes | Started at 21:35 UTC. |
| Final checks (the whole suite, the `term` feature, Nushell scripts, Windows and macOS compile check), push | Not started. |

Until the merge is pushed, it is only in the cloud container. `wip/merge-in-progress.patch` is a snapshot of it
against `search-ui-polish` (`5d53524`); its date is this file's commit. To put it into a clone:

    git checkout search-ui-polish            # at 5d53524
    git merge -s ours --no-commit main       # records main as the second parent and changes nothing
    git apply --index merge-0.6.0/wip/merge-in-progress.patch

The snapshot is the merge commit as it stood before review; `wip/merge-commit-message.txt` is its message. After
the three commands, `git commit -F merge-0.6.0/wip/merge-commit-message.txt` makes the same merge commit.
Once the merge is on `search-ui-polish`, the patch is removed and none of this is needed.

Read before working on it: `BRIEF.md` (the rules every agent followed, and the places where the two sides meet),
`baselines.md` (what each parent passes; the merged tree must run the 879 tests named in `tests-expected.txt`), and
the reports.

Things found on the way that the owner should know:

- **Rust.** Upstream's README says Rust 1.95. The new `main` does not compile with 1.97 (`gpui-macros` 0.3.0 uses
  `str::trim_prefix`); 1.100 and 1.101 work. CI uses the current stable.
- **Globs changed with fff-search 0.12.1**, for everyone on 0.6.0: `*` and `?` no longer cross a `/`; a glob without
  a `/` matches the names of files at any depth and matches no folder; a glob with a `/` is matched from the top of
  the search location. `reports/engine.md` has the measurements.
- **In the merged engine, `forget` and `remember` count as changes**, so that searches and Recents in other windows
  follow Move to Trash, Delete, Put Back and Undo. That goes a step beyond either parent; the engine report says why.
- **Upstream's `main` passes** the suite (445 tests) and the Windows and macOS compile check here, with Rust 1.101.
- **GPUI Kit 1.1 changes two things a user sees**, on upstream's 0.6.0 as well: a menu of more than twenty
  entries scrolls, at half the window's height at most, and the item menu (22 entries) is one, so Move to Trash and
  its neighbours are scrolled to; and a right click on a button no longer moves the keyboard to it. The app report
  names the one line that would show the item menu whole again, if the owner wants that on the branch.

## To build and test on another machine

- Rust 1.100 or newer (1.101 was used), Nushell 0.116, and the platform's build tools. On Linux, CI's packages:
  `libfontconfig-dev libwayland-dev libxkbcommon-x11-dev libx11-xcb-dev libssl-dev libzstd-dev libvulkan1`.
- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo test --workspace --no-fail-fast`; then the same clippy with `--features term` and
  `cargo test --lib --features term -- term::`. `check.sh` on this branch runs the first three.
- Three tests fail in the cloud container only because it runs as root. They should pass anywhere else.
- Nothing of either branch has ever been run on macOS or Windows by this work; it was compiled for both. The first
  run of the suite on a Mac may therefore show failures nobody has seen. `report/owner.json` on this branch has the
  list of things to try on a Mac.
- The tools on this branch hold paths of the cloud container (`/home/user/...`).

## Queued by the owner: index rules per search location

Write-up: `briefs/index-rules-per-location.json`, and in `later.md`. In short: a search for `".textClipping"` missed a
file in `~/Library/Preferences` because fff-search never indexes that folder (a fixed list in the library). The owner
wants a search to find every relevant file in the indexed locations, configurable per search location in Settings,
after the library's `extraIgnore`, `disableGit` and `disableIgnoreFiles`. Those options are in fff-search 0.12.1 but
need the library's other walker (`zlob`), which fffinder does not build with yet. The owner asked that the
fff-search documentation (https://docs.rs/fff-search/latest/fff_search/) be read as context by whoever does it.
To be taken up after the merge.

## The owner's decisions on 30 Dec, in their words

- "sync my fork so I get all the latest commits that have been made in the https://github.com/fdncred/fffinder repo"
  and "merge my two branches": done and found unnecessary, see the table above.
- "Merge main in": the merge above.
- On the follow-up: "I don't need the 'give a skipped folder a temporary index when you search it directly'
  functionality. The point is to make sure my search query finds see all relevant files located on the filesystem
  (based on my indexed folders ofc, i.e. like ~ or /Users/ etc)"; "could it be made dynamic so I can configure this
  when adding search locations in fffinder's settings view?"; "make sure to include the documentation on fff-search
  as context when undertaking this task".
- Still standing from November: no pull request to upstream unless asked.

## Continuing on another machine

A cloud session can be continued in a terminal with `claude --teleport` (or "Open in > Terminal" on claude.ai/code).
It carries the conversation and checks out what has been **pushed**; it needs a clean clone of this same repository
and the same account. It does not carry uncommitted work, files outside the repository, installed tools, or agents
that are still running. The session's own branch name (`exact-words-85vnvb`) is not where the work is: check out
`search-ui-polish` after the merge has been pushed, and this branch for the notes.
