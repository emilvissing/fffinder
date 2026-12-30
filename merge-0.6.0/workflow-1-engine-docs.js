export const meta = {
  name: 'fffinder-merge-engine-docs',
  description: 'Merge of upstream 0.6.0 into search-ui-polish, first half: one agent resolves the manifests and the search engine crate, another the changelog, README and manual',
  phases: [
    { title: 'Engine', detail: 'manifests, Cargo.lock and crates/fffinder-core: conflicts, the places where both sides meet, the crate\'s tests' },
    { title: 'Docs', detail: 'CHANGELOG.md, README.md and docs/: both sides\' text, and sentences the other side made untrue' },
  ],
}

const BRIEF = '/home/user/merge-notes/BRIEF.md'

const ENGINE_SCHEMA = {
  type: 'object',
  properties: {
    status: { type: 'string', enum: ['done', 'partly', 'blocked'], description: 'done: no conflict marker is left in your files, the crate builds, clippy is clean and every test of the crate passes' },
    summary: { type: 'string' },
    resolutions: { type: 'array', items: { type: 'object', properties: {
      file: { type: 'string' }, where: { type: 'string', description: 'the function or item' }, decision: { type: 'string', description: 'what both sides wanted and what the merged code does' } },
      required: ['file', 'where', 'decision'] } },
    meets: { type: 'array', description: 'one entry for each of the brief\'s meeting places that touches the engine', items: { type: 'object', properties: {
      topic: { type: 'string' }, decision: { type: 'string' }, changed_outside_hunks: { type: 'string', description: 'lines you changed that had no conflict marker, and why' } },
      required: ['topic', 'decision', 'changed_outside_hunks'] } },
    for_the_app: { type: 'array', items: { type: 'string' }, description: 'what the agent who merges src/ and tests/ must know: engine API as it is now, what callers must do differently, what you could not settle without the app' },
    lock: { type: 'string', description: 'how Cargo.lock differs from main\'s, and the check that no crate is there twice for our sake' },
    tests: { type: 'object', properties: {
      passed: { type: 'integer' }, failed: { type: 'array', items: { type: 'object', properties: { name: { type: 'string' }, why: { type: 'string' } }, required: ['name', 'why'] } } },
      required: ['passed', 'failed'] },
    tests_changed: { type: 'array', items: { type: 'object', properties: {
      test: { type: 'string' }, change: { type: 'string' }, justified_by: { type: 'string' } }, required: ['test', 'change', 'justified_by'] } },
    library_findings: { type: 'array', items: { type: 'string' }, description: 'what fff-search 0.12.1 does differently from 0.11.0 where ours depends on it, with file:line in both versions' },
    judgment_calls: { type: 'array', items: { type: 'string' } },
    doubts: { type: 'array', items: { type: 'string' }, description: 'what a reviewer should attack first' },
  },
  required: ['status', 'summary', 'resolutions', 'meets', 'for_the_app', 'lock', 'tests', 'tests_changed', 'library_findings', 'judgment_calls', 'doubts'],
}

const DOCS_SCHEMA = {
  type: 'object',
  properties: {
    status: { type: 'string', enum: ['done', 'partly', 'blocked'] },
    summary: { type: 'string' },
    changelog: { type: 'string', description: 'how the section headings and entries are arranged now, and the check that every released section equals main\'s' },
    readme: { type: 'array', items: { type: 'object', properties: {
      ours: { type: 'string', description: 'what our branch had added or changed in README.md' }, outcome: { type: 'string', description: 'kept where, or dropped because main\'s README no longer has the passage, and where docs/manual.md has it' } },
      required: ['ours', 'outcome'] } },
    manual: { type: 'string', description: 'how the manual\'s and protocol.md\'s conflicts and overlaps were resolved' },
    sentences_corrected: { type: 'array', items: { type: 'object', properties: {
      file: { type: 'string' }, was: { type: 'string' }, now: { type: 'string' }, why: { type: 'string', description: 'the commit of the other side that made it untrue' } },
      required: ['file', 'was', 'now', 'why'] } },
    for_the_app: { type: 'array', items: { type: 'string' }, description: 'documentation that depends on how the code is merged and must be checked again once it is' },
    doubts: { type: 'array', items: { type: 'string' } },
  },
  required: ['status', 'summary', 'changelog', 'readme', 'manual', 'sentences_corrected', 'for_the_app', 'doubts'],
}

const enginePrompt = `You are one of three agents merging upstream's release 0.6.0 into the branch search-ui-polish of fffinder. Read ${BRIEF} first, whole: it has the goal, both sides, the rules and the environment. Then read /home/user/polish-tools/GUIDE.md's parts on code, comments and tests.

YOUR PART: the manifests and the search engine crate. You own Cargo.toml, Cargo.lock, crates/fffinder-core/Cargo.toml and everything under crates/fffinder-core/. A second agent is resolving CHANGELOG.md, README.md and docs/ at the same time, and a third will take src/, tests/ and examples/ after you. Do not edit their files. You do not commit: the merge commit is made at the very end by the third agent.

What to do, in this order.

1. Manifests first, because no cargo command runs while Cargo.toml has conflict markers. Resolve Cargo.toml and crates/fffinder-core/Cargo.toml by the brief's rule 3, then Cargo.lock as it says. The root package cannot build yet (src/ still has conflict markers, which are the third agent's), so build and test only your crate, with a target directory of your own so that you don't wait on anyone's lock:

       cd /home/user/fffinder && CARGO_TARGET_DIR=/home/user/target-core cargo test -j2 -p fffinder-core

   Check Cargo.lock by a diff against main's: only what our two additions need may differ.

2. crates/fffinder-core/src/config.rs (two small hunks) and crates/fffinder-core/src/engine.rs (the conflicts are near the top of the file, around RootIndex, one near line 1800, and in the tests). For each, follow the brief's rule 1: read the whole function on both sides and the commits that changed it. Also read the files git merged without a conflict in your crate (crates/fffinder-core/src/lib.rs, saved_index.rs is new from upstream) and convince yourself they are right.

3. The meeting places. This is the heart of your part. Work through the brief's "Where the two sides meet" items 1, 3 and 8 completely, and the engine's side of items 2 and 4:
   - Item 1: list every read and write of an index in the merged engine.rs (rg for \`picker.read\`, \`picker.write\`, \`.read()\`, \`.write()\`, \`scanning()\`, \`searchable()\`, \`pending(\`, \`wait_for_scan\`), and for each decide by upstream's rule whether it must go through RootIndex::read/write (what a search looks through) or stay on the live picker (what watches, scans or is asked for progress). Lines that ours wrote and git merged cleanly are the ones to look at hardest. Think about a search during the first scan after launch with a saved index: every one of ours' search paths (words, quoted words, globs, folder filters, accents in several spellings, near misses, a sort that chooses among every match, a search of one folder however its path is spelled, a temporary index for a folder outside the search locations, the app names, \`list\`, contents search with its cancellation) must then answer from the saved index as upstream's own paths do, and \`SearchResponse\`'s \`indexing\` flag and upstream's \`pending\` must tell the app the truth.
   - Item 3: read upstream's Watch, \`watches\`, \`is_watched\`, \`forget\` and \`remember\`, and ours' \`RootIndex::follow\`, \`Changes\`, \`ChangeLog\`, \`changes_for\`, \`only_written_since\`, \`reports\`, \`note\`. Decide and write down: is ours' subscription a watcher in upstream's sense; do \`forget\` and \`remember\` have to be noted as changes so that a search on screen in another tab or window follows them (with watching on, and with it off); does a restored index report changes the same way; does \`follow\` still find the watcher when the saved index is the one being read.
   - Item 8: when a test of ours fails, or even when all pass, read what changed in fff-search between 0.11.0 and 0.12.1 where ours depends on it (scoring in its fuzzy matcher, typo matching, how many hits it hands over and in what order, globs, constraints, get_dirs, the watcher's events) by diffing the two source trees in ~/.cargo/registry/src/*/. Say what you found.
   - Items 2 and 4, engine side: \`Engine::pending\`, \`forget\`, \`remember\` and \`Leaving\`-related API must be whole and documented for the app agent.

4. Tests. Every unit test of the crate from both sides must be there and pass (ours had 84 engine tests among others; upstream added its own). Follow the brief's rule 5 to the letter. Then \`cargo clippy -j2 -p fffinder-core --all-targets -- -D warnings\` with the same CARGO_TARGET_DIR, and \`cargo fmt -p fffinder-core -- --check\` (format your files; do not run a formatter over files that still have conflict markers).

5. Before you report: \`rg -n '^(<<<<<<<|=======|>>>>>>>|\\|\\|\\|\\|\\|\\|\\|)' Cargo.toml crates/\` must find nothing, and \`git status --short\` must show no change outside your part made by you.

Report through the structured output. Be exact and complete in \`for_the_app\`: the next agent starts from your report. Under \`doubts\`, say plainly where a reviewer should attack: a later reviewer will try to break this merge, and a doubt you name is cheaper than one they find.`

const docsPrompt = `You are one of three agents merging upstream's release 0.6.0 into the branch search-ui-polish of fffinder. Read ${BRIEF} first, whole: it has the goal, both sides, the rules and the environment. Then read /home/user/polish-tools/GUIDE.md's parts on documentation and wording.

YOUR PART: the documentation. You own CHANGELOG.md, README.md and everything under docs/. Another agent is resolving the manifests and crates/fffinder-core at the same time, and a third will take src/, tests/ and examples/ afterwards. Do not edit their files, and run no cargo command: the tree does not build while they work, and the CPUs are theirs. You do not commit.

What to do.

1. CHANGELOG.md (one conflict at the top). By the brief's rule 6: the released sections [0.6.0], [0.5.2], [0.5.1] and older must come out byte for byte as on main (check with a diff of everything from the line "## [0.6.0]" down against \`git show main:CHANGELOG.md\`). Ours' 49 entries stay under [Unreleased] in their order. Mind what upstream did with entries that ours also has: the three entries ours inherited from 66c919b (quoted words, the Allow typos switch, globs following the letter case setting) are ours and unreleased, and upstream released other things in 0.5.2 and 0.6.0. Nothing may be listed twice, and nothing that upstream released may sit under [Unreleased].

2. README.md (three conflicts). Upstream shortened it in 4851ffa to what the manual doesn't cover. By rule 6: main's README is the base. Find out exactly what ours had changed in the README since the merge base (\`git diff f5e8c16 HEAD -- README.md\`), and for each change decide: main's README still has that passage, so the change goes in; or it no longer has it, so the change is dropped there and you check that docs/manual.md says it (it should: every improvement was documented in the manual). Report each. Also: main raised the Rust version to 1.95 and names Nushell 0.116; keep main's.

3. docs/manual.md (two conflicts) and docs/protocol.md (merged by git without a conflict: read the result anyway). Both sides' text stays.

4. Sentences that the other side made untrue. This is the part that needs thought. Upstream's 15 commits changed behaviour that ours' documentation describes, and ours' 50 commits changed behaviour that upstream's new text describes. Read upstream's changes to the manual, the protocol and the changelog (\`git diff f5e8c16 main -- docs CHANGELOG.md README.md\`) and its commit messages, and go through:
   - ours' [Unreleased] entries: does any say "used to", "still", "until Rescan", "until restart" or describe a limit about something upstream has since changed in 0.5.2 or 0.6.0 (trashed and deleted items leaving the list and the index at once; Put Back and Undo; saved indexes and a search that answers from one at launch; the search running again when a better index is ready; Rust 1.95; GPUI Kit 1.1)? An entry of ours that tells of a fault upstream has meanwhile fixed in a release must not claim the fix twice or contradict the release notes.
   - the manual: every place where ours describes what happens while the index is being built ("Indexing…", searching during a scan, Rescan, Watch folders for changes), what happens to a trashed or deleted item in results, Recents and other tabs, and the Settings rows (ours added Allow typos and the Nushell rows; upstream added "Save indexes on disk"); and every place where upstream's new text describes search behaviour that ours changed.
   Correct minimally, in the voice of the text around it, and list each correction. Where the truth depends on how the code will be merged (you cannot know yet how a search during a scan will behave in the merged app), do not guess: leave the text, and put the question under \`for_the_app\` so the last agent settles it once the code is merged.

5. Before you report: \`rg -n '^(<<<<<<<|=======|>>>>>>>|\\|\\|\\|\\|\\|\\|\\|)' CHANGELOG.md README.md docs/\` must find nothing, the markdown must still be well-formed (headings, tables with the same number of cells per row, code fences closed, no doubled blank lines where the file has none elsewhere), and every link target you touched must exist.

Report through the structured output.`

const [engine, docs] = await parallel([
  () => agent(enginePrompt, { label: 'merge:engine', phase: 'Engine', schema: ENGINE_SCHEMA }),
  () => agent(docsPrompt, { label: 'merge:docs', phase: 'Docs', schema: DOCS_SCHEMA }),
])
log(`engine: ${engine ? engine.status : 'no result'}; docs: ${docs ? docs.status : 'no result'}`)
return { engine, docs }
