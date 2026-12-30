export const meta = {
  name: 'fffinder-merge-review',
  description: 'Adversarial review of the merge of upstream 0.6.0 into search-ui-polish: three reviewers try to break it, each from one side, then one agent reproduces every finding and fixes the ones that hold',
  phases: [
    { title: 'Review', detail: 'three reviewers, each in its own worktree: what our branch had, what upstream brought, and the two together' },
    { title: 'Verify and fix', detail: 'one agent reproduces each finding, refutes or confirms it, and fixes what holds in the merge commit' },
  ],
}

const M = args.commit
const NOTES = '/home/user/merge-notes'

const FIND_SCHEMA = {
  type: 'object',
  properties: {
    findings: {
      type: 'array',
      items: {
        type: 'object',
        properties: {
          id: { type: 'string', description: 'a short kebab-case name' },
          title: { type: 'string' },
          kind: { type: 'string', enum: ['ours-lost', 'theirs-lost', 'interplay', 'test-weakened', 'test-cannot-fail', 'docs-untrue', 'platform', 'manifests', 'other'] },
          scenario: { type: 'string', description: 'exact steps or inputs, what happens in the merged tree, what should happen, and which parent did it right' },
          evidence: { type: 'string', description: 'what you ran and what it printed, or the lines (file:line at the merge commit) that prove it' },
          severity: { type: 'integer', description: '5: data loss, a crash, or a dead keyboard in a common flow; 3: visibly wrong behaviour in an ordinary flow; 1: wording or cosmetic' },
          confidence: { type: 'string', enum: ['high', 'medium', 'low'] },
          fix: { type: 'string', description: 'the smallest fix you would make' },
          test_idea: { type: 'string', description: 'a test that fails on the merge commit' },
        },
        required: ['id', 'title', 'kind', 'scenario', 'evidence', 'severity', 'confidence', 'fix', 'test_idea'],
      },
    },
    tried: { type: 'string', description: 'what you read, ran and probed, including what came out clean' },
    not_reached: { type: 'string', description: 'what you did not get to' },
  },
  required: ['findings', 'tried', 'not_reached'],
}

const FIX_SCHEMA = {
  type: 'object',
  properties: {
    status: { type: 'string', enum: ['green', 'tests-failing', 'blocked'], description: 'green: every confirmed finding is fixed or deliberately left with a reason, the merge commit is amended, and check.sh, the term checks and the names comparison pass on it' },
    commit: { type: 'string' },
    verdicts: { type: 'array', items: { type: 'object', properties: {
      id: { type: 'string' },
      verdict: { type: 'string', enum: ['confirmed', 'refuted', 'uncertain', 'duplicate'] },
      evidence: { type: 'string', description: 'how you reproduced it, or the lines and the run that show it does not happen' },
      action: { type: 'string', enum: ['fixed', 'left', 'nothing-to-do'] },
      what: { type: 'string', description: 'the fix and its test, or why it is left as it is' } },
      required: ['id', 'verdict', 'evidence', 'action', 'what'] } },
    tests_added: { type: 'array', items: { type: 'string' } },
    tests_changed: { type: 'array', items: { type: 'object', properties: {
      test: { type: 'string' }, change: { type: 'string' }, justified_by: { type: 'string' } }, required: ['test', 'change', 'justified_by'] } },
    checks: { type: 'object', properties: {
      fmt: { type: 'boolean' }, clippy: { type: 'boolean' }, clippy_term: { type: 'boolean' },
      tests_passed: { type: 'integer' }, term_tests_passed: { type: 'integer' }, names_match_expected: { type: 'boolean' }, nu_check: { type: 'boolean' } },
      required: ['fmt', 'clippy', 'clippy_term', 'tests_passed', 'term_tests_passed', 'names_match_expected', 'nu_check'] },
    for_the_owner: { type: 'array', items: { type: 'string' }, description: 'what the owner of the branch should be told: behaviour that differs from before the merge, decisions that are theirs' },
    summary: { type: 'string' },
  },
  required: ['status', 'commit', 'verdicts', 'tests_added', 'tests_changed', 'checks', 'for_the_owner', 'summary'],
}

const COMMON = `fffinder is a Finder-style file browser written in Rust: a GPUI Kit window (src/) on a search engine crate (crates/fffinder-core, which wraps fff-search). Its owner keeps a fork with a branch, search-ui-polish, of 47 improvements to search and to the UI. Upstream's main moved on (releases 0.5.2 and 0.6.0: the Trash leaving the index at once, saved indexes, fff-search 0.12.1, GPUI Kit 1.1), and it has now been merged into the branch.

The merge commit is ${M} on the local branch search-ui-polish in /home/user/fffinder. Its parents are 5d53524 (ours, the branch as it was) and 404db16 (theirs, main); the merge base is f5e8c16. It is NOT pushed. Three agents made it, one for the engine crate and the manifests, one for the documentation, one for the app, the tests and the commit. Read first:
- ${NOTES}/BRIEF.md: the rules the merge was made under (above all rule 5 on tests) and the list "Where the two sides meet".
- ${NOTES}/reports/engine.md, ${NOTES}/reports/docs.md, ${NOTES}/reports/app.md: what each agent decided, what it changed outside the conflict hunks, the tests it changed and added, its judgment calls and, at the end of each, its own doubts.
- \`git -C /home/user/fffinder log -1 --format=%B ${M}\`: the commit message, which states what was decided.
- ${NOTES}/baselines.md and ${NOTES}/tests-expected.txt: what each parent passes alone and the 881 test names the merged tree must run.
- Records of ours' 47 improvements: /home/user/polish-tools/done/<id>.json (${NOTES}/records.txt maps commits to ids; \`cd /home/user/polish-tools && ./show.py <id> 8000\` prints one). Upstream's reasons are in its commit messages (\`git show <commit>\`).

What is already known to pass on the merge commit: cargo fmt, clippy with -D warnings (also with --features term), 878 tests plus three that fail only because this container runs as root, the 24 tests of the term feature, the Nushell script checks, and a type-check and lint for Windows and macOS. Do not spend your time re-running the whole suite to see it pass.

YOUR JOB is to find what is wrong with this merge all the same. Assume it has a fault that the three agents and the tests missed: a merge is where code that compiles and passes can still have lost something, because each side's tests only know their own side. A finding is one of:
- something a parent did that the merged tree no longer does, or does differently, without a reason the rules allow;
- the two sides' features failing together in a way neither fails alone;
- a test of either side changed in a way rule 5 does not allow, or a test that can no longer fail;
- a sentence in the changelog, the manual, the README, the protocol or the merge commit's message that is not true of the merged tree;
- code for Windows or macOS (cfg-gated, src/win.rs, src/macos.rs, the term feature) merged wrongly, by reading;
- anything in the manifests or Cargo.lock that is not main's plus ours' two additions.
Style, naming and "could be cleaner" are not findings, and neither is anything both parents already did.

HOW TO WORK.
- You have a worktree of your own at the merge commit; your message names it. Edit, add temporary tests and run things there freely, and leave it as you found it at the end (\`git -C <it> status --short\` empty). Never edit /home/user/fffinder, /home/user/base-polish, /home/user/base-main or /home/user/polish-tools.
- Build and test in your worktree with \`CARGO_TARGET_DIR=/home/user/fffinder/target cargo test -j2 ...\`: that shared directory has every dependency compiled, so only the two workspace crates build for your path. Other reviewers share it, so cargo may say it is waiting for a lock on the build directory: wait, it passes. Four CPUs are shared by all of you: never run two cargo commands of your own at once, and prefer one test binary and a filter (\`--test finder some_name\`, \`-p fffinder-core --lib engine::tests::some_name\`) over whole suites.
- To see how either parent behaves, run the same test or probe there: /home/user/base-polish is ours as it was (its own target directory, Rust 1.97 by a directory override; it does not have upstream's code), /home/user/base-main is main (\`CARGO_TARGET_DIR=/home/user/fffinder/target\`). Read-only: put a probe there only as an untracked file you delete again.
- Prove things. The strongest evidence is a small test or probe that passes on the parent that did it right and fails on the merge commit. Second best is the exact lines. A hunch is worth nothing: another agent will try to reproduce every finding and will throw out what it cannot.
- Probes the three agents left, with notes on how to run them: ${NOTES}/scratch/core (a cross-version probe of 775 searches through both library versions), ${NOTES}/scratch/app/probes (saved index, a folder outside the search locations, another window), ${NOTES}/scratch/app/shots (pictures of the merged window). The real app can be run under Xvfb and asked through its control socket; examples/screenshot.rs renders the real window headless (see docs/manual.md and the app report).
- Scratch files of yours go in a folder of your own under ${NOTES}/scratch/, not in the repository.
- Nushell 0.116.1 is at /usr/local/bin/nu. Rust is 1.101.

Report through the structured output: each finding with exact steps, evidence, severity, the smallest fix and a test that would fail today; then what you tried, including what came out clean, and what you did not reach. Few findings, or none, is an honest answer only together with a full account of what you tried.`

const LENSES = [
  {
    key: 'ours',
    wt: '/home/user/review-ours',
    brief: `YOUR SIDE: everything search-ui-polish had. You speak for the branch's 47 improvements and its 426 tests of its own.

Where to look, in this order.
1. What happened to ours' code. \`git diff 5d53524 ${M}\` is, by definition, upstream's 15 commits plus whatever the merge changed in ours. Take it file by file for every file both sides touched (\`git diff --name-only f5e8c16 5d53524\` against \`git diff --name-only f5e8c16 404db16\`), and separate upstream's own hunks (\`git diff f5e8c16 404db16 -- <file>\`) from the rest. Every line of the rest is the merge's doing and needs a reason: a conflict resolved, a port to the new libraries, or one of the additions the reports name. Read those lines in their whole functions. The app report says ours' src compiled against GPUI Kit 1.1 with no port beyond the conflicts: check that this is so and not that something was dropped.
2. What happened to ours' tests. \`git diff 5d53524 ${M} -- tests crates/fffinder-core/src\` restricted to tests ours had: every assertion that changed, every test moved, and the harness (tests/common/mod.rs). The reports list the tests they changed; find any they did not list, and judge each listed change by rule 5. The harness now scrolls a long menu before it clicks an item: does that hide a real fault a user would hit (for example an item the user cannot reach, or a menu that opens scrolled wrongly), and can the changed tests on the buttons under "No Results" still fail if the app loses what they are about?
3. Behaviour of ours that upstream's changes run through. For each improvement whose code upstream's commits touch, read its record's behaviour_changes and check the ones at risk in the merged tree by test or probe. At least: live results and their pacing (live-search-results), Return waiting for results (search-enter-before-results), placeholders and "Indexing…" (search-skeleton-flash, empty-state-messages), results starting at the top and keeping their place (results-scroll-reset), rows of a place the window left (stale-rows-on-place-change), selection in the column view (column-pane-selection-by-path), what is selected after a rename (fix-rename-press-selection), a new folder under a filter or a collapsed group and what the status bar counts (new-item-in-hidden-row, collapsed-groups-empty-view), Quick Look and which window a key acts in (quick-look-window-mixup), previews read again (stale-previews-and-cancel), thumbnails (thumbnail-memory; upstream touched src/thumbnails.rs), tabs (tab-bar-overflow, tab-drop-and-close; upstream touched src/finder/tab_bar.rs), --here (query-scope-from-cli, fix-here-folder-spelling), Settings (choose-nu-path, the Allow typos row), the screenshot example (ours' first commit b300733).
4. GPUI Kit 1.1 where ours' tests do not reach. Ours fixed many keyboard and mouse faults by leaning on how kit 0.8.1 behaved: when the keyboard goes back after a dialog, how a popup menu takes arrow keys, when a context menu closes, tooltips, click counts, scroll handles. Diff the two kit versions in ~/.cargo/registry/src/*/ (gpui-component-0.8.1 against gpui-component-1.1.0, gpui-kit, and gpui-pre-0.3.10 against gpui-0.3.0) at the places ours' code and comments name, and probe what changed. The app agent found two differences (a button no longer takes the keyboard on a right click; menus of more than 20 entries scroll). Find a third.`,
  },
  {
    key: 'theirs',
    wt: '/home/user/review-theirs',
    brief: `YOUR SIDE: everything main brought. You speak for upstream's 15 commits and its tests, and for anyone who later merges or compares this branch with upstream.

Where to look, in this order.
1. What happened to upstream's code. \`git diff 404db16 ${M}\` is, by definition, ours' 50 commits plus whatever the merge changed in theirs. Go through upstream's commits one at a time (\`git log --reverse --no-merges f5e8c16..404db16\`; \`git show <commit>\`), and for every hunk check that the merged tree has it, or has it merged with ours in a way that still does what the commit's message says. Hunks that git merged without a conflict count: a clean merge can put a line in the wrong function or keep a line whose reason is gone. The engine report and the app report list what they changed in upstream's functions (forget, remember, drop_rows, items_changed, index_changed, select_paths, start_search's wait, open_window): judge each change from upstream's side. Would upstream's author recognise the behaviour of 0.6.0?
2. Upstream's tests: its 26 new ones (${NOTES}/tests-upstream-new.txt) and the ones it changed (\`git diff f5e8c16 404db16 -- tests crates\`) must be in the merged tree with their assertions as upstream wrote them. Diff them.
3. Upstream's features with ours' features switched on, which no test of upstream's does. The Trash: Move to Trash, Delete Immediately, Put Back, Undo and Redo, Empty Trash, with a Nushell filter on, with groups collapsed, in the column view, in search results sorted and unsorted, in Recents, in a second tab and a second window, with Watch folders for changes on and off, for a file, a folder, and the folder the window is in. Saved indexes: a launch with a saved index (searches and Recents at once, the search running again when the scan ends), a damaged saved file, the switch turned off deleting the files, a search location added or removed, a temporary index never saved; and ours' searches on a saved index (accents, near misses, a folder spelled another way, sorts). Quick Look: a second press before its window is there. The control socket: requests arriving before the first window is open, with and without "in_folder". The engine's and the app's probes are a start; go where they did not.
4. Manifests and Cargo.lock against main's. The released sections of CHANGELOG.md, byte for byte against main's. README.md against main's, hunk by hunk.
5. Platform code by reading: cfg(windows), cfg(target_os = "macos"), src/win.rs, src/macos.rs, src/term, the windows 0.101 change and the HWND of windows 0.62 for the term feature, and every place where ours' code calls an API that upstream ported in 06fce3f only for its own call sites. The type-check passed for both systems; look for what a type-check cannot see (a cfg branch that kept the old behaviour, a path spelled for one system only).`,
  },
  {
    key: 'together',
    wt: '/home/user/review-together',
    brief: `YOUR SIDE: the two together. You look at the code that is in neither parent, and at whether what is written about the merge is true.

Where to look, in this order.
1. The additions that neither parent has. The reports name them: in the engine, forget and remember counting in ours' change counts (RootIndex::follows, Changes::note_own, count_returned, a folder counted like a rescan); in the app, Behind's \`own\` and \`excused\` (the window's own trashing must not hold its search back), follow_once_watched (a search whose index does not report yet goes on asking, every 400 ms for up to half a minute), open_window_here and open_window_scoped, select_paths without selection_changed, items_changed reloading while rows are left behind. For each: is it right, is it needed, what does it cost, and what does it break? Go through the doubts the three agents wrote down themselves (the end of each report) one by one and either show the doubt is real with a probe or show it is not. In particular the tail of start_search (three ways on: wait and rerun, follow-up asks, nothing), races between the engine's counts and the window's looks, a rerun that is excused when it should count, the follow-up loop outliving its search, and what all of this costs a window that sits idle (does it keep waking, redrawing or taking locks?).
2. The search while an index is being built, end to end, with ours' rules: quiet reruns, pacing, placeholders, "Indexing…", Return that waits, a content search that is cancelled, a sort that chooses among every match, a filter on, a Smart Folder, Back and Forward into a search, with a saved index and without one, for a search location, a folder in one, and a folder outside them. The app agent's probes need a large tree and real time; find the cases they did not stage.
3. Globs. fff-search 0.12.1 changed what a glob matches (the engine report has the details). Ours builds and documents globs in several places: the kind filter with a typed extension, folder filters and the scope glob for a search of one folder, the Search Syntax dialog's examples (each can be clicked to run), the manual's and the README's tables, Smart Folders saved with a glob, \`fff find\` and \`fff files\` in nu/fff.nu. Find one that is now wrong or documented wrongly.
4. Is it true? The merge commit's message, sentence by sentence, against the code. The changelog's [Unreleased] entries against the merged behaviour, above all those about what upstream has since changed (the Trash, Rescan and watching, Recents, a search while the index is built, typos and globs, the keyboard and menus under GPUI Kit 1.1): the docs agent corrected four sentences and the app agent two; find the ones they missed. The manual's and the protocol's statements the docs report lists under for_the_app, each of which the app agent says it settled: check its evidence. A user-visible change that is in no changelog entry is a finding of its own when ours' entries now describe something that works differently.
5. The reports against the commit. Where a report says "unchanged", "byte for byte" or "no assertion changed", check it with a diff.`,
  },
]

const findPrompt = lens => `You are one of three reviewers of a merge. Each of you takes one side; yours is below.

${COMMON}

Your worktree: ${lens.wt} (detached at the merge commit).

${lens.brief}`

const fixPrompt = reviews => `You are the last agent on a merge: you take what three reviewers found and settle it.

${COMMON.replace('YOUR JOB is to find what is wrong with this merge all the same.', 'Three reviewers were asked to find what is wrong with this merge all the same; their findings are below. YOUR JOB is to settle each one. What follows describes what a finding is, as the reviewers were told:')}

That text was written for the reviewers. What differs for you:
- You work in /home/user/fffinder itself, on the merge commit, and you may edit it. The reviewers' worktrees (/home/user/review-ours, /home/user/review-theirs, /home/user/review-together) are finished with; leave them.
- Also read /home/user/polish-tools/GUIDE.md's parts on code, comments, tests and documentation: the house style binds your edits.

For EACH finding, in order of severity:
1. Reproduce it yourself, on the merge commit: run the reviewer's evidence or write the test they propose and see it fail. If you cannot make it happen, find out why (the reviewer was wrong, or the steps were imprecise) and say so: verdict refuted, with the lines or the run that show it. If two findings are the same fault, mark the second duplicate. Do not confirm out of politeness and do not refute what you have not tried.
2. If it holds, decide by the brief's rules whether it is to be fixed in this merge. Fix it when it is a fault of the merge: something a parent did that was lost, the two sides failing together, a test weakened, a sentence made untrue. Leave it, with the reason, when it is how upstream's release behaves and no commit of ours is about it (the owner is told instead), or when the fix would be a change of its own that the merge does not need.
3. A fix of behaviour comes with a test that fails without it (show that it fails), in the style of the tests around it. A fix of a sentence changes as little as possible. Add each new test's name to ${NOTES}/tests-expected.txt.
4. Fold every change into the merge commit with \`git commit --amend\` (it must keep its two parents: \`git log -1 --format=%P\` prints 5d53524... and 404db16...), and bring the commit message up to date where a fix changes what it says: the message must be true of the final tree, sentence by sentence. Never push, never make a branch.

When all findings are settled, on the final commit: \`/home/user/polish-tools/check.sh\` must end with CHECK OK, \`cargo clippy -j2 --workspace --all-targets --features term -- -D warnings\` must be clean, \`cargo test -j2 --lib --features term -- term::\` must pass, the Nushell checks must pass (\`nu -c "nu-check --debug --as-module ('nu/fff.nu' | path expand)"\`, the same for assets/actions.nu and scripts/common.nu, and \`nu-check --debug\` for the other scripts/*.nu), and the test names must equal ${NOTES}/tests-expected.txt (the comparison is in ${NOTES}/baselines.md). If you changed a documentation file, run ${NOTES}/scratch/docs/checkmd.py on the four documentation files as the docs report describes.

Under for_the_owner, list what the owner of the branch should hear in plain words: behaviour that is different after the merge than before it, whichever side it comes from, and decisions that are theirs to make (for example something upstream ships that they may want changed on their branch).

The findings, by reviewer, with what each reviewer tried and did not reach (use the latter to judge how much weight a clean side deserves):

${JSON.stringify(reviews, null, 1)}`

phase('Review')
const reviews = (await parallel(LENSES.map(lens => () =>
  agent(findPrompt(lens), { label: `review:${lens.key}`, phase: 'Review', schema: FIND_SCHEMA })
    .then(r => r ? { side: lens.key, findings: r.findings, tried: r.tried, not_reached: r.not_reached } : null)
))).filter(Boolean)
const total = reviews.reduce((n, r) => n + r.findings.length, 0)
log(`reviews in: ${reviews.map(r => `${r.side} ${r.findings.length}`).join(', ')} (${total} findings; ${LENSES.length - reviews.length} reviewers returned nothing)`)
phase('Verify and fix')
const fix = await agent(fixPrompt(reviews), { label: 'fix:merge', phase: 'Verify and fix', schema: FIX_SCHEMA })
log(fix ? `fix: ${fix.status}, commit ${fix.commit}, ${fix.verdicts.filter(v => v.verdict === 'confirmed').length} confirmed, ${fix.verdicts.filter(v => v.verdict === 'refuted').length} refuted` : 'fix: no result')
return { reviews, fix }
