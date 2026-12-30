export const meta = {
  name: 'fffinder-merge-app',
  description: 'Merge of upstream 0.6.0 into search-ui-polish, second half: resolve src/, tests/ and examples/, port our code to GPUI Kit 1.1, get every test of both sides passing, and make the merge commit',
  phases: [
    { title: 'App', detail: 'the six conflicted files, the port to the new libraries, format, lint, the whole suite, the merge commit' },
    { title: 'Carry on', detail: 'only if the first agent could not finish: a fresh agent continues from its report' },
  ],
}

const NOTES = '/home/user/merge-notes'

const APP_SCHEMA = {
  type: 'object',
  properties: {
    status: { type: 'string', enum: ['green', 'tests-failing', 'not-compiling', 'blocked'], description: 'green: the merge is committed, check.sh ends with CHECK OK on that commit, the term checks pass, and the test names equal tests-expected.txt' },
    commit: { type: 'string', description: 'the merge commit, or empty' },
    summary: { type: 'string' },
    resolutions: { type: 'array', items: { type: 'object', properties: {
      file: { type: 'string' }, where: { type: 'string' }, decision: { type: 'string', description: 'what both sides wanted and what the merged code does' } },
      required: ['file', 'where', 'decision'] } },
    ports: { type: 'array', description: 'what of ours had to change for the new libraries', items: { type: 'object', properties: {
      what: { type: 'string' }, where: { type: 'string' }, like_upstream: { type: 'string', description: 'the hunk of 06fce3f or other upstream commit it follows, or why there was none to follow' } },
      required: ['what', 'where', 'like_upstream'] } },
    meets: { type: 'array', description: 'one entry for each of the brief\'s meeting places that touches the app, and each question the engine and docs agents left for you', items: { type: 'object', properties: {
      topic: { type: 'string' }, decision: { type: 'string' }, evidence: { type: 'string', description: 'the test, probe or lines that show it' } },
      required: ['topic', 'decision', 'evidence'] } },
    tests_changed: { type: 'array', items: { type: 'object', properties: {
      test: { type: 'string' }, change: { type: 'string' }, justified_by: { type: 'string' } }, required: ['test', 'change', 'justified_by'] } },
    tests_added: { type: 'array', items: { type: 'string' } },
    tests_failing: { type: 'array', items: { type: 'object', properties: {
      name: { type: 'string' }, binary: { type: 'string' }, why_or_guess: { type: 'string' } }, required: ['name', 'binary', 'why_or_guess'] } },
    checks: { type: 'object', properties: {
      fmt: { type: 'boolean' }, clippy: { type: 'boolean' }, clippy_term: { type: 'boolean' },
      tests_passed: { type: 'integer' }, test_binaries: { type: 'integer' }, term_tests_passed: { type: 'integer' },
      names_match_expected: { type: 'boolean' }, nu_check: { type: 'boolean' },
      failed_as_root_only: { type: 'array', items: { type: 'string' } } },
      required: ['fmt', 'clippy', 'clippy_term', 'tests_passed', 'test_binaries', 'term_tests_passed', 'names_match_expected', 'nu_check', 'failed_as_root_only'] },
    changed_in_others_parts: { type: 'array', items: { type: 'string' }, description: 'what you changed in the engine crate, the manifests or the documentation after the other two agents, and why' },
    docs_settled: { type: 'array', items: { type: 'string' }, description: 'each of the docs agent\'s nine questions: what the merged app does, and what you changed in the text if anything' },
    judgment_calls: { type: 'array', items: { type: 'string' } },
    doubts: { type: 'array', items: { type: 'string' }, description: 'what a reviewer should attack first' },
    left_undone: { type: 'array', items: { type: 'string' } },
  },
  required: ['status', 'commit', 'summary', 'resolutions', 'ports', 'meets', 'tests_changed', 'tests_added', 'tests_failing', 'checks', 'changed_in_others_parts', 'docs_settled', 'judgment_calls', 'doubts', 'left_undone'],
}

const COMMIT_RULES = `The merge commit. Stage everything (\`git add -A\`; check \`git status\` first: nothing that is not part of the merge may be in the tree) and commit with \`git commit\` while .git/MERGE_HEAD is there, so that the commit has two parents (\`git log -1 --format=%P\` must print two hashes: 5d53524... and 404db16...). The message, in the house style (lower-case subject in the imperative, plain sentences, hard-wrapped at 72):

    merge upstream's release 0.6.0

    <one paragraph: what upstream brought>
    <one paragraph per area with a real decision: what both sides had done there and what the merged code does.
     The engine agent's and the docs agent's decisions belong here too; their reports have them>
    <what of ours changed because of the new libraries: the port, and every test whose expectation changed, with why>
    <what a user of the branch will notice that comes from upstream, such as what a glob matches now>

    Changelog: none (a merge: both sides' entries are in CHANGELOG.md).

    Co-Authored-By: Claude Fable 5.2 <noreply@anthropic.com>
    Claude-Session: https://claude.ai/code/session_01CT7TqKfmTYMKX3NEP3oJ5f

Make the commit as soon as the whole workspace compiles with no conflict marker left, even if tests still fail, so that no work can be lost; from then on fold every further change into it with \`git commit --amend\` (an amended merge commit keeps both parents; check it again at the end). Never push.`

const appPrompt = `You are the third and last of three agents merging upstream's release 0.6.0 into the branch search-ui-polish of fffinder. Read ${NOTES}/BRIEF.md first, whole: it has the goal, both sides, the rules and the environment. Then read, whole: ${NOTES}/reports/engine.md (the engine agent's report: above all its lists "for_the_app", "meets", "judgment_calls" and "doubts"), ${NOTES}/reports/docs.md (the docs agent's report: above all "for_the_app", nine questions it left for you) and ${NOTES}/baselines.md. Then /home/user/polish-tools/GUIDE.md's parts on code, comments, tests and documentation.

WHERE THINGS STAND. The other two agents are finished. The manifests, Cargo.lock and crates/fffinder-core are resolved and staged; the engine crate's 215 tests pass (one fails only as root). CHANGELOG.md, README.md and docs/ are resolved in the working tree and not staged. Six files still have conflict markers, and they are yours: src/finder/dialogs.rs, src/finder/mod.rs, src/finder/quick_look.rs, src/finder/trash.rs, src/lib.rs, tests/controls.rs. Git merged other files of src/, tests/ and examples/ without a conflict (\`git status --short\`), and ours has 426 tests of its own, most of them UI tests, written against GPUI Kit 0.8.1; none of that has been compiled against the new libraries yet.

YOUR PART: src/, tests/, examples/ and nu/, and then, because you are last, the whole tree. You may change the engine crate or the documentation where the app needs it, but do not undo a decision the other agents reported without a reason you can show; say every such change in your report.

What to do.

1. Resolve the six files by the brief's rule 1. The meeting places that are yours are the brief's items 2, 4, 5, 6, 7 and 9, the engine report's "for_the_app" items 2 to 12 and 14, and its first doubt. In particular:
   - src/finder/mod.rs, \`start_search\`: upstream counts \`engine.pending(scope)\` before the search and, after an answer that came while indexes were still to come, waits off the UI thread and searches again when a better index is ready. Ours has in the same function the quiet reruns with \`Stale\`, the pacing with \`results_behind\`, the \`hits\` map, the cancellable content search, \`searched_folder()\`, and around it \`search_waiting\`, the placeholders and "Indexing…", and \`enter_results\` for a Return that waits. Write the function that does all of it. Decide what the window shows while a saved index has answered and the scan still runs, and what a rerun that upstream's wait starts means for ours' quiet-rerun bookkeeping (it must not count as a miss, and it must not undo a selection or the scroll position: upstream's test a_selection_made_while_the_index_catches_up_holds and ours' tests on reruns pin both sides).
   - src/finder/mod.rs, the end of \`load_listing_unless\`: upstream folded the selection into \`select_paths\`; ours changed the rule for what is selected after a rename (4efa254) and calls \`select_row_in_columns\` and \`selection_changed\`. Keep ours' rule, and use upstream's helper only where it does the same.
   - src/finder/trash.rs: upstream's \`Leaving\`, dropping rows at once, \`forget\` and \`remember\` against ours' selection after Move to Trash (also in the column view, 7e8df53), \`left_behind\` (ddefe96), \`listed_len\` (e2e1672) and the filter's keep set.
   - src/finder/quick_look.rs and src/lib.rs: windows open in a task now. Ours' \`forget_presses\`, and \`search_here\` after \`open_window\` for \`--here\` and \`in_folder\`, must still happen, for the window that has just opened, and before its first search has answered as ours' comment says.
   - src/finder/dialogs.rs: both switches, "save-index" before "typos" (the manual and config.rs have that order).
   - tests/controls.rs: both sides' tests whole.
2. Port ours' code to the new libraries. Study \`git show 06fce3f -- src tests examples\` first and follow it. examples/screenshot.rs and tests/common/mod.rs changed on both sides: read both histories.
3. Build, in /home/user/fffinder, with the shared target directory that already holds main's dependencies compiled: \`cargo build -j2 --workspace --all-targets\`, then make the merge commit (see below), then \`/home/user/polish-tools/check.sh\`. It takes several minutes; read its log (target/polish-check/test.log) rather than running it again for every fix, and run single tests with \`cargo test -j2 --test <binary> <name>\` while you work.
4. Get to green by the brief's rule 5. For every failing test of ours: run it in /home/user/base-polish to see it pass on ours alone, find what on the other side changed its world (the kit, the library, upstream's code), and keep the behaviour our record promises (\`cd /home/user/polish-tools && ./show.py <id> 8000\`; ${NOTES}/records.txt maps commits to ids) by adapting the code. For every failing test of upstream's: run it in /home/user/base-main and do the same from the other side. The engine report warns of two things to expect: reruns of a search after \`forget\` and \`remember\` now that they count as changes, and what a glob matches with fff-search 0.12.1.
5. The other checks CI runs: \`cargo clippy -j2 --workspace --all-targets --features term -- -D warnings\`, \`cargo test -j2 --lib --features term -- term::\`, and the Nushell checks (\`nu -c "nu-check --debug --as-module ('nu/fff.nu' | path expand)"\`, the same for assets/actions.nu and scripts/common.nu, and \`nu-check --debug\` for the other scripts/*.nu).
6. Test names: after the last check.sh, compare the names as ${NOTES}/baselines.md shows. Every one of the 879 names must be there. A test you add goes into ${NOTES}/tests-expected.txt and into your report.
7. The docs agent's nine questions (reports/docs.md, "for_the_app"): each is a sentence in the manual, the protocol or the changelog whose truth depends on how you merged the code. Settle each against the merged app, by a test or a probe where you can, and correct the text minimally where it is not true. The engine report's item 15 asks for one sentence in the manual on what a glob without a slash matches now. Run /home/user/merge-notes/scratch/docs/checkmd.py on the four documentation files after any edit (see the docs report for how).
8. Leave nothing behind in the repository that is not part of the merge (no probe tests, no scratch files, no \`.orig\`).

${COMMIT_RULES}

If you cannot finish, say exactly where things stand: commit what compiles as described, list every failing test with what you found out about it, and what you would do next. A precise handover is worth more than a rushed fix; another agent will continue from your report.

Report through the structured output. Under \`doubts\`, say plainly where a reviewer should attack first: two reviewers will try to break this merge next, one for each side.`

const continuePrompt = (prev, round) => `You are continuing a merge that another agent could not finish: upstream's release 0.6.0 into the branch search-ui-polish of fffinder. Read ${NOTES}/BRIEF.md first, whole, then ${NOTES}/reports/engine.md, ${NOTES}/reports/docs.md and ${NOTES}/baselines.md, then /home/user/polish-tools/GUIDE.md's parts on code, comments, tests and documentation.

The agent before you had this task (quoted so that you know every rule it was under; it applies to you unchanged):

---
${appPrompt}
---

It reported the following (round ${round - 1}). Check the state of /home/user/fffinder yourself before you trust any of it (\`git status\`, \`git log -2 --format='%h %P %s'\`, whether .git/MERGE_HEAD is there, whether the tree compiles), then carry on from there until the status is green. Take over what it did as your own: read it critically, keep what is right, and say what you changed.

${JSON.stringify(prev, null, 1)}`

phase('App')
let report = await agent(appPrompt, { label: 'merge:app', phase: 'App', schema: APP_SCHEMA })
let round = 1
while (report && report.status !== 'green' && round < 3) {
  round++
  log(`round ${round - 1} ended ${report.status} with ${(report.tests_failing || []).length} failing tests; a fresh agent carries on`)
  phase('Carry on')
  report = await agent(continuePrompt(report, round), { label: `merge:app:${round}`, phase: 'Carry on', schema: APP_SCHEMA })
}
log(report ? `app: ${report.status}, commit ${report.commit || 'none'}, ${report.checks ? report.checks.tests_passed : '?'} tests passed` : 'app: no result')
return { report, rounds: round }
