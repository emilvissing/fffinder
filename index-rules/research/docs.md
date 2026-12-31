# The fff-search documentation

Research for `briefs/index-rules-per-location.json`, read-only, 30 Dec 2026, on the owner's Mac. Reader: `read:docs`. Nothing here was built or run.

## Key facts

- **docs.rs 'latest' for fff-search is 0.12.1, the pinned version; it is not a pre-release.**
  - Basis: read-on-web. Evidence: https://docs.rs/fff-search/latest/fff_search/ (header links to the feature flags of fff-search-0.12.1); crates.io API https://crates.io/api/v1/crates/fff-search reports default_version 0.12.1 and max_stable_version 0.12.1
- **FilePickerIgnoreOptions has exactly three public fields: extra_ignore: Arc<[String]>, disable_git: bool, disable_ignore_files: bool. It derives Clone, Debug, Default and is not non_exhaustive. Its rustdoc names the zlob requirement only on extra_ignore.**
  - Basis: read-in-docs. Evidence: ~/.cargo/registry/src/index.crates.io-*/fff-search-0.12.1/src/file_picker.rs:699-708; https://docs.rs/fff-search/0.12.1/fff_search/file_picker/struct.FilePickerIgnoreOptions.html
- **FilePicker::new_with_shared_state_and_ignore_options(shared_picker, shared_frecency, options, ignore_options) -> Result<(), Error> is the only public way to set ignore options. new, new_with_shared_state and new_from_snapshot use the defaults, and there is no setter.**
  - Basis: read-in-source. Evidence: ~/.cargo/registry/src/index.crates.io-*/fff-search-0.12.1/src/file_picker.rs:1066-1068, 1140-1151, 1154-1159, 848-851; src/file_picker/layer_ops.rs:431-440 (Default::default() at line 438)
- **On a build without the zlob feature the constructor returns Error::WalkFailed when extra_ignore is non-empty or either flag is set; a NUL byte in a rule is refused on every build. These checks run before any state changes.**
  - Basis: read-in-source. Evidence: ~/.cargo/registry/src/index.crates.io-*/fff-search-0.12.1/src/file_picker.rs:1160-1177 (cfg!(feature = zlob) tests), picker creation only at 1179-1183
- **The ripgrep walker ignores the options entirely: its parameters are named _ignore_options and _scope and are never read.**
  - Basis: read-in-source. Evidence: ~/.cargo/registry/src/index.crates.io-*/fff-search-0.12.1/src/walk/ripgrep.rs:14-38
- **In the zlob walker the hidden-file skip and the built-in list apply only when no repository was found and disable_git is false; disable_git adds SKIP_GITIGNORE, NO_GIT_EXCLUDE and NO_GIT_GLOBAL; disable_ignore_files adds SKIP_DOT_IGNORE; the rule document is the built-in list followed by extra_ignore.**
  - Basis: read-in-source. Evidence: ~/.cargo/registry/src/index.crates.io-*/fff-search-0.12.1/src/walk/zlob.rs:36-49 and 59-74
- **The fff README states that a leading ! in extraIgnore re-includes a path, that ignored parent directories must be re-included too, that the rules are relative to basePath and applied ahead of the ignore files on disk, and that the option works through zlob.**
  - Basis: read-on-web. Evidence: https://github.com/dmtrKovalenko/fff/blob/99e1ac5934fc1557d32e106a6018d738b70d8316/README.md#L755 (the sentence is quoted once in the digest, section 2.3); also packages/fff-node/src/fff-api.ts lines 48-49
- **The README describes disableGit as skipping Git discovery, status, ranking and Git ignore rules, with a scan that then includes hidden files and skips .git; disableIgnoreFiles skips .ignore rules independently; both need zlob.**
  - Basis: read-on-web. Evidence: https://github.com/dmtrKovalenko/fff/blob/99e1ac5934fc1557d32e106a6018d738b70d8316/README.md#L761; crates/fff-c/include/fff.h lines 140-151 marks all three fields as requiring zlob
- **In zlob 1.8.4 the extra rule document is consulted before every discovered ignore file and its verdict is final in both directions; inside a document the last matching line wins.**
  - Basis: read-on-web. Evidence: https://github.com/dmtrKovalenko/zlob/blob/v1.8.4/src/walker/worker.zig#L764-L780 ; https://github.com/dmtrKovalenko/zlob/blob/v1.8.4/src/gitignore.zig#L956-L961 ; https://github.com/dmtrKovalenko/zlob/blob/v1.8.4/include/zlob.h#L414-L420
- **zlob anchors every rule that contains a slash other than a trailing one to the walk root, so under the zlob walker the built-in entries with a slash (target/debug, Library/Preferences, AppData/Local and so on) match only directly under the location root, while the ripgrep walker matches each entry at any depth.**
  - Basis: inferred. Evidence: https://github.com/dmtrKovalenko/zlob/blob/v1.8.4/src/gitignore.zig#L712-L724 and its test at #L1280-L1293; fff passes the entries verbatim at ~/.cargo/registry/src/index.crates.io-*/fff-search-0.12.1/src/walk/zlob.rs:60-73; ripgrep form '!**/{dir}/' at src/ignore.rs:67-80. Combination not run.
- **The hidden-file skip is applied before any rule, in the zlob walker and in fff's watcher check, so a ! rule cannot re-include a dot file or dot folder while the skip is on.**
  - Basis: read-in-source. Evidence: https://github.com/dmtrKovalenko/zlob/blob/v1.8.4/src/walker/worker.zig#L745 (before the rule check at L764); ~/.cargo/registry/src/index.crates.io-*/fff-search-0.12.1/src/walk/mod.rs:53-60
- **A location counts as git when libgit2 finds a repository at or above its canonical path, not only when the location is itself a repository root.**
  - Basis: read-in-source. Evidence: ~/.cargo/registry/src/index.crates.io-*/fff-search-0.12.1/src/scm/git/backend.rs:12-14 (Repository::discover); src/scm/backend.rs:54-71; doc of FilePicker::git_root at src/file_picker.rs:897-901
- **fff-search's own build script panics when the zlob feature is enabled and the command 'zig version' cannot be started, independent of zlob's prebuilt libraries. Upstream main has the same script.**
  - Basis: read-in-source. Evidence: ~/.cargo/registry/src/index.crates.io-*/fff-search-0.12.1/build.rs:19-26 and 47-54; https://github.com/dmtrKovalenko/fff/blob/99e1ac5934fc1557d32e106a6018d738b70d8316/crates/fff-core/build.rs#L19-L26 ; 'which zig' on this Mac finds nothing
- **zlob 1.8.4 links a prebuilt static library and needs Zig 0.17.1 or newer only for targets without one; prebuilt libraries exist for all six fffinder release targets.**
  - Basis: read-on-web. Evidence: https://docs.rs/crate/zlob/1.8.4 (README, Requirements); https://github.com/dmtrKovalenko/zlob/blob/v1.8.4/rust/build.rs#L51-L74 ; source listings https://docs.rs/crate/zlob-prebuilt-apple/1.8.4/source/lib/ , https://docs.rs/crate/zlob-prebuilt-linux/1.8.4/source/lib/ , https://docs.rs/crate/zlob-prebuilt-windows/1.8.4/source/lib/ ; dist-workspace.toml:13
- **Default features are ripgrep and libgit2; zlob enables dep:zlob, dep:globset and fff-query-parser/zlob; with both walker features on, zlob is used; with neither git feature the backend is Disabled and no location is a repository.**
  - Basis: read-in-source. Evidence: ~/.cargo/registry/src/index.crates.io-*/fff-search-0.12.1/Cargo.toml.orig:49-69; src/walk/mod.rs:11-19; src/scm/backend.rs:13-23 and 72-76; https://docs.rs/crate/fff-search/0.12.1/features
- **The zlob feature also switches the glob engine for query constraints and FilePicker::glob, and wildcard detection in the query parser, not only the walker.**
  - Basis: read-in-source. Evidence: ~/.cargo/registry/src/index.crates.io-*/fff-search-0.12.1/src/index/constraints.rs:151-166, 383-420, 518-545; ~/.cargo/registry/src/index.crates.io-*/fff-query-parser-0.12.1/src/glob_detect.rs:8-18
- **No pre-release newer than 0.12.1 changes the ignore options, the walkers, the built-in list, the feature table or the build script.**
  - Basis: read-on-web. Evidence: https://api.github.com/repos/dmtrKovalenko/fff/compare/a0ad633f6a2657752dab89b4819249a3115faaf6...99e1ac5934fc1557d32e106a6018d738b70d8316 (15 commits; core files changed: definition/mod.rs, definition/parser.rs, scm/backend.rs, watcher/background_watcher.rs, watcher/rescan_tests.rs); docs.rs text of FilePickerIgnoreOptions identical for 0.12.1 and 0.12.2-nightly.99e1ac5
- **crates.io has 424 versions; newest is 0.12.2-nightly.99e1ac5 (2026-12-29), stable ones are 0.12.1 (2026-12-15), 0.12.0 (2026-12-14), 0.11.0 (2026-09-21); sixteen 0.12.2-nightly builds exist, dated 2026-12-14 to 2026-12-29.**
  - Basis: read-on-web. Evidence: https://crates.io/api/v1/crates/fff-search (versions array, created_at)
- **The ignore options first shipped in stable 0.12.0 (PR #988, merged 2026-11-05); 0.11.0 has no FilePickerIgnoreOptions.**
  - Basis: read-on-web. Evidence: https://github.com/dmtrKovalenko/fff/pull/988 ; https://docs.rs/fff-search/0.11.0/fff_search/file_picker/struct.FilePickerIgnoreOptions.html returns 404 while the 0.12.0 page exists; release notes https://github.com/dmtrKovalenko/fff/releases/tag/v0.12.0
- **A rescan reuses the ignore options stored in the picker and never restarts the watcher, so changed rules need a new picker.**
  - Basis: read-in-source. Evidence: ~/.cargo/registry/src/index.crates.io-*/fff-search-0.12.1/src/scan.rs:119-129 (ignore_options cloned from the picker at 126; watcher comment at 124)
- **A saved snapshot stores no root path and no options (format tag FFFRKYV4, paths, sizes, mtimes, binary flag, language), and the import_base documentation makes the caller responsible for checking that the ignore policy matches.**
  - Basis: read-in-source. Evidence: ~/.cargo/registry/src/index.crates.io-*/fff-search-0.12.1/src/index/snapshot.rs:17-48; src/file_picker/layer_ops.rs:460-464; https://docs.rs/fff-search/0.12.1/fff_search/file_picker/struct.FilePicker.html (import_base)
- **A walk that fails on the background scan thread is only logged; the caller gets no error and the index stays empty. zlob also skips unparsable rule lines silently.**
  - Basis: read-in-source. Evidence: ~/.cargo/registry/src/index.crates.io-*/fff-search-0.12.1/src/scan.rs:225-239; https://github.com/dmtrKovalenko/zlob/blob/v1.8.4/src/gitignore.zig#L395
- **The watcher can add at most 1024 files between scans (MAX_OVERFLOW_FILES); beyond that the picker refuses inserts and a full rescan is requested, throttled to one per 30 s, or one per 5 min for an index of 1,000,000 or more files outside a repository.**
  - Basis: read-in-source. Evidence: ~/.cargo/registry/src/index.crates.io-*/fff-search-0.12.1/src/constants.rs:22-32; src/file_picker.rs:2004-2017; src/rescan_throttle.rs:28-33; src/watcher/background_watcher.rs:729-731
- **The ignore crate used by the ripgrep walker defaults to require_git = true and parents = true, which fff does not change; zlob's documentation says it reads .gitignore files outside a repository too, and it reads ancestors only with GITIGNORE_PARENTS, which fff does not set.**
  - Basis: read-in-source. Evidence: ~/.cargo/registry/src/index.crates.io-*/ignore-0.4.35/src/dir.rs:839-849; fff-search-0.12.1/src/walk/ripgrep.rs:23-32; https://docs.rs/zlob/1.8.4/zlob/walk/struct.WalkFlags.html (GITIGNORE, GITIGNORE_PARENTS); fff-search-0.12.1/src/walk/zlob.rs:37-49
- **Binary files and large files are in the index and found by name; they are only left out of the content index (binary, empty, or over 2 MiB) and of grep (binary, or over max_file_size, default 10 MiB).**
  - Basis: read-in-source. Evidence: ~/.cargo/registry/src/index.crates.io-*/fff-search-0.12.1/src/file_picker.rs:2728-2730; src/grep/prefilter.rs:140-141; src/grep/types.rs:155; src/constants.rs:5-9

## Where the write-up is wrong or incomplete

- Zig: the write-up says Zig is needed only when zlob has no prebuilt library. fff-search 0.12.1's own build script panics whenever the zlob feature is on and 'zig version' cannot be started (build.rs:19-26), so every build machine needs a zig program on the PATH. This Mac has none, and fffinder's CI on three systems installs none. The documentation itself disagrees in three places (docs.rs crate page: Zig 0.16.0; crate README: 0.17.1 or newer; zlob README: no Zig needed).
- The built-in folder list is treated as one fixed behaviour. Under zlob its entries are plain gitignore lines, and zlob anchors every line with a slash to the location root; today's ripgrep walker matches each entry at any depth. So the walker switch alone changes the index: a location above the home folder (/ or /Users) stops excluding the users' Library folders, AppData/Local and nested target/debug folders. Inferred from the sources of both sides, not run.
- The test plan offers target/debug as a folder that serves on every system. Under zlob it is excluded by default only when it lies directly under the location root; node_modules (no slash) is the safe choice.
- The proposed Settings wording says ! brings back a folder the index would skip. It cannot bring back hidden files or folders in a location outside a repository, because the hidden-file skip runs before the rules; that covers eight built-in entries (.venv, .cargo/registry, .rustup/toolchains, .gradle/caches, .m2/repository, .npm/_cacache, .pub-cache, .local/state). Only the disable_git switch brings those in.
- The write-up speaks of a location that is not itself a git repository. The library's test is whether the location lies inside a git work tree: libgit2's discover also finds a repository above the path.
- The write-up says !Library/Preferences should bring the folder back while git handling stays. It does not say that a ! rule also overrides the ignore files on disk: extra rules are consulted first and their verdict is final, so !node_modules re-includes node_modules in every repository under the location.
- Step 1 describes the switch as changing the walker. The zlob feature also changes the glob engine for query constraints and FilePicker::glob and the wildcard detection of the query parser, which fffinder uses.
- Not mentioned: further differences between the walkers. zlob applies a .gitignore that lies outside any repository, the ignore crate does not by default; the ignore crate reads ignore files of folders above the location, zlob as called by fff does not; with zlob the nearest .ignore rule wins over Git rules.
- Step 3 keys saved indexes by the rules only. An index saved by the ripgrep build differs under default rules too, so the key should change with the walker as well. And FilePicker::new_from_snapshot takes no ignore options, so the picker that opens a saved index always runs with defaults (it discovers git even where disable_git is set).
- Not mentioned: rules are not validated anywhere. zlob skips lines it cannot parse without an error, and a walk that fails on the scan thread is only logged, leaving an empty index.
- Not mentioned: disable_git also turns off git status and git recency ranking for that location, per the README.
- The two zlob bugs the write-up wants looked at first (#982 and #874) are closed; both were fixed by PR #991 (zlob 1.8.0) and regression tests for them are in the pinned 0.12.1 (src/walk/mod.rs:273-396).
- The rustdoc of the pinned version marks only extra_ignore as needing zlob; the write-up is right that all three options need it, but that comes from the source, the README, the Node type reference and the C header, not from the rustdoc page it names.

## Open questions

- Does !Library/Preferences work end to end through fff-search 0.12.1 on a home-folder location: first scan, watcher events inside the folder, a new subfolder, and a rescan? The code reads as if it does; no upstream test covers a ! rule undoing an entry of the built-in list.
- Does the workspace build with the zlob feature on macOS, Linux and Windows once a zig program is on the PATH, using zlob's prebuilt libraries (ZLOB_BUILD=prebuilt would prove no Zig compile happens)? Is any Zig version enough, as the build script suggests?
- For locations above the home folder, should fffinder restore today's any-depth exclusions itself, by passing rules such as **/Library/Caches, or accept the zlob behaviour and document it? This decides what the manual can promise.
- Which rule forms should Settings accept or normalise: with or without a trailing slash, a leading slash, **/ prefixes, # comment lines? Rule order matters, since the last matching line wins.
- Should the hidden-file skip be offered separately? The library couples it to disable_git. One way would be disable_git plus fffinder's own rules (a rule .* behaves like the skip and can then be undone by ! rules), at the price of losing git status and recency for that location. Untested.
- How large is the difference between the two walkers on a real home folder (anchoring, .gitignore outside repositories, ignore files above the location, .ignore precedence), and how many more files does a / location get?
- How does the watcher behave with folders that change constantly (Library/Caches, Library/Logs) re-included: how often is the 1024-file limit hit, and what do the resulting full rescans cost?
- Does walking Library/Containers, Library/Group Containers or Library/Messages trigger macOS privacy prompts or need Full Disk Access for fffinder? Not covered by any fff documentation.
- Is the root-anchoring of the built-in list under zlob intended upstream? I found no issue about it, and none about the build script's Zig probe; both may be worth reporting to dmtrKovalenko/fff.
- The project homepage https://fff.dmtrkovalenko.dev/ returned HTTP 522 and was not read; it may hold documentation not on docs.rs or in the README.

## Risks

- Build: with the zlob feature every developer machine and CI runner needs a zig program on the PATH, or fff-search's build script panics. Release builds for six targets depend on it.
- Silent change of index contents from the walker switch alone: locations above the home folder gain the per-user Library and AppData folders and nested build folders, possibly millions of files, with the matching scan time, memory, saved-index size and, on Linux, one inotify watch per indexed directory.
- A user rule that does nothing gives no feedback: unparsable lines are skipped, a ! rule for a hidden folder is ineffective, and a rule with a slash only applies at the location root. Without validation and wording in Settings, users will believe a folder is indexed when it is not.
- A broad ! rule also overrides .gitignore, .ignore and the exclude files in every repository under the location, which can pull in build output and dependency folders the user did not mean.
- Churning folders, once re-included, fill the watcher's 1024-file allowance quickly; each overflow asks for a full rescan of the whole location, throttled to 30 s or 5 min, and new files can be missing from results in between.
- Any change to a .gitignore or .ignore anywhere in a location triggers a full rescan of that location; more indexed repositories and folders mean more of these.
- The zlob feature changes glob matching for queries as well; search results that depend on glob constraints can differ in edge cases.
- disable_git removes git status badges and recency ranking for the location, and a location that lies inside a repository behaves differently from one outside (hidden files in, built-in list off) without the user having chosen that.
- Saved indexes are not self-describing; a key that misses a factor (rules, walker, library build) opens a file list made under other conditions until the first scan ends. Upstream is also working on a new snapshot format.
- The picker that opens a saved index cannot receive ignore options, so it always discovers git for the location; harmless while git status is paused, but its git state can differ from the live picker's.
- Tests of rules can only run on a zlob build; on a default-feature build the constructor refuses every non-default option, so the test suite and any fallback path must account for the feature.
- Everything about rule semantics here is read from source and documentation; none of it has been executed against fffinder.

---

## The full digest

# fff-search documentation digest for "index rules per search location"

## How to read this

- Basis labels: **[doc]** read on a documentation page (URL given) · **[src]** read in the pinned 0.12.1 sources · **[web-src]** read in public source on GitHub (zlob tag v1.8.4, fff main) · **[inferred]** my conclusion, stated nowhere and not run. Nothing was built or executed.
- Documentation prose is paraphrased; the exact wording is at the cited line or URL. There is one short verbatim quotation (§2.3), the sentence the task asked for.
- `$FFF` = `~/.cargo/registry/src/index.crates.io-*/fff-search-0.12.1`
- Housekeeping: both checkouts are still clean. To read zlob's sources I saved seven public files in the session scratchpad, `<scratch>/zlobsrc`; nothing else was created.

## 0. Sources and versions

- **"latest" on docs.rs is 0.12.1**, the pinned version (page header links to the feature flags of fff-search-0.12.1). https://docs.rs/fff-search/latest/fff_search/ and https://docs.rs/fff-search/0.12.1/fff_search/ are the same build. docs.rs builds with default features (ripgrep, libgit2).
- Read on docs.rs (0.12.1): crate page, `all.html` (104 items), modules `file_picker`, `shared`, `watch`, `rescan_stats`, `constants`, `types`, `git`, `git_recency`, `glob_detect`, `path_utils`, `grep`; structs `FilePicker`, `FilePickerOptions`, `FilePickerIgnoreOptions`, `ScanProgress`, `SharedFilePicker`, `SharedPickerInner`, `SharedDb`, `LayerSnapshot`, `LayerInfo`, `LayerArenas`, `ContentCacheBudget`, `FileItem`, `DirItem`, `GrepSearchOptions`, `BackgroundWatcher`, `WatchOptions`, `WatchEvent`, `WatchId`, `RescanStats`, `GitRecencyConfig`; enums `Error`, `FFFMode`, `WatchEventKind`, `RescanReason`; all constants; https://docs.rs/crate/fff-search/0.12.1/features.
- Also read: crates.io README of 0.12.1; GitHub README at commit 99e1ac5 (unchanged since the 0.12.1 commit a0ad633); `packages/fff-node/src/fff-api.ts`; `crates/fff-c/include/fff.h`; `doc/fff.nvim.txt`; issues #530, #915, #972, #992, #719, #429; PRs #988, #991, #973, #1038, #1029; release notes v0.12.0 and v0.12.1; docs.rs and sources of zlob 1.8.4.
- Not available: the project homepage https://fff.dmtrkovalenko.dev/ answered HTTP 522. The repository has no changelog file and no docs folder apart from the Neovim help file; release notes are the GitHub releases.

## 1. Public API that matters

### 1.1 Constructors

| Call | Signature | Ignore options used | Where |
|---|---|---|---|
| `FilePicker::new` | `(options: FilePickerOptions) -> Result<Self, Error>` | always default | `$FFF/src/file_picker.rs:1063-1068` |
| `FilePicker::collect_files` | `(&mut self) -> Result<(), Error>` | the picker's own, which are default after `new` | `:1247-1310` |
| `FilePicker::new_with_shared_state` | `(shared_picker: SharedFilePicker, shared_frecency: SharedFrecency, options: FilePickerOptions) -> Result<(), Error>` | default | `:1139-1151` |
| `FilePicker::new_with_shared_state_and_ignore_options` | same plus `ignore_options: FilePickerIgnoreOptions` | the caller's | `:1153-1245` |
| `FilePicker::new_from_snapshot` | `(shared: SharedFilePicker, frecency: &SharedFrecency, options: FilePickerOptions, snapshot: LayerSnapshot) -> Result<(), Error>` | always default (`Default::default()` at `layer_ops.rs:438`) | `$FFF/src/file_picker/layer_ops.rs:424-458` |

- [doc] `new` only builds a picker: no walk, no watcher; the docs steer applications to `new_with_shared_state`. `new_with_shared_state` creates the shared picker and starts background indexing and watching. The ignore-options variant is documented in one line: it starts background indexing with the supplied options. `new_from_snapshot` opens a saved index for searching without a walk, a watcher or a background content index. https://docs.rs/fff-search/0.12.1/fff_search/file_picker/struct.FilePicker.html
- [src] **The ignore-options constructor is the only public way to set ignore options.** There is no setter; `FilePicker::ignore_options(&self) -> &FilePickerIgnoreOptions` (`:848-851`) only reads them back.
- [src] Order of checks in that constructor (`:1160-1183`): (1) build without the `zlob` feature and a non-empty `extra_ignore` → `Error::WalkFailed`; (2) build without `zlob` and either flag set → `Error::WalkFailed`; (3) a NUL byte in any rule → `Error::WalkFailed`; (4) the base path must exist (`InvalidPath`), `/` needs `enable_fs_root_scanning` and the home folder needs `enable_home_dir_scanning` (`FilesystemRoot`, `:1076-1099`). Only then does the new picker replace whatever the shared handle held (the old picker's drop cancels its scan, `:2287-2296`) and the scan job start. The three `WalkFailed` checks come before any state changes.
- [src] The feature test is `cfg!(feature = "zlob")`, a compile-time constant: on fffinder's current build (default features) every non-default ignore option is refused.

### 1.2 `FilePickerOptions` — every field

[doc] https://docs.rs/fff-search/0.12.1/fff_search/file_picker/struct.FilePickerOptions.html · [src] `$FFF/src/file_picker.rs:656-697`. Not `non_exhaustive`; implements `Default`.

| Field | Type | Default | Documented meaning (paraphrased) |
|---|---|---|---|
| `base_path` | `String` | `"."` | none |
| `enable_mmap_cache` | `bool` | `false` | after the first scan, pre-fill mmap caches for the files with the highest frecency |
| `enable_content_indexing` | `bool` | `false` | after the first scan, build the content index that speeds up content filtering |
| `mode` | `FFFMode` | `Neovim` | changes how watcher events are handled and how results are scored |
| `cache_budget` | `Option<ContentCacheBudget>` | `None` | explicit budget; `None` means it is computed from the size of the tree once the first scan ends |
| `watch` | `bool` | `true` | `false` creates no background watcher |
| `follow_symlinks` | `bool` | `false` | follow symbolic links while indexing |
| `enable_fs_root_scanning` | `bool` | `false` | permit `/` as base path |
| `enable_home_dir_scanning` | `bool` | `false` | permit the home folder as base path; off for the same reason as the root |
| `git_recency` | `GitRecencyConfig` | its default | ranking boost for files in recent commits of the current branch; on with default limits |

There is **no ignore-related field** here. `GitRecencyConfig { enabled, max_commits, max_files_per_commit }` has no documentation. fffinder sets both `enable_*_scanning` flags to true (`crates/fffinder-core/src/engine.rs:300-317`).

### 1.3 `FilePickerIgnoreOptions` — every field

[doc] https://docs.rs/fff-search/0.12.1/fff_search/file_picker/struct.FilePickerIgnoreOptions.html · [src] `$FFF/src/file_picker.rs:699-708`. Derives `Clone, Debug, Default`; not `non_exhaustive` (build it with `..Default::default()`; open upstream PR #1029 touches this area).

| Field | Type | Documented meaning (paraphrased; verbatim at the line) |
|---|---|---|
| struct | | decides which ignore rules a picker applies while it indexes (`:699`) |
| `extra_ignore` | `Arc<[String]>` | additional rules relative to the root; needs the zlob walker (`:702`) |
| `disable_git` | `bool` | no Git integration and no Git ignore rules (`:704`) |
| `disable_ignore_files` | `bool` | rules from `.ignore` files are not applied (`:706`) |

That is all the rustdoc says. It names the zlob requirement **only on `extra_ignore`**; the code requires zlob for all three (§1.1), and the Node type reference and the C header say so for all three.

### 1.4 Shared state

[doc] https://docs.rs/fff-search/0.12.1/fff_search/shared/struct.SharedFilePicker.html · [src] `$FFF/src/shared.rs`

- `SharedFilePicker` (`Clone`, `Default`): the thread-safe handle; it collects the asynchronous operations. `read()` / `write()` give the `Option<FilePicker>` behind a parking_lot lock (`:92-99`).
- `SharedDb<T>` with aliases `SharedFrecency` and `SharedQueryTracker`: `noop()`, `read()`, `write()`, `init(tracker)`, `destroy()` (`:457-567`).
- Waiting: `wait_for_scan(timeout) -> bool`, `wait_for_watcher(timeout) -> bool`, `wait_for_indexing_complete(timeout) -> bool` (walk and post-scan indexing both done), `need_complex_rebuild()`, `cancel()` (`:101-176`).
- Git status: `pause_git_status`, `resume_git_status`, `is_git_status_paused`, `wait_for_git_status`, `refresh_git_status`, `update_git_status_for_paths` (`:323-454`). A pause set before the picker is created skips the first status read; fffinder uses that for the saved index.

### 1.5 Scanning and rescanning

- [doc] `SharedFilePicker::trigger_full_rescan_async(&SharedFrecency) -> Result<(), Error>`: non-blocking, one active rescan per picker, and when several are requested the last one is guaranteed to finish (`shared.rs:178-184`).
- [src] **A rescan reuses the options stored in the picker**, ignore options included (`$FFF/src/scan.rs:119-129`), and never restarts the watcher (`:124`). So new rules for a location need a new picker.
- [src] Phases of a scan job (`scan.rs:192-362`): find the repository unless `disable_git` (`:210`); walk, or unpack a snapshot; commit into the picker (dropped if the picker was replaced meanwhile); auto cache budget; git status; content index and binary sniffing; watcher install on the first scan only; a queued rescan follows.
- [src] **A walk that fails in the background is only logged** (`scan.rs:225-239`): the scan ends, the index stays empty, the caller gets no error.
- [doc] `FilePicker::get_scan_progress() -> ScanProgress { scanned_files_count, is_scanning, is_watcher_ready, is_warmup_complete }`; `is_scan_active()`, `is_post_scan_active()`.
- [doc] `set_full_parallel_indexing(enabled: bool)`: later scans use all cores instead of half; searches then queue behind indexing.

### 1.6 Background watcher and watch subscriptions

- [doc] `SharedFilePicker::watch(pattern: &str, options: WatchOptions, callback: impl Fn(WatchId, &[WatchEvent]) + Send + Sync + 'static) -> Result<WatchId, Error>`. Pattern: a base-relative glob, an exact path, an existing directory, or empty for the whole tree. Events are debounced over 50 ms and delivered in batches of at most 128. Ignored files (git-ignored or otherwise) never produce events. Errors: `FilePickerMissing`, `WatcherDisabled`, `WatcherNotReady` (`shared.rs:258-292`). `unwatch`, `is_watch_active`, `shutdown_watches`, `shutdown_watches_and_wait`.
- [doc] `WatchOptions { ignore: Vec<String> }` (extra globs or path prefixes to leave out of one subscription); `WatchEvent { path, kind, from }`; `WatchEventKind { Created, Modified, Removed, Rescan, Renamed }`.
- [src] Subscriptions live outside the picker (`shared.rs:49-57`) and are re-based when a new picker is created on the same handle (`file_picker.rs:1212-1213`).
- [src] The watcher filters events with the rules of the last walk (`$FFF/src/watcher/background_watcher.rs:388-400`, `:1019-1064`); under zlob that includes the hidden-file skip (`$FFF/src/walk/mod.rs:51-64`). A change to a `.gitignore` or `.ignore` triggers a full rescan, unless the matching switch disabled that kind of file (`:470-495`).
- [src] macOS and Windows use one recursive watch on the root; Linux uses one watch per indexed directory (`:84-98`, `:252-325`).
- [src] A new directory is walked on its own. When `extra_ignore` is non-empty that walk starts at the location root with a scope, so root-relative rules keep their meaning (`:877-893`).
- [doc] `RescanReason { Explicit, KernelEventLoss, IgnoreFileChanged, EventBatchOverflow, IndexUpdateRejected, OverflowCapacity }`; `SharedFilePicker::rescan_stats()`.

### 1.7 Saving and loading an index

[doc] https://docs.rs/fff-search/0.12.1/fff_search/struct.LayerSnapshot.html · [src] `$FFF/src/index/snapshot.rs`, `$FFF/src/file_picker/layer_ops.rs`

- `FilePicker::export_layer(layer: LayerId) -> Option<LayerSnapshot>` (0 = base scan, `SESSION_LAYER` = 1 = files the watcher added), `save_layer(layer, path) -> Result<u64, Error>`, `import_layer(snapshot) -> Result<LayerId, Error>`, `import_base(snapshot, frecency) -> Result<(), Error>`, `layers()`, `files_in_layer`, `dirs_in_layer`; `SharedFilePicker::import_base(snapshot, &SharedFrecency)`.
- `LayerSnapshot`: `save(path) -> Result<u64, Error>` (atomic replace), `load(path)`, `unsafe map(path)`, `write_to`, `from_bytes`, `file_count`, `dir_count`, `relative_paths`, `dir_paths`, `label`.
- [doc] The `import_base` comment (`layer_ops.rs:460-464`) puts the responsibility on the caller: a snapshot holds root-relative names and metadata, and whoever reuses it must check that the file set and the ignore policy match.
- [src] **The file holds no root path and no options**: format tag `FFFRKYV4`, counts, path chunks, a label, directories, files with size, mtime, parent, binary flag and language (`snapshot.rs:17-48`). The library cannot tell under which rules a snapshot was made. No public way to set the label was found.
- [doc] README, sections on persisting and opening a saved index: a mapped index is a fixed file list without a watcher; saving the base scan leaves out session changes; rebuild the saved index after changing fff builds; snapshots store relative paths, so open them with the same root.
- Open upstream PRs #1055 and #1061 introduce a V5 snapshot format, so a later bump can invalidate saved files (`load` then returns `LayerFormat`).

### 1.8 Errors

[doc] https://docs.rs/fff-search/0.12.1/fff_search/enum.Error.html · [src] `$FFF/src/error.rs`. `#[non_exhaustive]`, 34 variants in the default build, none with a doc comment.

- `WalkFailed(String)` (`error.rs:126-127`). Raised at `file_picker.rs:1162`, `:1169`, `:1174` (§1.1) and in the zlob walker at `$FFF/src/walk/zlob.rs:52` (builder), `:73` (rules), `:192` (walk). The last three happen on the scan thread and are only logged.
- Also relevant: `InvalidPath(PathBuf)`, `FilesystemRoot(PathBuf)`, `FilePickerMissing`, `IndexBusy`, `LayerLimit`, `LayerFile { path, source }`, `LayerFormat(&'static str)`, `FileSystemWatch`, `Git` (libgit2 feature), `InvalidGlobPattern { pattern, reason }`, `WatcherDisabled`, `WatcherNotReady`, `WatchBaseChanged`.

### 1.9 Cache budgets, constants, modes

- `ContentCacheBudget { max_files, max_bytes, max_file_size, cached_count, cached_bytes }`; `unlimited()`, `zero()`, `new_for_repo(file_count)`, `with_max_files(n)`, `from_overrides(max_files, max_bytes, max_file_size) -> Option<Self>`, `reset()`. [src] `new_for_repo`: more than 50,000 files → 5,000 files and 128 MiB; more than 10,000 → 10,000 and 256 MiB; otherwise 30,000 and 512 MiB; per-file cap 10 MiB (`$FFF/src/types.rs:1190-1214`).
- [doc]/[src] `$FFF/src/constants.rs`: `MAX_FFFILE_SIZE` 10 MiB (largest file whose content is read: grep cap and cache cap); `MAX_INDEXABLE_FILE_SIZE` 2 MiB (content-index cap); `MAX_CACHED_CONTENT_BYTES` 512 MiB; `MAX_OVERFLOW_FILES` 1024 (watcher additions between scans); `RESCAN_MIN_INTERVAL` 30 s; `RESCAN_MIN_INTERVAL_LARGE_INDEX` 5 min; `LARGE_INDEX_FILE_COUNT` 1,000,000.
- `FFFMode { Neovim (default), Ai }`. fffinder uses `Neovim`.

## 2. What is indexed and skipped by default, and what each option changes

### 2.1 What the documentation says

The rustdoc says almost nothing. The `file_picker` module page says only that every non-ignored file is collected. The built-in folder list is `pub(crate)` and appears on no documentation page. What exists:

| Topic | Documentation | Pinned source |
|---|---|---|
| Hidden files | rustdoc: nothing. README (Node section): with `disableGit` the scan includes hidden files. The maintainer in issue #429: without a git repo, hidden files are ignored by default. zlob docs: `SKIP_HIDDEN` skips dot files and does not enter dot directories | ripgrep walker `.hidden(backend.is_none())` (`$FFF/src/walk/ripgrep.rs:26`); zlob walker sets `SKIP_HIDDEN` when `backend.is_none() && !disable_git` (`$FFF/src/walk/zlob.rs:36`, `:44-46`) |
| Git ignore rules | README (Neovim section): `.gitignore` is honoured | ripgrep: `git_ignore`, `git_exclude`, `git_global` on (`ripgrep.rs:27-29`); zlob: `GITIGNORE` flag (`zlob.rs:37`) |
| `.ignore` files | README: a sibling `.ignore` file gives picker-only ignores | ripgrep `.ignore(true)` (`:30`); zlob reads them as part of `GITIGNORE` |
| Built-in folder list | none; only described in a triage comment on issue #530 | `$FFF/src/ignore.rs:5-65`; the write-up's list matches it entry for entry (16 everywhere except Windows, 14 on macOS, 6 on Windows) |
| `.git` | zlob docs: `GITIGNORE` also skips `.git` directories | both walkers drop it (`ripgrep.rs:59-63`, `zlob.rs:95-98`, `:151-153`) |
| Symlinks | `follow_symlinks` field; C header: off by default because cyclic links can wedge the watcher | off: links are not indexed; on: linked directories are entered and links to files indexed with the target's metadata; broken links skipped (`$FFF/src/walk/mod.rs:208-242`) |
| Binary files | docs of `MAX_FFFILE_SIZE` and `BINARY_CLASSIFICATION_CHUNK_SIZE` | **kept in the index and found by name**; flagged by an extension list (`file_picker.rs:2676-2726`) or a content sniff; left out of the content index (`:2728-2730`) and of grep (`$FFF/src/grep/prefilter.rs:140-141`) |
| Size limits | constants (§1.9) | empty files and files over 2 MiB are not content-indexed; grep skips files over `max_file_size`, default 10 MiB (`$FFF/src/grep/types.rs:155`). No size limit for name search |
| `/` and home | field docs; the `FilesystemRoot` message advises smaller per-project folders | refused unless the flags are set |

### 2.2 "Is a git repository" [src]

The library asks libgit2 `Repository::discover` on the canonical base path (`$FFF/src/scm/git/backend.rs:12-14`, `$FFF/src/scm/backend.rs:54-71`), which also finds a repository **above** the path. `FilePicker::git_root` is documented accordingly: the repository root when the indexed tree lies inside a git working directory. So a location that is a subfolder of a repository counts as git.

### 2.3 The options

[doc] README, Node & Bun SDK section, https://github.com/dmtrKovalenko/fff/blob/99e1ac5934fc1557d32e106a6018d738b70d8316/README.md#L755-L761 :

- `extraIgnore` (line 755): gitignore rules applied when the index is built and updated; paths are relative to `basePath`; the rules are applied ahead of the ignore files on disk. The sentence asked for, verbatim, from the fff README: "A `!` prefix re-includes a path." The next sentence adds that ignored parent directories have to be re-included too, and the last that the published native packages support the option through zlob.
- `disableGit` (line 761): skips Git discovery, status, ranking and Git ignore rules; the scan then includes hidden files and skips Git metadata under `.git`. `disableIgnoreFiles` skips `.ignore` rules independently. Both need zlob and combine with `extraIgnore`.
- Node type reference, `packages/fff-node/src/fff-api.ts` lines 48-53: the same three, each marked as needing a zlob build; `!pattern` re-includes.
- C header, `crates/fff-c/include/fff.h` lines 140-151: `extra_ignore` (newline-separated gitignore rules), `disable_git`, `disable_ignore_files`, each marked as requiring zlob; options struct version 3.
- Not exposed in the Neovim plugin, the MCP server or the Python bindings (no match in `lua/fff/conf.lua`, `crates/fff-nvim/src/lib.rs`, `crates/fff-mcp/src/main.rs`, `crates/fff-python/src/finder.rs`, `packages/fff-python/src/fff/__init__.py`).

What the zlob walker does with them [src `$FFF/src/walk/zlob.rs:36-74`]:

| | A: defaults, location outside any git work tree | B: defaults, location inside a git work tree | C: `disable_git = true`, any location |
|---|---|---|---|
| Git discovery, status, recency ranking | none found | yes | skipped (`file_picker.rs:2345-2352`) |
| Hidden entries | skipped | indexed | indexed |
| Built-in folder list | applied, as the first lines of the rule document | not applied | not applied |
| `.gitignore`, `info/exclude`, global excludes | applied | applied | not applied (`SKIP_GITIGNORE`, `NO_GIT_EXCLUDE`, `NO_GIT_GLOBAL`) |
| `.ignore` files | applied unless `disable_ignore_files` | same | same (test at `$FFF/src/walk/mod.rs:398-465`) |
| `.git` contents | never indexed | never | never |
| `extra_ignore` | appended after the built-in list | the only extra rules | the only extra rules |

On a build without zlob the walker receives the options as `_ignore_options` and ignores them (`$FFF/src/walk/ripgrep.rs:20-21`); the constructor has refused them before.

### 2.4 Rule semantics under zlob

[doc] https://docs.rs/zlob/1.8.4/zlob/walk/struct.WalkBuilder.html (`extra_ignore`), https://docs.rs/zlob/1.8.4/zlob/walk/struct.WalkFlags.html · [web-src] https://github.com/dmtrKovalenko/zlob/tree/v1.8.4

- Gitignore syntax, one rule per element. fff joins the elements with newlines (`rust/src/walk.rs` lines 241-250), so an element containing a newline becomes several rules. Blank lines and `#` lines are dropped. **Lines that cannot be parsed are skipped without an error** (`src/gitignore.zig` line 395).
- A rule with a `/` anywhere but at the end is **anchored at the walk root**; a rule without `/` matches a name at any depth; a trailing `/` restricts to directories (`src/gitignore.zig` lines 681-724; zlob's own test at lines 1280-1293).
- Inside one document the last matching line wins (`src/gitignore.zig` lines 956-961), which is what lets a later `!` line undo an earlier exclusion.
- The extra document is consulted before every ignore file found on disk and its verdict is final both ways (`src/walker/worker.zig` lines 764-780; `include/zlob.h` lines 414-420). A `!x` rule therefore also overrides `.gitignore`, `.ignore` and the exclude files everywhere under the location, and an extra exclusion cannot be undone by a `!` on disk.
- A child cannot be re-included while its parent directory is excluded, because the parent is never entered (zlob test, `src/gitignore.zig` lines 1337-1350). This is the README's remark about parents.
- **The hidden-file skip runs before any rule** (`src/walker/worker.zig` line 745), and fff's watcher check does the same (`$FFF/src/walk/mod.rs:53-60`). `.git` is skipped before rules too (line 762).
- The watcher's lookup uses the same document, ancestors first (`src/walker/ignore_rules.zig` lines 104-135).
- Upstream tests cover negation against a project `.gitignore` (`rust/src/walk.rs` lines 1152-1223) and, in fff, exclusion by `extraIgnore` and the two switches (`packages/fff-bun/test/index.test.ts` lines 72-132). **I found no test, in fff or zlob, of a `!` rule undoing an entry of fff's built-in list.**

[inferred] For the owner's case: with the home folder as location, `!Library/Preferences` follows the built-in line `Library/Preferences` in the same document, wins as the later line, and the folder is walked; its hidden files stay out. Reading the code supports it; nobody has run it.

## 3. Feature flags

[doc] https://docs.rs/crate/fff-search/0.12.1/features lists 9 flags, 2 on by default, and says itself that it has little to show; the meanings are the comments in `$FFF/Cargo.toml.orig:49-69`.

| Feature | Default | Enables | Documented purpose (paraphrased) |
|---|---|---|---|
| `ripgrep` | yes | `ignore`, `globset`, `fff-query-parser/ripgrep` | pure-Rust walker and glob matcher; default so that consumers build without a Zig toolchain (`:50-53`, `:62-63`) |
| `libgit2` | yes | `git2` (vendored libgit2) | git backend (`:54`) |
| `zlob` | no | `zlob`, `globset`, `fff-query-parser/zlob` | zlob for glob matching; the comment says Zig must be installed (`:67-69`) |
| `gitoxide` | no | `gix` | implicit feature of the optional dependency (`:86`); second git backend |
| `ffi`, `definitions`, `rescan-stats` | no | nothing | C exports; compatibility; rescan accounting in release builds |
| `mimalloc`, `mimalloc-collect` | no | allocator crates | allocator support for the Neovim build |

- [src] At least one of `ripgrep` and `zlob` is required (`$FFF/src/lib.rs:100-104`). With both on, zlob wins (`$FFF/src/walk/mod.rs:11-19`), so `default-features = false` is not needed to select the walker; it only keeps the `ignore` crate out.
- [src] With neither `libgit2` nor `gitoxide` the backend is `Disabled` and no location is ever a repository (`$FFF/src/scm/backend.rs:13-23`, `:72-76`). `default-features = false` must therefore re-add `libgit2`, as the plan does.
- [src] **`zlob` switches more than the walker**: glob matching of query constraints and of `FilePicker::glob` (`$FFF/src/index/constraints.rs:151-166`, `:383-420`, `:518-545`) and wildcard detection in the query parser (`~/.cargo/registry/src/index.crates.io-*/fff-query-parser-0.12.1/src/glob_detect.rs:8-18`). The README's C section says the same: glob matching and traversal both. fffinder uses `Constraint::Glob` and `picker.glob` (`engine.rs:1507`, `:1702`, `:1889`).
- **Does the documentation say the ignore options need zlob?** Rustdoc: only for `extra_ignore`. README, Node type reference and C header: for all three. Source: all three.
- **What zlob needs.** Three statements disagree:
  - docs.rs crate page (0.12.1 and every nightly; `$FFF/src/lib.rs:9`): Zig 0.16.0 must be installed.
  - crates.io README of 0.12.1 (`$FFF/README.md`): Zig 0.17.1 or newer.
  - zlob 1.8.4 README (https://docs.rs/crate/zlob/1.8.4): no Zig needed; a prebuilt static library comes from a `zlob-prebuilt-*` crate; Zig 0.17.1 or newer only when the target has none. `ZLOB_BUILD=prebuilt` fails the build instead of falling back.
  - [src] **But fff-search's own build script still panics when the `zlob` feature is on and `zig version` cannot be started** (`$FFF/build.rs:19-26`, probe at `:47-54`; identical on upstream main). It checks only that the program starts.
  - The prebuilt crates contain libraries for all six fffinder release targets (`dist-workspace.toml:13`): `aarch64-apple-darwin`, `x86_64-apple-darwin`, `aarch64-unknown-linux-gnu`, `x86_64-unknown-linux-gnu`, `aarch64-pc-windows-msvc`, `x86_64-pc-windows-msvc` (docs.rs source listings of `zlob-prebuilt-apple`, `-linux`, `-windows` 1.8.4).
  - On this Mac `zig` is not on the PATH, and fffinder's CI (`.github/workflows/ci.yml:14`, three systems) installs none.

## 4. Pinned 0.12.1 against "latest" and the pre-releases

- "latest" is 0.12.1, so there is no difference there.
- crates.io (https://crates.io/crates/fff-search/versions): 424 versions; newest `0.12.2-nightly.99e1ac5`; highest stable 0.12.1. Stable: 0.12.1 (2026-12-15), 0.12.0 (2026-12-14), 0.11.0 (2026-09-21), 0.10.6 (2026-08-30).
- Pre-releases numbered above the pin, all `0.12.2-nightly.<commit>`: a0ad633 (2026-12-14, the same commit as 0.12.1), 31eee1e and 3a8d621 (12-15), c15024d, 4dd7a5d, 99a2080, 49b4a92, 87030ca, 8d87dd2, a43001f (12-26), 50380e7, a5665ce, 81e971a, df085b7, 9382af9, 99e1ac5 (12-29).
- **Nothing in them touches this feature.** The comparison a0ad633...99e1ac5 (15 commits) changes, in the core crate, only `definition/mod.rs`, `definition/parser.rs`, `scm/backend.rs`, `watcher/background_watcher.rs`, `watcher/rescan_tests.rs` and one test. `walk/ripgrep.rs`, `walk/zlob.rs`, `ignore.rs`, `file_picker.rs`, `Cargo.toml` and `build.rs` are unchanged. The docs.rs pages of `FilePickerIgnoreOptions`, `FilePickerOptions`, `SharedFilePicker`, `LayerSnapshot`, the constants and the crate page are text-identical between 0.12.1 and `0.12.2-nightly.99e1ac5`, and the item lists of 0.12.0, 0.12.1 and that nightly are the same 104 items.
  - Ripgrep walker honouring the options: **no**. Issue #915 (the ripgrep build's watcher and scan disagree about `.ignore` inside repositories) is open, with a maintainer reply that this is more or less expected and to use the zlob feature; PR #916 for it has been open since 2026-10-13.
  - Built-in list: unchanged. Option names and semantics: unchanged. What zlob needs: unchanged (pin `=1.8.4`, same build script).
  - The two watcher changes: a new symlink that the scan would not index is no longer indexed (#1070), and a lone `index.lock` event no longer refreshes git status (#1068).
- 0.11.0 → 0.12.0 is where it all arrived: the ignore options (PR #988, merged 2026-11-05; the docs.rs page does not exist for 0.11.0); zlob 1.7 → 1.8 so that the zlob walker honours `info/exclude` and `core.excludesFile` (PR #991, issues #982 and #874, both closed, so the two zlob bugs the write-up names are fixed in the pin); zlob 1.8.4 with prebuilt libraries and no bindgen (PR #1038); the watcher matching the scan's hidden-file rule outside repositories (PR #973); `libgit2` becoming an optional default feature. 0.12.0 → 0.12.1 is one watcher fix (#1042).
- Open upstream work that could change the surface later: #1029 (configurable binary extensions; touches the ignore options and both walkers), #1010 (walker refactor), #1055 and #1061 (snapshot format V5).

## 5. What the plan contradicts or misses

Confirmed as written: the struct and its line; the constructor and both refusals (`file_picker.rs:1161-1172`); that only the zlob walker honours the options; the rule order (built-in list, then the caller's rules, relative to the root); the description of `disable_git` and `disable_ignore_files`; the watcher using the options; zlob 1.8.4 shipping prebuilt libraries.

Wrong or incomplete:

1. **Zig.** A `zig` program must be on the PATH of every build machine as long as the `zlob` feature is on, because of fff-search's own build script, prebuilt library or not (§3).
2. **The built-in list does not mean the same under the two walkers** [inferred from §2.4 and `$FFF/src/ignore.rs:67-80`]. Today each entry is an override of the form `!**/<entry>/` and matches at any depth. Under zlob the entries are passed verbatim: the ones without `/` (`node_modules`, `__pycache__`, `venv`, `.venv`, `.pub-cache`, `Program Files`, `Program Files (x86)`) still match at any depth, but every entry with a `/` (`target/debug`, `go/pkg/mod`, all fourteen `Library/...`, `AppData/Local`, `bin/Debug`, ...) matches only directly under the location's root. Consequences: a location above the home folder (`/` from Index Entire Disk, or `/Users`) stops excluding every user's `Library/Caches`, `Library/Containers` and the rest from the walker switch alone; nested `target/debug` folders of projects without a `.gitignore` come in; `!Library/Preferences` only means something for a location whose root is the home folder. A test with `target/debug` must put it directly under the location root.
3. **`!` cannot bring back hidden things** while the hidden-file skip is on (§2.4). Eight built-in entries are dot folders (`.venv`, `.cargo/registry`, `.rustup/toolchains`, `.gradle/caches`, `.m2/repository`, `.npm/_cacache`, `.pub-cache`, `.local/state`): no rule re-includes them or any other dot file in a location outside a repository; only the `disable_git` switch does. The proposed row text promises more than that.
4. **Repository test.** The library's test is "inside a git work tree", parents included, not "the location is itself a repository" (§2.2).
5. **A `!` rule also beats the ignore files on disk** (§2.4): `!node_modules` brings back `node_modules` in every repository under the location although their `.gitignore` excludes it.
6. **Other differences of the walker switch** that the first test run should expect: zlob reads a `.gitignore` in a folder that is in no repository (zlob `GITIGNORE` docs), while the `ignore` crate requires a repository by default (`~/.cargo/registry/src/index.crates.io-*/ignore-0.4.35/src/dir.rs:839-849`); the `ignore` crate reads ignore files of folders above the location (`parents` on), zlob as fff calls it does not; with zlob the nearest `.ignore` rule wins over Git rules; and the glob engine for queries changes (§3).
7. **Saved indexes.** The rules belong in the key, as planned, and the library gives no other protection (§1.7). Missing: `new_from_snapshot` cannot take ignore options, so the saved-index picker always discovers git even for a location with `disable_git`; and an index saved by the ripgrep build has another file set under default rules (point 2), so the key should also change with the walker.
8. **Rules are not validated.** A mistyped rule is silently skipped by zlob and a failed background walk is only logged (§1.5, §2.4). Settings has to do its own checking.
9. **`disable_git` also removes git status and recency ranking** for that location (README line 761), which fffinder shows and exposes as a setting.
10. **Rebuilding one location** needs a new picker (§1.5); there is no call to change options in place.

