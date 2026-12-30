# Merging upstream's release 0.6.0 into search-ui-polish

Working notes of the merge of `main` (404db16, release 0.6.0) into `search-ui-polish` (5d53524), done on
30 Dec 2026 at the owner's request. The result is `a1a22ef` (the merge) and `9ee5c9d` (what its review found).

| Path | What it is |
| --- | --- |
| `HANDOVER.md` | Where everything stands, for picking the work up on another machine or in another session. Start here. |
| `BRIEF.md` | The shared brief every agent of the merge read: the two sides, the rules, where they meet. |
| `baselines.md` | What each parent passes by itself in the container, and the list of tests the merged tree must run. |
| `tests-expected.txt` | Those test names, one a line. |
| `commits.txt`, `records.txt` | Both sides' commits; our commits and their records in `done/`. |
| `reports/` | Each agent's report: what conflicted, what was decided, what a reviewer should attack. `review.md` has the review: every finding of the three reviewers and what was done with it. |
| `for-the-owner/` | A tried patch, with its test, for two of the things release 0.6.0 changed by accident (Return in Settings, an open folder after Undo). Not applied: the owner decides. |
| `workflow-*.js` | The three workflow scripts the merge ran as: engine and docs, the app, the review. |
