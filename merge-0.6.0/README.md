# Merging upstream's release 0.6.0 into search-ui-polish

Working notes of the merge of `main` (404db16, release 0.6.0) into `search-ui-polish` (5d53524), started on
30 Dec 2026 at the owner's request.

| Path | What it is |
| --- | --- |
| `HANDOVER.md` | Where everything stands, for picking the work up on another machine or in another session. Start here. |
| `BRIEF.md` | The shared brief every agent of the merge read: the two sides, the rules, where they meet. |
| `baselines.md` | What each parent passes by itself in the container, and the list of tests the merged tree must run. |
| `tests-expected.txt` | Those test names, one a line. |
| `commits.txt`, `records.txt` | Both sides' commits; our commits and their records in `done/`. |
| `reports/` | Each agent's report: what conflicted, what was decided, what a reviewer should attack. |
| `wip/merge-in-progress.patch` | While the merge is not finished: the working tree against `search-ui-polish`, saved so that a lost container cannot lose the work. It is removed when the merge is on the branch. |
