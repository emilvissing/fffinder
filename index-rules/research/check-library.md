# The skeptic's check of the library side

Research for `briefs/index-rules-per-location.json`, read-only, 30 Dec 2026, on the owner's Mac. Reader: `check:library`. Nothing here was built or run.

## What the checked facts mean for the plan

- Put a feasibility spike before everything else, on the Mac: make a `zig` startable, switch fff-search to `default-features = false, features = ["zlob", "libgit2"]`, build, run fffinder's whole suite unchanged (the write-up already asks for this), and add the small probe test of the rule semantics listed under what is missing. Every later step rests on facts that are so far only read. Set ZLOB_BUILD=prebuilt for these builds so that a missing prebuilt library fails loudly instead of starting a Zig compile.
- Add a build step the write-up does not have: `zig` on PATH for every build. The write-up's 'a build without a prebuilt zlob library needs Zig' is too weak: fff-search-0.12.1/build.rs:19-26 panics on any build with the zlob feature when no program named zig can be started, prebuilt library or not. That means the owner's Mac (none installed), .github/workflows/ci.yml (three systems, installs none), the dist-generated release.yml (six runners; needs github-build-setup, which dist marks experimental, or allow-dirty and a hand edit), and the Building section of docs/manual.md. Any Zig version passes the probe. Whether to ask upstream to remove the probe is for the owner.
- Drop the step 'look at the zlob-side bugs #982 and #874 first'. Both are closed fff issues, fixed by PR #991 (zlob 1.8.0) before 0.12.0, with regression tests in the pinned source (walk/mod.rs:273-396).
- Rewrite step 1's description: it is not only a walker switch. The same feature moves most query globs, fffinder's Search Only in <folder> scope globs and watch-subscription globs from globset to zlob's matcher (constraints.rs:518-589), and it changes five walk behaviours with no rule set: built-in entries with a slash become relative to the location root; a .gitignore outside any repository starts to hide files; ignore files above the location stop applying; a .ignore can no longer re-include hidden entries; on Windows the hidden attribute stops counting and linked folders are not descended. Each needs a test or a sentence in the manual, in the same release as the switch.
- Add a step: fffinder keeps its own default rule list and always passes it as extra_ignore. Reasons, all read in source: (a) IGNORED_DIRS is pub(crate), so step 5's 'full folder list' in the manual needs fffinder's own copy anyway; add a behaviour test that indexes a temporary tree with one folder per listed name, so a change of the library's list is noticed; (b) under zlob the library's list no longer protects locations above the home folder: Index Entire Disk and /Users would start indexing every user's Library/Caches, Containers, Group Containers, Application Support and Preferences, and nested target/debug folders, with the matching scan time, memory and watcher load. Rules of the form **/Library/Caches match at any depth by my reading of zlob's matcher (path_matcher.zig:112-140) and would restore today's exclusions; (c) a non-empty extra_ignore makes the watcher walk new directories from the location root (background_watcher.rs:879-884), which removes the one scan/watcher inconsistency I found. Note the limits: fff always puts its own list first when the location is outside a repository and disable_git is off, and only disable_git removes it; rules later in the list win, so user rules must come after fffinder's defaults.
- The owner's reported case, stated exactly. On a home-folder location, the rule '!Library/Preferences' brings the folder back (traced through zlob's parser, walker and watcher query; not run). On a location of '/' or /Users that rule matches nothing, and after the walker switch it is not needed either, because the built-in entry no longer excludes the per-user folder there; what such a location needs is exclusions, and a re-inclusion there has to be written as '!**/Library/Preferences' after a '**/Library/Preferences' default. The Settings design cannot assume one rule text works for every location.
- Step 2, Settings wording, must say what the library really does, or users will believe a folder is indexed when it is not: a rule with a slash counts from the top of the location, one without a slash matches a name at any depth; matching is exact in letter case; '!' cannot bring back a dot file or dot folder, nor anything below a folder that stays excluded; a rule, positive or negative, also overrides every .gitignore and .ignore below the location (so '!node_modules' brings in node_modules of every project); the git switch is one switch for five things at once (hidden files, .gitignore, the exclude files, the built-in list, and git status and recency), also for every repository inside the location, while .ignore files and the user's rules keep applying and .git stays out. The write-up's sentence that with this switch 'everything but .git is indexed' should be corrected accordingly.
- Step 2, 'changing a location's rules rebuilds that location's index only': the library has no setter and never restarts a watcher (scan.rs:124), so this means constructing a new picker with FilePicker::new_with_shared_state_and_ignore_options. Calling it on the location's existing SharedFilePicker replaces the picker and keeps Watch subscriptions (file_picker.rs:1212-1219; shared.rs:315-321). Engine::set_roots must treat a location as changed when its rules change, not only its path.
- Do not plan a separate 'show hidden files in search' switch, and do not plan for a build without zlob to carry rules: neither exists in 0.12.1. On a default-feature build the constructor refuses every non-default option, so there is no fallback path worth keeping; make the zlob feature unconditional and say so. Tests of rules can only run on that build.
- Step 3, the saved-index key: add the location's rules (the rule list in order and both switches) and also a constant that stands for the walker and fffinder's default list, bumped whenever either changes. An index saved by today's ripgrep build differs from a zlob index even under default rules, and until the first scan ends fffinder answers searches from the saved index (engine.rs RootIndex::read). The picker that opens a saved index always runs with default options (layer_ops.rs:438); that cannot be changed and is harmless as long as git status stays paused there, as it is today (saved_index.rs:147).
- Correct the test plan. 'node_modules or target/debug serve on every system' is only half right: under zlob target/debug is excluded by default only directly under the location root, so use node_modules, or put target/debug at the top of the test location. Add: a watcher test (a file created inside a re-included folder appears; a new subfolder there is indexed; a rescan keeps both); a negative test that a '!' rule for a dot folder changes nothing; a test that two locations with different rules do not share a saved index; glob tests for the manual's syntax and for folder_glob's output on the zlob matcher. The macOS check for Library/Preferences can run in a temporary folder, because the entry is matched relative to the location root.
- Reorder the risks. The write-up names the walker switch as the large risk and treats the build as an aside. By the sources the build requirement is the first blocker (nothing compiles without a zig), the silent change of what Index Entire Disk holds is the first regression, and the rule semantics are the first design constraint. Index size, the watcher's 1024-file allowance with its full rescans, the read of every file up to 10 MiB after each first scan, macOS privacy prompts and, on Linux, inotify watch counts all have to be measured on a real home folder before Settings promises anything about re-included folders.
- Nothing newer helps or hurts: the files that decide all of this (build.rs, ignore.rs, walk/, file_picker.rs, scan.rs, constraints.rs, layer_ops.rs, snapshot.rs) are byte-identical on upstream main, and main still pins zlob 1.8.4. Waiting for 0.12.2 changes only the watcher's handling of new symbolic links (#980). The plan can be built on 0.12.1 as written.

## Where two readers contradict each other

- Wildcard detection. The docs part and the zlob-and-issues part say the zlob feature changes wildcard detection in the query parser; the walkers part says has_wildcards looks for the same characters in both builds. The walkers part is right on what matters: the function body switches (fff-query-parser-0.12.1/src/glob_detect.rs:8-18), but zlob's detector with RECOMMENDED flags reports * ? [ and {, the same set as the pure-Rust one (zlob v1.8.4 src/pattern_context.zig:731-764; rust/src/lib.rs:225-230; rust/src/flags.rs:189-196). What changes with the feature is the matcher, not the detection.
- Is any Zig enough? The docs part leaves it open ('Is any Zig version enough, as the build script suggests?'); the zlob-and-issues part states that any Zig satisfies the check. The second is right for fff-search's probe: build.rs:47-54 only tests that a program named zig can be started (`.status().is_ok()`), not its exit status or version, and zlob's own build script never calls zig when a prebuilt library exists (zlob rust/build.rs:51-60). A real Zig 0.17.1 or newer is needed only if zlob must compile from source (no prebuilt library, ZLOB_BUILD=source, ZLOB_ZIG_CPU set, or zlob's prebuilt feature off).
- Upstream's own documents against upstream's build script. zlob's README ('You do not need to install Zig') and fff PR #1038 ('those builds need no Zig') say prebuilt targets need no Zig; fff-search-0.12.1/build.rs:19-26 panics without a zig on PATH whenever the zlob feature is on. For anything that depends on fff-search the build script wins: a zig must be startable. All four parts agree on this against the write-up.
- Which built-in entries change with the walker. The watcher part lists .cargo/registry among the entries that 'would be indexed' for a location such as /Users or /; the docs part points out that the eight dot entries are excluded by the hidden skip before any rule. The docs part is right (zlob worker.zig:745; fff walk/zlob.rs:36-46): for dot entries the anchoring changes nothing.
- Is the rule object always there? The watcher part asks for a build to confirm it, and fff's own doc comment says the rules are None when 'no ignore files were present' (file_picker.rs:820-823; the same in zlob's rust/src/walk.rs:580-581). The code says otherwise: zlob's run() always returns a rules object on success (walker.zig:99-110; c_lib.zig:816-818), so on a zlob build the picker always has one after a walk and the fallbacks in IgnoreFilter (libgit2, 'not ignored', the substring list) are never used for a walked picker. Read, not run; the code is the better witness than the two comments.
- Where braces send a glob. The zlob-and-issues part says patterns 'with braces' still go to globset; the walkers part gives the condition as a slash together with a brace or with no ** segment. The walkers part is exact (constraints.rs:576-581): a brace pattern without a slash, such as *.{rs,toml}, goes to zlob.
- zlob's dependencies. The zlob-and-issues part calls bitflags zlob's only normal dependency; zlob's Cargo.toml (lines 36-62) adds one zlob-prebuilt-* crate per target family through the default feature `prebuilt`. Those crates are what carries the prebuilt static library, so they are part of what fffinder would link.
- How often an ignore-file change rescans. The docs part's risk says any change to a .gitignore or .ignore 'anywhere in a location' triggers a full rescan; the watcher part says: only in a folder that is not itself ignored, not for .gitignore under disable_git, not for .ignore under disable_ignore_files, and subject to the 30 s or 5 min throttle. The watcher part is right (background_watcher.rs:470-495).
- What #690 is about. The zlob-and-issues part cites it for rescan storms on large non-repository folders; the issue's title speaks of 'tracked repo files'. I confirmed only that it is open; which description fits needs the thread.

## What nobody answered

- Nobody has built anything. Unknown: whether fffinder builds and links with fff-search `default-features = false, features = ["zlob", "libgit2"]` on its six targets, with zlob's prebuilt static library and the rest of fffinder's native code (GPUI, libgit2, zstd); which macOS version and which glibc the prebuilt libraries were built for (fffinder's bundle declares its own minimum; upstream sets MACOSX_DEPLOYMENT_TARGET 13 to avoid linker warnings); and whether fffinder's own test suite passes on the zlob walker.
- How `zig` gets onto every machine that builds fffinder, since fff-search's build script demands it: the owner's Mac, three CI systems, six release runners, and anyone who builds from source (README.md:39 and docs/manual.md:1256 list the build requirements). The choices are a real Zig install, a step in ci.yml plus dist's experimental github-build-setup or allow-dirty for release.yml, a patched fff-search, or asking upstream to drop the probe now that zlob ships prebuilt libraries. No upstream issue exists for the probe (my searches found only #242 from February 2026, closed, and PR #1038). Filing one is outward-facing and the owner's decision.
- Executed proof of the rule semantics. Everything about '!' rules, anchoring, hidden files, disable_git on a non-repository and the watcher was traced in source. No upstream Rust test uses extra_ignore at all. Needed before Settings is designed: a zlob build and a probe test that checks, in a temporary non-git folder, that Library/Preferences is skipped by default at the root and not one level down, that '!Library/Preferences' brings it back, that a new file, a new subfolder and a rescan inside it are followed, that a dot file inside stays out, and that a rule of the form **/Library/Caches excludes at any depth.
- What 'a plain path means the rules of today' should mean once the walker is zlob. Today's behaviour cannot be reproduced exactly: built-in entries with a slash become root-relative, a .gitignore outside a repository starts to count, ignore files above the location stop counting, a .ignore can no longer re-include hidden entries, and on Windows the hidden attribute is no longer honoured. Somebody has to decide, per kind of location (home, Index Entire Disk at '/', /Users, a repository, a subfolder of a repository, an external volume), which default rule list fffinder passes, and the manual has to say it.
- Whether the owner wants hidden files and dot folders found. Their example is a file with the extension .textClipping in a visible folder, which a '!' rule covers. But 'find all relevant files' may include files under dot folders, and in 0.12.1 those come in only with disable_git, which in the same stroke drops every .gitignore, the exclude files, the whole built-in list and git status. There is no combination 'hidden files in, .gitignore still honoured' for a location outside a repository. Upstream closed the request for a separate hidden switch (#992, 2026-11-10).
- macOS privacy. Nobody checked what happens when the walker and the post-scan read enter ~/Library/Containers, Group Containers, Messages, Mail, Safari and similar folders: whether macOS shows a consent prompt for fffinder, how often, and what the index holds without Full Disk Access. zlob skips unreadable folders silently and its rule query reports a path it cannot stat as ignored, so the user gets no message from the library.
- Measurements on a real home folder and on '/' with the zlob walker: number of files, scan time, memory, size of the saved index, and watcher behaviour (how often the 1024-file allowance overflows and what each resulting full rescan costs) for three cases: default rules, the Library folders re-included, and disable_git. Include the post-scan pass that opens every file of at most 10 MiB (#1049) and, on Linux, the number of inotify watches.
- How a rules change is carried out at run time. The library allows it only by constructing a new picker. Open: construct it inside the same SharedFilePicker (keeps Watch subscriptions; the location answers nothing until the new scan ends, and a saved index under the new key does not exist yet) or build a new RootIndex as fffinder does for a new location; whether the old index should keep answering until the new one is ready; and that Engine::set_roots must compare the rules too, since it keeps an index whenever the path is unchanged (engine.rs:853).
- A specification for rule text typed in Settings. The library validates only NUL bytes. Undecided: a newline inside a rule (it becomes two rules, because the Rust wrapper joins rules with a line feed); a line starting with # (a comment; a literal # needs a backslash); trailing spaces (trimmed) and leading spaces (kept); backslashes on Windows (an escape character in this syntax, so AppData\\Local matches nothing); letter case and composed against decomposed Unicode (bytes are compared); a leading slash; and how the user learns that a rule had no effect, given that the library offers no way to ask whether a path is ignored.
- Whether zlob's glob matcher agrees with globset on what docs/manual.md promises for globs in a search and on the patterns fffinder generates itself: '<folder>/**' from folder_glob with [*], [?], [[] and []] classes, folder names with a leading dot, spaces or non-ASCII letters, and '**/*.app/Contents/Info.plist'. Only the routing was read.
- Windows. With Follow symlinks on, zlob does not descend symlinked folders or junctions; hidden-attribute folders such as AppData are no longer skipped by the hidden rule; root paths go through a lossy text conversion. Nobody looked at what that does to fffinder's Windows users or tests. Upstream's Windows CI does not run the watcher rescan tests (#1051, open).
- Which fff-search version to build on. 0.12.1 lacks the fix for the watcher indexing new directory links (#980, on main since 2026-12-29) and has the open #1049; the fix exists only in 0.12.2 nightlies. Cargo.toml's requirement "0.12.1" would accept a stable 0.12.2 on the next cargo update.
- Rules for temporary indexes. Engine::indexes_for starts one with the global settings for a folder no location covers. Which rules such an index gets is undecided, and under zlob a temporary index of a repository subfolder no longer honours the repository root's .gitignore.
- With hidden files indexed (disable_git), fffinder hides a hit only by the item's own name (engine.rs:2657, 2670), so files with ordinary names inside ~/.Trash, ~/.cache and other dot folders would be listed. Whether the engine should hide by any dot component, or fffinder should always add its own exclusions, is open.
- The project homepage https://fff.dmtrkovalenko.dev/ still answers HTTP 522, so any documentation that exists only there was not read by anyone.
- A note on something I met and did not act on: a CI-bot comment on fff PR #1038, read through the GitHub API, contains a block addressed to AI agents ('Hand it to your agent', 'Prompt for AI agents') asking them to fix that pull request's CI job. It is unrelated to this task and I ignored it.

## Each claim checked

### HOLDS: docs.rs 'latest' for fff-search is 0.12.1, the pinned version; it is not a pre-release.

- Reader: docs
- Correction: None. Shorthand used in every entry below: FS = ~/.cargo/registry/src/index.crates.io-*/fff-search-0.12.1 (the pinned source); ZL = https://github.com/dmtrKovalenko/zlob/blob/v1.8.4 (tag v1.8.4 is commit dc8b987eaa783346d03ef36dbac7ea6dcbc4baca, checked with git ls-remote; I read the raw files with line numbers, not an excerpt); UP = https://github.com/dmtrKovalenko/fff at main = 99e1ac5934fc1557d32e106a6018d738b70d8316. Nothing was built or run by me: every 'holds' on behaviour means 'holds by reading the code'.
- Evidence: READ on web: https://docs.rs/fff-search/latest/fff_search/ serves pages of fff-search-0.12.1; https://crates.io/api/v1/crates/fff-search gives default_version 0.12.1, max_stable_version 0.12.1, newest_version 0.12.2-nightly.99e1ac5, num_versions 424. READ locally: Cargo.toml:13 `fff-search = "0.12.1"`, Cargo.lock has fff-search 0.12.1 and no zlob package. FS/.cargo_vcs_info.json names commit a0ad633f6a2657752dab89b4819249a3115faaf6, which git ls-remote shows as tag v0.12.1.

### HOLDS: FilePickerIgnoreOptions has exactly three public fields (extra_ignore: Arc<[String]>, disable_git: bool, disable_ignore_files: bool), derives Clone, Debug, Default, is not non_exhaustive, and its rustdoc names the zlob requirement only on extra_ignore.

- Reader: docs
- Correction: Addition: the type is re-exported at the crate root (FS/src/lib.rs:112-113 `pub mod file_picker; pub use file_picker::*;`), so fffinder can write fff_search::FilePickerIgnoreOptions. Build the rule list with Arc::from(Vec<String>).
- Evidence: READ: FS/src/file_picker.rs:699-708. READ on web: https://docs.rs/fff-search/latest/fff_search/file_picker/struct.FilePickerIgnoreOptions.html (same three doc lines: 'Extra root-relative rules. Requires the zlob walker.' / 'Skip Git integration and Git ignore rules.' / 'Skip rules from .ignore files.'). That all three need zlob is READ in FS/src/file_picker.rs:1161-1172 and in UP crates/fff-c/include/fff.h:140-151 at commit a0ad633f (each field's comment ends 'Requires zlob.').

### HOLDS: FilePicker::new_with_shared_state_and_ignore_options(shared_picker, shared_frecency, options, ignore_options) -> Result<(), Error> is the only public way to set ignore options; new, new_with_shared_state and new_from_snapshot use defaults; there is no setter.

- Reader: docs
- Correction: Addition that matters for step 2 of the plan: the constructor REPLACES the picker inside the SharedFilePicker it is given (FS/src/file_picker.rs:1212-1219: `shared_picker.rebase_watches(&path);` then `*guard = Some(picker); // dropping old picker flips its cancelled flag`). The Watch registry lives in the SharedFilePicker (FS/src/shared.rs:315-321), so calling the constructor again on the same SharedFilePicker with other rules keeps Watch subscriptions and gives a new picker, a new first scan and, after it, a new watcher. That is the library's own path for 'change the rules of one location'.
- Evidence: READ: FS/src/file_picker.rs:1066-1068 (new -> FilePickerIgnoreOptions::default()), 1070-1137 (with_scm_pause is private), 1140-1151, 1154-1245, 848-851 (ignore_options() returns a reference only); FS/src/file_picker/layer_ops.rs:425-440 (`Default::default()` at :438). A grep for ignore_options/FilePickerIgnoreOptions/extra_ignore/disable_git over all of FS (src, tests, benches) finds no other entry point and no setter.

### HOLDS: On a build without the zlob feature the constructor returns Error::WalkFailed when extra_ignore is non-empty or either flag is set; a NUL byte in a rule is refused on every build; the checks run before any state changes.

- Reader: docs
- Correction: Exact texts: WalkFailed("extra ignore rules require the zlob walker"), WalkFailed("disabling Git or .ignore files requires the zlob walker"), WalkFailed("extra ignore rules cannot contain NUL bytes"); Display is 'Filesystem walk failed: {0}' (FS/src/error.rs:126-127). fffinder's RootIndex::start would turn it into 'cannot index <path>: Filesystem walk failed: ...' (crates/fffinder-core/src/engine.rs:88-93).
- Evidence: READ: FS/src/file_picker.rs:1160-1177 (three checks, the first two under `!cfg!(feature = "zlob")`), picker created only at 1179-1183, watch base moved at 1213, picker published at 1215-1219.

### HOLDS: The ripgrep walker ignores the options entirely: its parameters are named _ignore_options and _scope and are never read.

- Reader: docs
- Correction: None. With the public API the ripgrep walker can never even receive non-default options, because the constructor refuses them first.
- Evidence: READ: FS/src/walk/ripgrep.rs:14-22 (`_ignore_options: &FilePickerIgnoreOptions, _scope: Option<&Path>`), 23-38 (hidden(backend.is_none()), git_ignore/git_exclude/git_global/ignore all true, overrides only when backend.is_none()). The file has no other use of either parameter.

### HOLDS: In the zlob walker the hidden-file skip and the built-in list apply only when no repository was found and disable_git is false; disable_git adds SKIP_GITIGNORE, NO_GIT_EXCLUDE and NO_GIT_GLOBAL; disable_ignore_files adds SKIP_DOT_IGNORE; the rule document is the built-in list followed by extra_ignore.

- Reader: docs
- Correction: Addition: WalkFlags::GITIGNORE is always set (zlob.rs:37), also under disable_git. That keeps zlob's respect_git on, which is why .ignore files and the skipping of .git folders survive disable_git. extra_ignore is applied in every mode (zlob.rs:65: `if !defaults.is_empty() || !extra_ignore.is_empty()`), in a repository too, where the built-in list is not.
- Evidence: READ: FS/src/walk/zlob.rs:36 (`let use_non_git_defaults = backend.is_none() && !ignore_options.disable_git;`), 37-49, 59-74. Flag meanings READ in ZL/rust/src/walk.rs:31-83 and their mapping in ZL/src/c_lib.zig:712-738 (include_hidden = SKIP_HIDDEN not set; respect_git = GITIGNORE; skip_gitignore; skip_dot_ignore; git_exclude; git_global; gitignore_parents).

### HOLDS: The fff README says a leading ! in extraIgnore re-includes a path, ignored parent directories must be re-included too, rules are relative to basePath and applied ahead of on-disk ignore files, and the option works through zlob; it describes disableGit as skipping Git discovery, status, ranking and Git ignore rules with a scan that includes hidden files and skips .git, and disableIgnoreFiles as independent; both need zlob.

- Reader: docs
- Correction: These sentences are in the upstream repository README only. The README inside the pinned crate (FS/README.md, 29 lines) says nothing about the options; its only relevant line is line 6: zlob 'requires zig v0.17.1 or newer to be installed on the machine'.
- Evidence: READ on web: https://raw.githubusercontent.com/dmtrKovalenko/fff/a0ad633f6a2657752dab89b4819249a3115faaf6/README.md lines 755, 758 (`extraIgnore: ["/generated/", "!/keep.log"]`) and 761; lines 828-829 say the zlob feature 'switches both glob matching and filesystem traversal'.

### HOLDS: In zlob 1.8.4 the extra rule document is consulted before every discovered ignore file and its verdict is final in both directions; inside a document the last matching line wins.

- Reader: docs
- Correction: It holds on both paths fff uses. Walker: ZL/src/walker/worker.zig:764-780: `extra.gi.checkInode(relative_path, basename, is_dir)`; `if (extra_verdict) |ignored| { if (ignored) return; } else { ... IgnoreRules.verdict(cur_ignore, ...) }`, so a negated match skips the on-disk rules. Watcher query: ZL/src/walker/ignore_rules.zig:119-133, the same order for every ancestor and for the path. 'Last line wins' is by rule index (ZL/src/gitignore.zig:956-961 recordMatch keeps the highest index); for two literal lines with the same text the later one replaces the earlier in a hash map (gitignore.zig:404-425 `put`). Consequence the plan must state: a user rule, positive or negative, also beats every .gitignore, .ignore and exclude file below the location.
- Evidence: READ on web: the files named, at tag v1.8.4. zlob's own comments say the same: ZL/src/walker/worker.zig:137-141 and ZL/src/walker/types.zig:264-271 ('checked deepest in the chain so !negation rules override the project's .gitignore').

### HOLDS: [inferred] zlob anchors every rule that contains a slash other than a trailing one to the walk root, so under the zlob walker the built-in entries with a slash match only directly under the location root, while the ripgrep walker matches each entry at any depth.

- Reader: docs
- Correction: Holds by reading both sides; not executed. Exact mechanism: ZL/src/gitignore.zig:712-724 sets `anchored = true` when the text starts with '/' or contains '/' anywhere (the trailing slash was cut off at 681-687); an anchored rule without wildcards goes into `anchored_literal_paths` (404-414) and is found only by `self.anchored_literal_paths.get(normalized_path)` (845-848, 903-907), an exact comparison with the whole path relative to the walk root (worker.zig:760 `relative_path = full[sh.root_prefix_len..]`). fff passes the entries unchanged (FS/src/walk/zlob.rs:66-72). The ripgrep side builds `!**/{dir}/` (FS/src/ignore.rs:73). Three precisions the readers did not make: (1) entries without a slash stay any-depth under zlob: node_modules, __pycache__, venv, .venv, .pub-cache, 'Program Files', 'Program Files (x86)'; (2) the eight entries under a dot name are unaffected in practice, because the hidden skip is on exactly when the list is on; (3) for a location '/' on macOS 'Library/Caches' matches the SYSTEM folder /Library/Caches and not /Users/<name>/Library/Caches. The upstream comment at FS/src/ignore.rs:85-86 calls the entries 'gitignore patterns for the walkers', and v0.11.0's zlob walker already passed them verbatim (UP tag v0.11.0, crates/fff-core/src/walk/zlob.rs:40-41), so root-relative matching looks intended for zlob builds; the any-depth form is the ripgrep build's own.
- Evidence: READ: FS/src/walk/zlob.rs:59-74; FS/src/ignore.rs:5-80. READ on web: ZL/src/gitignore.zig:404-414, 681-687, 712-724, 845-848, 903-907; zlob's test 'parse anchored patterns' at gitignore.zig:1280-1293. INFERRED: the combined effect on a real location.

### HOLDS: The hidden-file skip is applied before any rule, in the zlob walker and in fff's watcher check, so a ! rule cannot re-include a dot file or dot folder while the skip is on.

- Reader: docs
- Correction: None. Under the ripgrep walker a .ignore file could re-include hidden entries in a non-git location (comment at FS/src/walk/ripgrep.rs:90); under zlob nothing can except disable_git.
- Evidence: READ on web: ZL/src/walker/worker.zig:745 `if (!opts.include_hidden and name[0] == '.') return;`, which stands before the rule check at 764. READ: FS/src/walk/mod.rs:53-60 (any path component starting with '.' is ignored when skip_hidden), skip_hidden set from use_non_git_defaults at FS/src/walk/zlob.rs:206-210.

### HOLDS: A location counts as git when libgit2 finds a repository at or above its canonical path, not only when the location is itself a repository root.

- Reader: docs
- Correction: None. So a location inside any work tree (for instance a home folder that is itself a dotfiles repository) gets no hidden skip and no built-in list, with either walker.
- Evidence: READ: FS/src/scm/git/backend.rs:12-15 (`Repository::discover(path)`), FS/src/scm/backend.rs:54-71 (path canonicalised first; `if !physical.starts_with(&workspace.workdir) { return None; }`), FS/src/file_picker.rs:2345-2362.

### HOLDS: fff-search's own build script panics when the zlob feature is enabled and the command 'zig version' cannot be started, independent of zlob's prebuilt libraries; upstream main has the same script.

- Reader: docs
- Correction: Exact: FS/build.rs:19-26 `if std::env::var("CARGO_FEATURE_ZLOB").is_ok() { if !zig_available() { panic!("The `zlob` feature is enabled but Zig is not installed. ...") } }`; FS/build.rs:47-54 zig_available = `Command::new("zig").arg("version")...status().is_ok()`, which is true as soon as a program named zig can be started: neither its exit status nor its version is looked at. zlob's own build script does not call zig at all when it finds a prebuilt library (ZL/rust/build.rs:51-60 returns after printing the link lines). So in a normal fffinder build the only thing that needs `zig` is this probe. There is no environment variable that turns the probe off. Upstream never noticed because its CI installs Zig 0.17.1 before every build (UP .github/workflows/rust.yml:44-48), and its PR #1038 text even says prebuilt targets 'need no Zig'.
- Evidence: READ: FS/build.rs (whole file). Byte-compared with UP crates/fff-core/build.rs at 99e1ac59: identical. `command -v zig` on this Mac: not found. READ on web: https://github.com/dmtrKovalenko/fff/pull/1038 (body).

### HOLDS: zlob 1.8.4 links a prebuilt static library and needs Zig 0.17.1 or newer only for targets without one; prebuilt libraries exist for all six fffinder release targets.

- Reader: docs
- Correction: None. Useful for CI: ZLOB_BUILD=prebuilt makes zlob's build fail instead of falling back to a Zig compile (ZL/rust/build.rs:193-206, 223-224), which would prove that no Zig compile takes place. A prebuilt library is NOT used when ZLOB_ZIG_CPU is set or zlob's `prebuilt` feature is off (build.rs:213-221); fff-search depends on zlob with default features (FS/Cargo.toml:358-360), so it is on.
- Evidence: READ on web: ZL/rust/build.rs:51-74 and 187-230; ZL/rust/Cargo.toml:33-62; ZL/rust/prebuilt/apple|linux|windows/build.rs:1-13 (emit lib_dir = lib/<TARGET> when that folder exists); ZL/build.zig.zon:28 (minimum_zig_version 0.17.1). Published crate contents READ in the docs.rs source listings: zlob-prebuilt-apple 1.8.4 has lib/aarch64-apple-darwin/libzlob.a and lib/x86_64-apple-darwin/libzlob.a; zlob-prebuilt-linux 1.8.4 has lib/x86_64-unknown-linux-gnu/libzlob.a and lib/aarch64-unknown-linux-gnu/libzlob.a; zlob-prebuilt-windows 1.8.4 has lib/x86_64-pc-windows-msvc/zlob.lib and lib/aarch64-pc-windows-msvc/zlob.lib. fffinder's targets: dist-workspace.toml:13.

### HOLDS: Default features are ripgrep and libgit2; zlob enables dep:zlob, dep:globset and fff-query-parser/zlob; with both walker features on, zlob is used; with neither git feature the backend is Disabled.

- Reader: docs
- Correction: None. With the plan's `default-features = false, features = ["zlob", "libgit2"]` the ripgrep walker is not compiled. The `ignore` crate stays in fffinder's lock file anyway, because globwalk also depends on it (Cargo.lock).
- Evidence: READ: FS/Cargo.toml:28-47; FS/Cargo.toml.orig:49-69; FS/src/walk/mod.rs:11-19; FS/src/lib.rs:100-104 (compile_error when neither walker feature); FS/src/scm/backend.rs:13-23, 72-76.

### PARTLY: The zlob feature also switches the glob engine for query constraints and FilePicker::glob, and wildcard detection in the query parser, not only the walker.

- Reader: docs
- Correction: The glob engine: yes (see the walkers entry on routing). Wildcard detection: the function body switches to zlob::has_wildcards(s, ZlobFlags::RECOMMENDED) (fff-query-parser-0.12.1/src/glob_detect.rs:8-12), but it reports the same characters as the pure-Rust version, * ? [ {: zlob checks * ? [ always and { when BRACE is set, and RECOMMENDED contains BRACE and not EXTGLOB (ZL/src/pattern_context.zig:731-764; ZL/rust/src/lib.rs:225-230; ZL/rust/src/flags.rs:189-196). So detection does not change what counts as a glob; only the matcher changes.
- Evidence: READ: ~/.cargo/registry/src/index.crates.io-*/fff-query-parser-0.12.1/src/glob_detect.rs:1-18; FS/src/index/constraints.rs:151-168, 518-555, 575-606; FS/src/file_picker.rs:1608-1625. READ on web: the zlob files named.

### HOLDS: No pre-release newer than 0.12.1 changes the ignore options, the walkers, the built-in list, the feature table or the build script.

- Reader: docs
- Correction: Stronger than the reader had it: I byte-compared the pinned files with upstream main and they are identical: build.rs, src/ignore.rs, src/walk/zlob.rs, src/walk/ripgrep.rs, src/walk/mod.rs, src/file_picker.rs, src/scan.rs, src/index/constraints.rs, src/file_picker/layer_ops.rs, src/index/snapshot.rs. Main's workspace Cargo.toml still pins `zlob = { version = "=1.8.4" }`. The only core changes on main are the watcher's symlink fix (#1070, background_watcher.rs +20 -1) and dropping index.lock from the git-status triggers (#1068, scm/backend.rs).
- Evidence: READ on web: https://api.github.com/repos/dmtrKovalenko/fff/compare/a0ad633f...99e1ac59 (ahead_by 15; file list and the two patches); raw files at 99e1ac59 compared with cmp against FS; crates.io feature table of 0.12.2-nightly.99e1ac5 equals 0.12.1's.

### HOLDS: crates.io has 424 versions; newest 0.12.2-nightly.99e1ac5 (2026-12-29); stable 0.12.1 (2026-12-15), 0.12.0 (2026-12-14), 0.11.0 (2026-09-21); sixteen 0.12.2 nightlies. The ignore options first shipped in stable 0.12.0 (PR #988, merged 2026-11-05); 0.11.0 has none.

- Reader: docs
- Correction: None.
- Evidence: READ on web: https://crates.io/api/v1/crates/fff-search (num_versions 424; sixteen versions starting 0.12.2, dated 2026-12-14 to 2026-12-29); docs.rs .../fff-search/0.11.0/.../struct.FilePickerIgnoreOptions.html answers HTTP 404, the 0.12.0 and 0.12.1 pages HTTP 200; https://api.github.com/repos/dmtrKovalenko/fff/pulls/988 (merged true, merged_at 2026-11-05T05:49:16Z, 22 files, +672 -173).

### HOLDS: A rescan reuses the ignore options stored in the picker and never restarts the watcher, so changed rules need a new picker.

- Reader: docs
- Correction: None.
- Evidence: READ: FS/src/scan.rs:119-129 (`install_watcher: false, // the watcher is independent of rescan, it is not restarting EVER` at 124; `ignore_options: picker.ignore_options().clone()` at 126), 210 (git discovery with the same disable_git), 225-233 (walk with the same options), 316-349 (watcher created once, after the first scan, with a copy of the options).

### HOLDS: A saved snapshot stores no root path and no options, and the import_base documentation makes the caller responsible for checking that the ignore policy matches.

- Reader: docs
- Correction: Addition: the snapshot has a `label` field but it is pub(crate) with no public setter (FS/src/index/snapshot.rs:56, 78-80; only tests set it), so fffinder cannot write the rules into the snapshot itself. The key has to stay outside the file, as today, or in a file beside it.
- Evidence: READ: FS/src/index/snapshot.rs:17-48 (FORMAT *b"FFFRKYV4"; DiskSnapshot: format, indexable_count, chunks, indices, label, dirs, files; DiskFile: size, modified, parent, path, binary, language); FS/src/file_picker/layer_ops.rs:460-464 (doc: 'the caller checks that its file set and ignore policy match'). fffinder's key today: crates/fffinder-core/src/saved_index.rs:38-46 (root bytes plus the follow_symlinks flag).

### HOLDS: A walk that fails on the background scan thread is only logged; the caller gets no error and the index stays empty. zlob also skips unparsable rule lines silently.

- Reader: docs
- Correction: Precision: 'unparsable' means only these lines: empty, starting with #, nothing but spaces, a lone '!' or '/' (ZL/src/gitignore.zig:652, 665-672, 678, 686, 716). Every other text is taken as a rule, however odd. The walk as a whole can in practice only fail on out-of-memory: per-directory errors are dropped (ZL/src/walker/worker.zig:1386-1395 with no error callback, ZL/rust/src/walk.rs:321 `errfunc: None`). After a failed FIRST scan there is also no watcher, because run() returns before installing it.
- Evidence: READ: FS/src/scan.rs:225-239 (`error!(?e, "scan walk failed"); return;`), 316-349; FS/src/walk/zlob.rs:51-52, 71-73, 189-193. READ on web: ZL/src/gitignore.zig:395 (`parseLineWithSyntax(...) orelse continue`), ZL/src/walker/walker.zig:403-418 (extra rules parsed with GitIgnore.parse; only allocation can fail).

### HOLDS: The watcher can add at most 1024 files between scans; beyond that the picker refuses inserts and a full rescan is requested, throttled to one per 30 s, or one per 5 min for an index of 1,000,000 or more files outside a repository.

- Reader: docs
- Correction: None. The 5-minute pace applies only when both hold: no repository AND at least 1,000,000 live files. disable_git makes every location count as 'no repository'.
- Evidence: READ: FS/src/constants.rs:22, 25, 28-29, 32; FS/src/file_picker.rs:2004-2017; FS/src/rescan_throttle.rs:28-33; FS/src/watcher/background_watcher.rs:565-577, 680-687, 727-738; FS/src/shared.rs:216-256.

### HOLDS: The ignore crate used by the ripgrep walker defaults to require_git = true and parents = true, which fff does not change; zlob reads .gitignore files outside a repository too, and reads ancestors only with GITIGNORE_PARENTS, which fff does not set.

- Reader: docs
- Correction: None.
- Evidence: READ: ~/.cargo/registry/src/index.crates.io-*/ignore-0.4.35/src/dir.rs:838-848 (hidden true, parents true, require_git true); FS/src/walk/ripgrep.rs:23-32; FS/src/walk/zlob.rs:37-49 (the only flags ever set). READ on web: ZL/rust/src/walk.rs:32-41 ('Outside a repository, the walker still reads .gitignore files'), 68-74; ZL/src/walker/types.zig:231-237; ZL/src/walker/walker.zig:344-346; ZL/src/walker/worker.zig:1058-1062 (a .gitignore is read whether or not the folder is a repository).

### HOLDS: IGNORED_DIRS in 0.12.1 has 15 entries on every OS, plus .local/state off Windows, plus 14 Library/... entries on macOS, plus 6 on Windows; it is pub(crate) in a private module, so fffinder cannot read it from the library.

- Reader: walkers
- Correction: Addition, answering the reader's open question: the write-up is right that the list is the same in 0.11.0. src/ignore.rs at upstream tag v0.11.0 is byte-identical to the pinned file (136 lines, compared with cmp).
- Evidence: READ: FS/src/ignore.rs:5-65 (`pub(crate) const IGNORED_DIRS`), FS/src/lib.rs:166 (`mod ignore;`). READ on web: https://raw.githubusercontent.com/dmtrKovalenko/fff/v0.11.0/crates/fff-core/src/ignore.rs.

### HOLDS: The ripgrep walker applies the list only when the location is not in a git repository, as override globs !**/<entry>/ : directories only, any depth, highest precedence, so nothing can re-include them.

- Reader: walkers
- Correction: None.
- Evidence: READ: FS/src/ignore.rs:67-80 (`format!("!**/{dir}/")` at 73); FS/src/walk/ripgrep.rs:34-38; ignore-0.4.35/src/overrides.rs:97-110 (the match is inverted, so a '!' glob means ignore; with no whitelist glob an unmatched path is Match::None).

### HOLDS: [inferred] With only the walker switched, built-in entries that contain a slash are skipped only directly under the location root under zlob, while the ripgrep walker skips them at any depth; for a location of / or /Users the per-user Library/Caches, Containers, Application Support and Preferences become indexed.

- Reader: walkers
- Correction: Holds by reading; not executed. Two corrections of detail: (1) for '/', the entries still match the system folders /Library/Caches, /Library/Preferences, /Library/Application Support, /Library/Logs and so on; it is the per-user ones that come in; (2) fffinder's default location is the home folder (crates/fffinder-core/src/config.rs:474-476), where the Library entries keep matching; there the visible change is limited to nested build folders (target/debug, target/release, go/pkg/mod and the like below the top level) that no .gitignore of an enclosing repository excludes. 'Index Entire Disk' sets the single root '/' ('C:\\' on Windows): src/finder/dialogs.rs:432-433, 461-464. On Windows AppData/Local and AppData/Roaming behave like the Library entries.
- Evidence: READ: FS/src/walk/zlob.rs:59-74; FS/src/ignore.rs:73. READ on web: ZL/src/gitignore.zig:712-724, 845-848; ZL/src/walker/worker.zig:760-767. INFERRED: the list of folders that come in.

### HOLDS: [inferred] '!Library/Preferences' re-includes <root>/Library/Preferences (the negated literal replaces the built-in entry under the same hash-map key); '!node_modules' re-includes every node_modules at any depth; '!**/node_modules/' is rewritten to '!node_modules/'.

- Reader: walkers
- Correction: I traced the matcher line by line; it holds by reading and has not been run. Trace for a home-folder location with rules [built-ins..., '!Library/Preferences']: the line is parsed as negated (ZL/src/gitignore.zig:674-679), anchored because it has a slash (712-724), literal, not directory-only, so `anchored_literal_paths.put("Library/Preferences", {negated: true, index: j})` overwrites the built-in entry stored under the same key (404-414). In the walker the folder 'Library' matches nothing in the extra rules, is not hidden, and is descended. For the entry 'Preferences' the walker calls extra.gi.checkInode("Library/Preferences", "Preferences", true) (worker.zig:764-767); the negation path (gitignore.zig:880-932) finds the map entry at 903-907 and recordMatch sets ignored = false; worker.zig:770-771 then neither returns nor asks the on-disk rules, so the folder is reported and descended. Its children match no extra rule and fall through to the on-disk rules. The form with a trailing slash also works (the directory-only rule lands in anchored_literal_dirs and wins by its higher index, gitignore.zig:909-913, 956-961). The watcher gives the same answer for an event inside the folder (ZL/src/walker/ignore_rules.zig:116-134: a negated verdict on the ancestor 'Library/Preferences' continues, the file itself matches nothing). CONDITIONS, all of which the Settings text must carry: the location root must directly contain 'Library' (true for a home folder; false for /Users and /, where the built-in entry does not match in the first place); the location must not lie inside a git work tree and disable_git must be off (otherwise the list is not applied at all); the spelling must match byte for byte, including letter case; dot files inside the folder (for instance .GlobalPreferences.plist) stay out; a folder below a folder that stays excluded cannot be brought back.
- Evidence: READ on web: ZL/src/gitignore.zig:386-433, 649-782, 817-933, 956-968; ZL/src/walker/worker.zig:745-780; ZL/src/walker/ignore_rules.zig:104-135. '!**/node_modules/': gitignore.zig:702-710 drops a leading '**/' when no other slash follows. No test in zlob or fff that I read exercises a negation of an entry of fff's built-in list.

### HOLDS: A negation cannot re-include anything below a directory that stays excluded, because an excluded directory is not descended.

- Reader: walkers
- Correction: None. The watcher query enforces the same: an ignored ancestor returns 'ignored' before the path itself is looked at (ZL/src/walker/ignore_rules.zig:116-130).
- Evidence: READ on web: ZL/src/walker/worker.zig:770-771 (return before the entry is reported or queued), ZL/src/gitignore.zig:1347-1349 (test comment: '!build/keep/ cannot re-include anything once build/ has excluded the parent').

### HOLDS: zlob's ignore matching is byte-exact and always case-sensitive, also on case-insensitive volumes.

- Reader: walkers
- Correction: None. It also means no Unicode normalisation: a rule typed in composed form does not match a name stored decomposed.
- Evidence: READ on web: ZL/rust/tests/git_compat_known_gaps.rs:32-72 ('matching is always case-sensitive unlike git has a setting for it'); the literal lookups in ZL/src/gitignore.zig:829-849 are hash-map gets and mem.eql.

### HOLDS: disable_git makes discover_scm return None, adds SKIP_GITIGNORE | NO_GIT_EXCLUDE | NO_GIT_GLOBAL, and, because use_non_git_defaults becomes false, also drops SKIP_HIDDEN and IGNORED_DIRS, for repositories and non-repositories alike; entries named .git are still skipped and .ignore files still apply. disable_ignore_files only adds SKIP_DOT_IGNORE.

- Reader: walkers
- Correction: This is the full answer to 'what does disable_git do on a location that is not a git repository': (1) no git discovery (it found nothing anyway); (2) dot files and dot folders are indexed, at every depth; (3) the whole built-in list is dropped, including the fourteen Library folders; (4) every .gitignore is skipped, in every repository below the location too, and so are info/exclude and the global excludes file, so build output and dependency folders of every project under the location come in; (5) .ignore files still apply unless the second switch is set; (6) extra_ignore rules still apply; (7) folders and files named .git are still left out (FS/src/walk/zlob.rs:95-98, 151-153, and zlob's own skip_git_dir); (8) symbolic links are still not indexed unless Follow symlinks is on (zlob.rs:111-137); (9) git status and git recency are off for the location (README line 761; FS/src/scan.rs:210); (10) the watcher no longer rescans on .gitignore changes (FS/src/watcher/background_watcher.rs:473) and still drops events inside any .git folder (background_watcher.rs:502-510 with FS/src/scm/mod.rs:84-88, which falls back to the name '.git' when there is no backend). The write-up's 'everything but .git is indexed' is therefore too strong by points 5, 6 and 8.
- Evidence: READ: FS/src/file_picker.rs:2345-2352; FS/src/walk/zlob.rs:36-49, 59-74, 95-98, 111-137, 151-153; the upstream test FS/src/walk/mod.rs:398-465 expects from-gitignore, from-exclude and from-global to appear and from-dot (named in .ignore) and .git/ to stay out. READ on web: ZL/src/c_lib.zig:719-726; ZL/src/walker/worker.zig:675-676, 762.

### HOLDS: [inferred] The zlob walker never sets GITIGNORE_PARENTS, so ignore files above the location are not read; the ignore crate reads them.

- Reader: walkers
- Correction: Holds by reading; not executed. It bites where a location, or one of fffinder's temporary indexes (engine.rs:1244-1276 starts one for a folder that no location covers), is a subfolder of a repository: under zlob the repository root's .gitignore no longer applies to it. Upstream PR #991 names the neighbouring gap itself: 'The zlob walker does not read the exclude files when the walk root is below the worktree root.'
- Evidence: READ: FS/src/walk/zlob.rs:37-49. READ on web: ZL/src/walker/walker.zig:344-346 (`if (options.respect_git and options.gitignore_parents) try worker.loadParentIgnoreRules(&sh);`); https://api.github.com/repos/dmtrKovalenko/fff/pulls/991 (body). ignore-0.4.35/src/dir.rs:842 (parents: true).

### HOLDS: Under ripgrep every glob is a globset matcher; under zlob a glob goes to zlob with RECOMMENDED|PERIOD|MATCH_BASENAME unless needs_globset() routes it to globset (it has a '/' and either a '{' or no ** segment, or it contains one of four special bracket classes). The same functions serve watch-subscription globs.

- Reader: walkers
- Correction: Exact, and this answers 'does switching the feature change how globs in a search query match': yes. Under the zlob feature every glob without a slash (*.pdf, *.textClipping, *.{rs,toml}) and every glob with a slash that has a '**' segment and no '{' goes to zlob's matcher instead of globset. fffinder's own patterns are affected: folder_glob builds '<folder>/**' for Search Only in a folder (crates/fffinder-core/src/engine.rs:3869-3882), which goes to zlob unless the folder name contains {, } or a backslash (those become [{], [}], [\\] and route to globset); names containing *, ?, [ or ] become [*], [?], [[], []] and are matched by zlob. '**/*.app/Contents/Info.plist' (engine.rs:4960, terminals.rs:318) also goes to zlob. I read the routing, not the matcher, so whether zlob and globset agree on these patterns is unproven.
- Evidence: READ: FS/src/index/constraints.rs:151-168 (GLOB_FLAGS), 383-418, 518-555, 575-589 (needs_globset), 593-606 (compile_globset: literal_separator(true), '**/' prefix for slash-free patterns); FS/src/file_picker.rs:1608-1625 (FilePicker::glob is a Constraint::Glob); FS/src/watcher/watch.rs:2, 94, 173, 206, 230. zlob's compile and match code has no use of the TILDE flag (no 'tilde' in ZL/src/compiled_pattern.zig or ZL/src/path_matcher.zig), so a pattern starting with ~ is not expanded.

### HOLDS: On Windows the ignore crate treats the HIDDEN file attribute as hidden while zlob looks at the dot-name only, and zlob does not descend directory symlinks or junctions on Windows.

- Reader: walkers
- Correction: Precision: zlob treats only the symlink and mount-point (junction) reparse tags as links; cloud placeholders such as OneDrive folders are ordinary folders to it (ZL/src/walker/scan_windows.zig:32-36, 138-146), so those are still walked.
- Evidence: READ: ignore-0.4.35/src/pathutil.rs (is_hidden_path and is_hidden_entry check file_attributes on Windows). READ on web: ZL/src/walker/worker.zig:745, 1343-1345 ('reparse-point targets are never descended'); ZL/src/walker/types.zig:225-227 ('Not supported by the Windows ntdll backend').

### HOLDS: Only new_with_shared_state_and_ignore_options accepts ignore options; no test in the pinned crate exercises extra_ignore or disable_ignore_files.

- Reader: walkers
- Correction: None. The only test with non-default options is disable_git_skips_every_git_ignore_source (FS/src/walk/mod.rs:398-465), at walker level and inside a repository. fffinder would be exercising extra_ignore, the '!' re-inclusion of a built-in entry, disable_git on a non-repository and the watcher under all of these without any upstream Rust test behind it.
- Evidence: READ: grep over all .rs files of FS (src, tests, benches) for extra_ignore, disable_git, disable_ignore_files, ignore_options: matches only in src, none in tests/ or benches/.

### HOLDS: With both features enabled the zlob walker is used; both walkers drop per-directory errors silently; walk_filesystem sorts the walker's output; fff passes the indexing pool's thread count and zlob treats it as an upper bound (pool of 8 on macOS, at most 6 workers unless I/O-bound).

- Reader: walkers
- Correction: None.
- Evidence: READ: FS/src/walk/mod.rs:11-19; FS/src/walk/ripgrep.rs:52-54; FS/src/file_picker.rs:2388-2389, 2406-2420; FS/src/parallelism.rs (background_thread_count: half the cores, at least 2). READ on web: ZL/src/walker/walker.zig:231-262; ZL/src/walker/worker.zig:53-60.

### HOLDS: Under the zlob walker the watcher's filter asks the rule object kept from the last walk: a hidden-component test first when skip_hidden is set, then zlob's rules. IgnoreFilter is given only disable_git; without a rule object it falls back to libgit2, to 'not ignored' under disable_git, and otherwise to a substring match over IGNORED_DIRS that knows nothing of extra_ignore.

- Reader: watcher
- Correction: Addition that settles the reader's open question by reading: under zlob the rule object is ALWAYS present after a successful walk. zlob's run() always allocates and returns the rules (ZL/src/walker/walker.zig:99-110; ZL/src/c_lib.zig:816-818), so WalkerOutcomeRules::rules() is Some, and FS/src/walk/zlob.rs:206-210 therefore always yields Some. The doc comments that say otherwise (FS/src/file_picker.rs:820-823 'None when ... no ignore files were present'; ZL/rust/src/walk.rs:580-581) do not match the code. So on a zlob build the three fallbacks in IgnoreFilter (FS/src/watcher/background_watcher.rs:1053-1062) are not reached for a picker that has walked; the watcher's answer is zlob's, for repositories too (today, on the ripgrep build, a repository's watcher asks libgit2: ripgrep.rs:91 gives rules only when backend.is_none()). The write-up's pointer 'background_watcher.rs:1025-1060 takes the options into account' is therefore only the fallback; extra_ignore reaches the watcher through the rule object.
- Evidence: READ: FS/src/walk/mod.rs:28-64; FS/src/file_picker.rs:820-826, 2404, 2503; FS/src/watcher/background_watcher.rs:388-400, 1019-1064. READ on web: the zlob files named. Not run.

### PARTLY: Do the watcher and rescans follow the same rules as the first scan? (the reader's facts: options stored in the picker and copied for every rescan; the watcher keeps its own copy and is never restarted; a changed .gitignore or .ignore in a folder that is not ignored asks for a full rescan; a new directory is walked from itself when extra_ignore is empty and from the location root with a scope when it is not)

- Reader: watcher
- Correction: Rescans: yes, exactly the same options (FS/src/scan.rs:126, 210, 225-233). Watcher: yes for single files, by reading: each batch re-reads the rule object of the latest completed walk (background_watcher.rs:391-394) and applies the hidden test and zlob's rules, which include the extra rules. Exceptions I found by reading: (1) [inferred] with an EMPTY extra_ignore a new directory is walked from itself (background_watcher.rs:879-884), so under zlob the built-in entries with a slash are anchored at that new directory: a folder moved or created at <root>/x that holds x/target/debug or x/Library/Caches has those subfolders skipped by this walk, although the next full scan keeps them (they are only excluded at the location root). The second filter at 902-912 cannot add files back. With a non-empty extra_ignore the walk starts at the location root with a scope and is consistent. (2) The public FilePicker::handle_create_or_modify and add_new_file apply no rule at all (FS/src/file_picker.rs:1940-1949, 1999-2002, 2019-2051); anything fffinder adds that way against the rules vanishes at the next rescan. (3) In 0.12.1, with Follow symlinks off, the watcher still indexes the target of a newly created link (#980, fixed on main only, PR #1070). (4) After an ignore-file change a throttled rescan leaves the old rule object in use until the next admitted rescan (background_watcher.rs:489-495). (5) The watcher only exists after the first scan and its post-scan work have ended (scan.rs:316-349). Upstream had a scan/watcher split of exactly this kind in 0.11.0 (#972, hidden folders, fixed by #973 before 0.12.0), so parity for re-included folders deserves its own tests.
- Evidence: READ: FS/src/scan.rs:119-129, 210, 225-233, 253-255, 316-349; FS/src/watcher/background_watcher.rs:388-400, 470-495, 536-562, 860-994, 1019-1064; FS/src/walk/zlob.rs:99-107. READ on web: https://api.github.com/repos/dmtrKovalenko/fff/issues/972 and /973, /980, /pulls/1070. Not run.

### HOLDS: zlob's rules query does an lstat and reports a path it cannot stat as ignored; zlob treats an ignore line with an inner slash as anchored and compares it with the whole walk-root-relative path.

- Reader: watcher
- Correction: None. On macOS a path in a folder the app may not read (no Full Disk Access) therefore looks 'ignored' to the watcher; nothing is logged.
- Evidence: READ on web: ZL/src/walker/ignore_rules.zig:45-102 ('Returns true if the path needs to be ignored or not accessible'; `const is_dir = lstatIsDir(abs_z) orelse return true;` at 97-98); ZL/rust/src/walk.rs:485-497.

### HOLDS: [inferred] Under zlob the multi-segment built-ins (Library/..., target/debug, go/pkg/mod, ...) apply only directly under the location root, while today's ripgrep walker applies every built-in at any depth.

- Reader: watcher
- Correction: Holds by reading (see the docs and walkers entries). The reader's example list includes .cargo/registry; that and the seven other dot entries (.venv, .rustup/toolchains, .gradle/caches, .m2/repository, .npm/_cacache, .pub-cache, .local/state) are not indexed for /Users or / either way, because the hidden skip excludes them before any rule.
- Evidence: READ: FS/src/ignore.rs:67-80; FS/src/walk/zlob.rs:36-46, 59-74. READ on web: ZL/src/gitignore.zig:712-724; ZL/src/walker/worker.zig:745.

### HOLDS: There is no public way to ask whether a path is ignored and no setter for the ignore options.

- Reader: watcher
- Correction: None. Consequence: fffinder cannot ask the library whether a rule typed in Settings has any effect; it can only look at the index after the scan.
- Evidence: READ: FS/src/file_picker.rs:820-826 (`pub(crate) fn ignore_rules`), 848-851.

### HOLDS: On macOS and Windows the watcher registers one recursive watch on the location root, and events from skipped folders are delivered and dropped in the handler; on Linux one watch per indexed directory. The watcher may add at most 1024 files between scans, a batch of more than 4096 paths asks for a rescan, watcher rescans are throttled, and an overflow while a new directory is indexed starts an explicit, unthrottled rescan. A rescan with the content index on rebuilds the whole bigram index.

- Reader: watcher
- Correction: Addition for the cost estimate: with the content index OFF, which is fffinder's default (crates/fffinder-core/src/config.rs:377), every scan is followed by a serial pass that opens every non-empty file of at most 10 MiB that the previous index had not already read as unchanged text (FS/src/scan.rs:427-437; FS/src/index/bigram_filter.rs:1288-1323; open upstream as #1049). Re-including Library/Caches, Containers or node_modules multiplies that work on the first scan.
- Evidence: READ: FS/src/watcher/background_watcher.rs:50, 84-98, 252-332, 536-562, 565-577, 680-687, 727-738, 941-967; FS/src/constants.rs:5, 22-32; FS/src/shared.rs:181-184, 216-256; FS/src/scan.rs:391-437. The notify defaults the reader quotes (FSEvents latency zero) I did not re-read; the CORE event mask I did (notify-types-2.3.1/src/event.rs:343).

### HOLDS: fffinder's engine starts every index with default rules, keeps an index by path equality, drops nested locations, lets the covering location answer a scoped search, and keys saved indexes by root path and the symlink flag only. The frecency and query databases are keyed by path hashes; no option enters a key.

- Reader: watcher
- Correction: None.
- Evidence: READ: crates/fffinder-core/src/engine.rs:81-102 (FilePicker::new_with_shared_state at 88), 300-316 (picker_options), 846-857 (`indexes.roots.iter().find(|r| &r.path == root)` at 853), 1244-1276, 4318-4332; crates/fffinder-core/src/saved_index.rs:38-46, 136-160 (FilePicker::new_from_snapshot at 148, after pause_git_status). FS/src/dbs/frecency.rs:227-243; FS/src/dbs/query_tracker.rs:144-163.

### HOLDS: fff-search 0.12.1 pins zlob at exactly 1.8.4 as an optional dependency; its build script aborts when feature zlob is on and no process named zig can be spawned, checking neither exit status nor version; no zig is on PATH on the owner's Mac and the GitHub runner images list no Zig.

- Reader: zlob-and-issues
- Correction: None. This also settles the docs reader's open question 'is any Zig version enough': for fff-search's probe, yes, anything named zig that starts. A real Zig of 0.17.1 or newer is only needed when zlob has to compile from source.
- Evidence: READ: FS/Cargo.toml:358-360 (`version = "=1.8.4"`, optional); FS/build.rs:19-26, 47-54. `command -v zig` here: not found. READ on web: the README files of actions/runner-images (Ubuntu2204, Ubuntu2404, macos-15-arm64, macos-15, Windows2022, Windows2025) have 0 lines mentioning zig. fffinder's CI installs none: .github/workflows/ci.yml:14-34.

### PARTLY: zlob 1.8.4 is MIT, 245,950 bytes, rust-version 1.85, edition 2024, with bitflags as its only normal dependency; published 2026-12-14 by trusted publishing; 14,300 lines of Zig and 3,624 of Rust.

- Reader: zlob-and-issues
- Correction: MIT, rust-version 1.85 and edition 2024: read and correct. 'bitflags as its only normal dependency' is not exact: with its default feature `prebuilt` zlob also depends on the target's zlob-prebuilt-* crate (apple, linux, windows, android, bsd; ZL/rust/Cargo.toml:36-62), so fffinder's lock file gains those entries and each build links a static library that was built in the zlob author's CI and shipped through crates.io (zlob-prebuilt-apple 1.8.4: 1,334,144 bytes; -linux: 5,265,072; -windows: 1,548,554; all created 2026-12-14). Crate size, line counts and the trusted-publishing record I did not re-read.
- Evidence: READ on web: ZL/rust/Cargo.toml:1-62; https://crates.io/api/v1/crates/zlob-prebuilt-apple/1.8.4, .../zlob-prebuilt-linux/1.8.4, .../zlob-prebuilt-windows/1.8.4.

### HOLDS: release.yml is generated by dist 0.33.1; dist offers github-build-setup (since 0.20.0, experimental) and [dist.dependencies.homebrew|apt|chocolatey]; hand edits need allow-dirty = ["ci"]. fffinder releases six targets.

- Reader: zlob-and-issues
- Correction: The part about each target building on a runner of its own triple I only half re-read (targets at dist-workspace.toml:13, two custom runners at 21-24; the job labels of an Actions run were not re-read). It does not matter for the prebuilt library, which is chosen by TARGET, nor for the zig probe, which runs on the build host in any case.
- Evidence: READ: dist-workspace.toml:7, 13, 21-24, 27-37; .github/workflows/release.yml:1. READ on web: https://axodotdev.github.io/cargo-dist/book/reference/config.html (github-build-setup: since 0.20.0, marked experimental, 'a yaml array of steps' run before dist build; allow-dirty; dependencies).

### HOLDS: #530 is open (triaged, feature-request, five comments); PR #988 merged 2026-11-05 with 22 files; #982 and #874 are fff issues, both closed as completed on 2026-11-05 by PR #991 (zlob 1.8.0), which names two remaining gaps; regression tests are in the pinned 0.12.1.

- Reader: zlob-and-issues
- Correction: None. The plan's step 'the zlob-side bugs named in the fff issue thread (#982, #874) have to be looked at first' has nothing left to look at.
- Evidence: READ on web: api.github.com/repos/dmtrKovalenko/fff/issues/530 (open, by fdncred, labels triaged and feature-request, 5 comments), /issues/982 and /issues/874 (closed, completed, 2026-11-05), /pulls/988 and /pulls/991 (merged; #991's note 'Two gaps remain'). READ: FS/src/walk/mod.rs:273-342 (honors_git_info_exclude, #982) and 344-396 (honors_git_excludes_file_with_git_precedence, #874).

### PARTLY: zlob is the backend fff's author ships and tests (the test job runs the workspace with the zlob feature on Linux, macOS and Windows); #915, #786, #1049, #1051, #885, #690 are open; the fix for #980 was merged 2026-12-29, after 0.12.1.

- Reader: zlob-and-issues
- Correction: The states are as the reader says (all six open; #980 closed 2026-12-29 by PR #1070; main is 15 commits ahead). The CI claim is right and has a detail that matters here: upstream installs Zig 0.17.1 and sets MACOSX_DEPLOYMENT_TARGET 13 'to avoid linker warnings' before it builds. Not confirmed: the reader's description of #690 as 'rescan storms on large non-repository folders'; its title is 'tons of full rescans while tracked repo files are barely changed', and I did not read the thread. Not re-read: the owner's comment on #915, the zlob repository's issue count, and what upstream fdncred/fffinder has planned.
- Evidence: READ on web: api.github.com/repos/dmtrKovalenko/fff/issues/915, 786, 1049, 1051, 885, 690, 980 and /pulls/1070; UP .github/workflows/rust.yml:17-19, 37, 44-48, 67 (`cargo test --locked --no-default-features --features zlob --workspace ...`).

### PARTLY: The zlob feature also changes query glob matching and wildcard detection; patterns with a slash but no ** segment, or with braces, still go to globset. The docs.rs front page says Zig v0.16.0 while the crate README and zlob say 0.17.1.

- Reader: zlob-and-issues
- Correction: Glob matching: yes. 'or with braces' is too wide: braces send a pattern to globset only when it also contains a slash (FS/src/index/constraints.rs:576-581); '*.{rs,toml}' goes to zlob. Wildcard detection gives the same result in both builds (see the docs entry). The Zig version disagreement is as stated: FS/src/lib.rs:9 says 'zig v0.16.0', FS/README.md:6 says 'v0.17.1 or newer', ZL/rust/README.md:5-9 says no Zig is needed with a prebuilt library and 0.17.1 or newer otherwise.
- Evidence: READ: the files named.

### UNPROVEN: Reader statements I did not re-check against a source

- Reader: all
- Correction: Not re-read by me, so neither confirmed nor refuted: binary and large files being indexed by name and left out only of content search (docs); the notify debouncer details beyond the 50 ms timeout and the CORE mask (watcher); zlob's crate size, line counts and trusted-publishing record, the count of 31 target triples, zlob's open-issue count, and the state of upstream fdncred/fffinder (zlob-and-issues); the dist job labels of one Actions run; the macOS deployment target and the glibc floor of the prebuilt libraries (nobody found them). None of these decides a step of the plan except the last, which is listed under what is missing.
- Evidence: No source opened for these.

