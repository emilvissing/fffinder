# Handover: where the work stands

Written on 30 Dec 2026 and last updated on 31 Dec at 00:10 UTC, so that the work can be picked up from another machine or
another session.

## The fork (emilvissing/fffinder)

| Branch | At | What it is |
| --- | --- | --- |
| `main` | `404db16` | Upstream's release 0.6.0. Synced with fdncred/fffinder on 30 Dec (a fast-forward of 17 commits). The tags `v0.5.2` and `v0.6.0` were not copied: pushing a version tag starts `release.yml` on the fork if Actions is on. |
| `search-ui-polish` | `9ee5c9d` | The 47 improvements with upstream's release 0.6.0 merged in. Two new commits: the merge (`a1a22ef`) and what its review found (`9ee5c9d`). Before the merge it was `5d53524`. It holds everything `main` has. |
| `exact-words` | `66c919b` | Three commits, all of them in `search-ui-polish`. Two are upstream by now (the Full Disk Access fix); the third, quoted words, is not. |
| `search-ui-polish-notes` | this branch | Notes, records, tools, the backlog (`later.md`). No code. |

## Done on 30 Dec: `main` merged into `search-ui-polish`

Asked for by the owner ("Merge main in"). A merge, not a rebase, pushed with plain pushes.

What conflicted: 13 files, 34 places. Upstream brought the Trash leaving the index at once, saved indexes,
fff-search 0.12.1, GPUI Kit 1.1 with renamed crates, a shortened README and two releases.

How it was made: one agent for the manifests and the engine crate, one for the documentation, one for the app, the
tests and the commit. Then three reviewers tried to break it, one for what the branch had, one for what upstream
brought and one for the two together, and a fourth agent reproduced each of their eleven findings: ten held, six
were fixed in the second commit, four are upstream's own and are the owner's to decide (below). The reports are in
`reports/`; `reports/review.md` has every finding and what was done with it.

What the final tree (`9ee5c9d`) passes, in the cloud container, with Rust 1.101:

- `cargo fmt --all --check`, and clippy with `-D warnings`, with and without `--features term`;
- 882 tests, and three more that fail there only because the container runs as root; the 885 names are in
  `tests-expected.txt`. That is every test of both sides and eleven new ones;
- the 24 tests of the `term` feature, and `nu-check` on every Nushell file;
- a type-check and lint for Windows (`x86_64-pc-windows-gnu`) and macOS (`aarch64-apple-darwin`), with and without
  `term`. Nothing was linked or run on either.

## For the owner to decide: what release 0.6.0 changed by accident

Each of these worked on the branch before the merge and works differently now because of upstream's 0.6.0, mostly
through GPUI Kit 1.1. Upstream's `main` has them too. They were left as upstream has them, since no commit of the
branch is about them.

1. **Settings: Return or Space right after opening it removes the first search location**, with its index and its
   saved index file; a second press removes the next. Before, Return closed Settings. Cause: a dialog of GPUI Kit
   1.1 opens with the keyboard on its first control, here the remove button. A fix is tried and tested (Done gets
   the keyboard): `for-the-owner/settings-return-and-open-folder.patch`, with its test beside it.
2. **The Full Disk Access dialog on a Mac: Return or Space presses Don't Ask Again**, which turns the check at
   startup off. Before, Return only closed it. Driven on Linux through the same function, not on a Mac.
3. **Delete Immediately and Empty Trash: Return and Space cancel.** Before, Return confirmed. Safer, but
   Shift+Delete then Return no longer deletes.
4. **A folder open in the list, moved to the Trash and put back within two seconds, comes back empty** until
   Refresh. The one-line fix is in the same patch.
5. **The item menu scrolls.** GPUI Kit 1.1 makes a menu of more than twenty entries scroll at half the window's
   height; the item menu has 22, so Rename to Move to Trash are below its edge. One line shows it whole:
   `.scrollable(true).max_h(window.viewport_size().height - ui(16.))` on the menu in `item_menu`
   (`src/finder/menus.rs`), as the Actions menu has.
6. **The Actions menu opens scrolled to its checked item** in a window too short for it.
7. **In the icon view the first Tab from the files goes to the size slider**; `.tab_stop(false)` on it puts that
   back.

Also from upstream, and not a fault: **globs match another way since fff-search 0.12.1.** `*` and `?` stop at a
`/`; a glob without a `/`, such as `*notes*`, is matched against the names of files alone, so it finds no folders
(`**/*notes*/` does); a glob with a `/` is matched from the top of the search location. The manual says so; no
changelog entry does, since 0.6.0's section is upstream's.

And: upstream's README says Rust 1.95, but the new `main` does not compile with 1.97 (`gpui-macros` 0.3.0 uses
`str::trim_prefix`); 1.100 and 1.101 work.

## To build and test on another machine

- Rust 1.100 or newer (1.101 was used), Nushell 0.116, and the platform's build tools. On Linux, CI's packages:
  `libfontconfig-dev libwayland-dev libxkbcommon-x11-dev libx11-xcb-dev libssl-dev libzstd-dev libvulkan1`
  (and `mesa-vulkan-drivers libegl1` for the screenshot example without a GPU).
- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo test --workspace --no-fail-fast`; then the same clippy with `--features term` and
  `cargo test --lib --features term -- term::`. `check.sh` on this branch runs the first three.
- Three tests fail in the cloud container only because it runs as root. They should pass anywhere else.
- Nothing of the branch has ever been run on macOS or Windows by this work; it was type-checked for both. The first
  run of the suite on a Mac may therefore show failures nobody has seen. `report/owner.json` on this branch has the
  list of things to try on a Mac from November; add to it the dialogs above.
- The tools on this branch hold paths of the cloud container (`/home/user/...`).

## Queued by the owner: index rules per search location

Write-up: `briefs/index-rules-per-location.json`, and in `later.md`. In short: a search for `".textClipping"` missed a
file in `~/Library/Preferences` because fff-search never indexes that folder (a fixed list in the library). The owner
wants a search to find every relevant file in the indexed locations, configurable per search location in Settings,
after the library's `extraIgnore`, `disableGit` and `disableIgnoreFiles`. Those options are in fff-search 0.12.1 but
need the library's other walker (`zlob`), which fffinder does not build with yet. The owner asked that the
fff-search documentation (https://docs.rs/fff-search/latest/fff_search/) be read as context by whoever does it.
Start it on a new branch off `search-ui-polish`.

## The owner's decisions on 30 Dec, in their words

- "sync my fork so I get all the latest commits that have been made in the https://github.com/fdncred/fffinder repo"
  and "merge my two branches": done and found unnecessary, see the table above.
- "Merge main in": the merge above. Later: "yes lets push the merge now and let the review's fixes follow as a
  second commit".
- On the follow-up: "I don't need the 'give a skipped folder a temporary index when you search it directly'
  functionality. The point is to make sure my search query finds see all relevant files located on the filesystem
  (based on my indexed folders ofc, i.e. like ~ or /Users/ etc)"; "could it be made dynamic so I can configure this
  when adding search locations in fffinder's settings view?"; "make sure to include the documentation on fff-search
  as context when undertaking this task".
- Still standing from November: no pull request to upstream unless asked.

## Starting a new session on another machine

On 31 Dec the owner chose to go on in a new Claude Code session on their Mac. Everything it needs is pushed: the
code is on `search-ui-polish`, and the notes, records and write-ups are on this branch. Nothing else is needed from
the cloud session.

In a clone of `emilvissing/fffinder` with a clean working tree:

    git fetch origin
    git checkout search-ui-polish && git pull
    git worktree add ../fffinder-notes search-ui-polish-notes

Then start Claude Code there and give it this:

> I'm continuing work on my fork of fffinder (emilvissing/fffinder) that a Claude Code cloud session did up to
> 30 Dec 2026. Read the handover first: `../fffinder-notes/merge-0.6.0/HANDOVER.md`. That folder is a checkout of the
> branch `search-ui-polish-notes`, which holds notes only: the rules the earlier work followed (`GUIDE.md`), a record
> of every change (`done/`), the backlog (`later.md`, `briefs/`) and the reports of the merge (`merge-0.6.0/reports/`).
>
> State: `search-ui-polish` (`9ee5c9d`) has my 47 search and UI improvements with upstream's release 0.6.0 merged in.
> It passed 882 tests on Linux and type-checks for macOS and Windows, but it has never been built or run on a Mac.
>
> Do this in order, and stop to ask me wherever the handover says a decision is mine:
> 1. Build `search-ui-polish` here and run the whole suite. The handover lists the commands; it needs Rust 1.100 or
>    newer and Nushell 0.116. Tell me what fails on macOS before you fix anything.
> 2. Ask me about the seven things release 0.6.0 changed by accident (the handover's section "For the owner to
>    decide"). A tested patch for two of them is in `merge-0.6.0/for-the-owner/`.
> 3. Then the queued follow-up: index rules per search location (`briefs/index-rules-per-location.json`). Read the
>    fff-search documentation first, as the write-up says: https://docs.rs/fff-search/latest/fff_search/ . Start it on
>    a new branch off `search-ui-polish`.
>
> Rules that still stand: no pull request and no issue on fdncred/fffinder unless I ask; plain pushes only, never a
> force-push; notes go on the notes branch, not into the code branch.

What a new session should know that the handover's other sections do not say:

- The earlier work was done by agents in pairs: one wrote a change with tests, a second assumed it was wrong, showed
  that the tests fail without it, fixed what it found and only then landed it. `GUIDE.md` has the rules (house style,
  the test requirement, the commit format with its `Changelog (...)` paragraph). Keep to them so the branch stays of
  one piece.
- A Mac is the first place this code runs outside a Linux container. Several tests return early on Linux (letter
  case, names stored with accents the macOS way, the Full Disk Access dialog) and will really run there for the first
  time. `report/owner.json` lists what the reviewers asked to be tried on a Mac in November.
- The tools on this branch (`check.sh`, `shot.sh`, `xcheck.sh`) were written for the cloud container. `check.sh` is
  three cargo commands and works anywhere; the others hold `/home/user/...` paths, and `xcheck.sh` is not needed on a
  Mac, which can build for macOS itself.

## The other way: carrying the cloud session over

Instead of a new session, the cloud session itself can be continued in a terminal with `claude --teleport` (or
"Open in > Terminal" on claude.ai/code). That brings the whole conversation along, which is very long by now; a new
session that reads this file starts lighter.
It carries the conversation and checks out what has been **pushed**; it needs a clean clone of this same repository
and the same account. It does not carry uncommitted work, files outside the repository, installed tools, or agents
that are still running. The session's own branch name (`exact-words-85vnvb`) is not where the work is: check out
`search-ui-polish`, and this branch for the notes.
