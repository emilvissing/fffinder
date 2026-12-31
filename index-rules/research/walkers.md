# The walkers and the ignore rules in fff-search 0.12.1

Research for `briefs/index-rules-per-location.json`, read-only, 30 Dec 2026, on the owner's Mac. Reader: `read:walkers`. Nothing here was built or run.

## Key facts

- **IGNORED_DIRS in 0.12.1 has 15 entries on every OS, plus .local/state off Windows, plus 14 Library/... entries on macOS, plus 6 on Windows. It is pub(crate) in a private module, so fffinder cannot read it from the library.**
  - Basis: read-in-source. Evidence: ~/.cargo/registry/src/index.crates.io-*/fff-search-0.12.1/src/ignore.rs:5-65 (`pub(crate) const IGNORED_DIRS: &[&str]`); src/lib.rs:166 (`mod ignore;`)
- **The ripgrep walker applies the list only when the location is not in a git repository, as ignore-crate override globs of the form !**/<entry>/ : directories only, at any depth, with the highest precedence, so nothing can re-include them.**
  - Basis: read-in-source. Evidence: fff-search-0.12.1/src/ignore.rs:67-80 (pattern built at :73); src/walk/ripgrep.rs:34-38 (`if backend.is_none() && let Some(overrides) = non_git_repo_overrides(base_path)`); ignore-0.4.35/src/dir.rs:557-566; src/overrides.rs:97-110; src/gitignore.rs:513-597
- **The zlob walker hands the same entries verbatim, with no **/ prefix, to zlob as gitignore lines followed by the caller's extra_ignore lines, and only when `backend.is_none() && !ignore_options.disable_git`.**
  - Basis: read-in-source. Evidence: fff-search-0.12.1/src/walk/zlob.rs:36 and :59-74 (`defaults.iter().copied().chain(extra_ignore.iter().map(String::as_str))`, then `builder.extra_ignore(&rules)`)
- **In zlob 1.8.4 a gitignore line with a slash anywhere but at the end is anchored to the rule set's root, and a literal one is looked up by exact root-relative path; a slash-free line matches the entry name at any depth.**
  - Basis: read-on-web. Evidence: https://github.com/dmtrKovalenko/zlob/blob/dc8b987eaa783346d03ef36dbac7ea6dcbc4baca/src/gitignore.zig#L712-L724, #L404-L430, #L903-L907; test/test_gitignore.zig#L145-L159 asserts other/src/temp.o is not ignored by the line src/temp.o
- **With only the walker switched, built-in entries that contain a slash (target/debug, go/pkg/mod, every Library/... entry, AppData/Local, bin/Debug) are skipped only directly under the location root under zlob, while the ripgrep walker skips them at any depth. For a location of / or /Users, per-user Library/Caches, Containers, Application Support and Preferences become indexed.**
  - Basis: inferred. Evidence: Follows from fff-search-0.12.1/src/walk/zlob.rs:59-74 plus zlob src/gitignore.zig#L712-L724, against fff-search-0.12.1/src/ignore.rs:73. Not executed. fffinder's Index Entire Disk root: src/finder/dialogs.rs:461-464
- **Without the zlob feature, new_with_shared_state_and_ignore_options returns Err before creating anything: WalkFailed('extra ignore rules require the zlob walker') for a non-empty extra_ignore, WalkFailed('disabling Git or .ignore files requires the zlob walker') for disable_git or disable_ignore_files. Display prefixes 'Filesystem walk failed: '. The ripgrep walker's parameters are named _ignore_options and _scope and are never read.**
  - Basis: read-in-source. Evidence: fff-search-0.12.1/src/file_picker.rs:1160-1177; src/error.rs:126-127; src/walk/ripgrep.rs:20-21
- **zlob skips dot-names before it looks at any ignore rule, so no extra_ignore line can bring back a hidden file or folder. fff sets SKIP_HIDDEN exactly when the location is not in a git repository and disable_git is off.**
  - Basis: read-on-web. Evidence: https://github.com/dmtrKovalenko/zlob/blob/dc8b987eaa783346d03ef36dbac7ea6dcbc4baca/src/walker/worker.zig#L745 (`if (!opts.include_hidden and name[0] == '.') return;`) precedes #L764-L780; fff-search-0.12.1/src/walk/zlob.rs:36, 44-46
- **In zlob the extra rule set (built-ins, then extra_ignore) is consulted before on-disk rules and its verdict is final in both directions; inside it the last matching line wins.**
  - Basis: read-on-web. Evidence: zlob src/walker/worker.zig#L764-L780; src/gitignore.zig#L956-L961 (recordMatch keeps the highest index)
- **'!Library/Preferences' re-includes <root>/Library/Preferences (the negated literal replaces the built-in entry under the same hash-map key); '!node_modules' re-includes every node_modules at any depth; '!**/node_modules/' is rewritten to '!node_modules/' (directories, any depth). Traced in source, not executed.**
  - Basis: inferred. Evidence: zlob src/gitignore.zig#L404-L430 (put into the literal maps), #L702-L710 (**/ prefix dropped), #L883-L932 (negation path)
- **A negation cannot re-include anything below a directory that stays excluded, because an excluded directory is not descended.**
  - Basis: read-on-web. Evidence: zlob src/walker/worker.zig#L770-L771 and #L843-L886; test/test_gitignore.zig#L354-L397; upstream fff README at commit a0ad633f, line 755
- **zlob's ignore matching is byte-exact and always case-sensitive, also on case-insensitive volumes; its own test pins this as a known gap against git.**
  - Basis: read-on-web. Evidence: https://github.com/dmtrKovalenko/zlob/blob/dc8b987eaa783346d03ef36dbac7ea6dcbc4baca/rust/tests/git_compat_known_gaps.rs#L32-L72
- **disable_git makes discover_scm return None, adds SKIP_GITIGNORE | NO_GIT_EXCLUDE | NO_GIT_GLOBAL, and, because use_non_git_defaults becomes false, also drops SKIP_HIDDEN and IGNORED_DIRS, for repositories and non-repositories alike. Entries named .git are still skipped and .ignore files still apply.**
  - Basis: read-in-source. Evidence: fff-search-0.12.1/src/file_picker.rs:2345-2352; src/walk/zlob.rs:36-46, 60-64, 95-98, 151-153; src/walk/mod.rs:451-464 (upstream test expects from-dot still excluded and nothing under .git/)
- **disable_ignore_files only adds WalkFlags::SKIP_DOT_IGNORE: files named .ignore stop counting; .gitignore, info/exclude and the global excludes file are unaffected.**
  - Basis: read-in-source. Evidence: fff-search-0.12.1/src/walk/zlob.rs:41-43; zlob rust/src/walk.rs#L78-L79; src/walker/worker.zig#L676
- **The ripgrep walker is configured with hidden(backend.is_none()), git_ignore, git_exclude, git_global and ignore all true, follow_links(follow_symlinks), threads(threads). The ignore-crate defaults left in place are parents = true, require_git = true, no depth limit, same_file_system = false.**
  - Basis: read-in-source. Evidence: fff-search-0.12.1/src/walk/ripgrep.rs:23-32; ignore-0.4.35/src/dir.rs:838-848; src/walk.rs:583-596
- **.gitignore files outside any repository are not applied by the ripgrep walker (require_git) and are applied by the zlob walker.**
  - Basis: read-on-web. Evidence: ignore-0.4.35/src/dir.rs:602-603, 621-627 (read in source); zlob src/walker/types.zig#L231-L234 and test/test_walk.zig#L293-L361 (read on web)
- **The zlob walker never sets GITIGNORE_PARENTS, so ignore files above the location (for example the root .gitignore of a repository the location is a subfolder of) are not read; the ignore crate reads them.**
  - Basis: inferred. Evidence: fff-search-0.12.1/src/walk/zlob.rs:37-49 (the only flags set); zlob src/walker/walker.zig#L344-L346; ignore-0.4.35/src/dir.rs:204-274 and :842. Consequence not executed.
- **fff-search 0.12.1's build script panics when its zlob feature is on and a `zig` program cannot be started, although zlob 1.8.4 links a prebuilt library and its README says Zig is not needed. This Mac has no zig on PATH.**
  - Basis: read-in-source. Evidence: fff-search-0.12.1/build.rs:19-26 and :47-54; zlob rust/README.md (Requirements) and rust/build.rs#L51-L74; `which zig` returned not found
- **With both features enabled the zlob walker is used; the ripgrep walker is compiled only under all(not(zlob), ripgrep); enabling neither is a compile_error.**
  - Basis: read-in-source. Evidence: fff-search-0.12.1/src/walk/mod.rs:11-19; src/ignore.rs:67; src/lib.rs:100-104
- **The zlob feature also changes the query-glob matcher. Under ripgrep every glob is a globset matcher. Under zlob a glob goes to zlob with RECOMMENDED|PERIOD|MATCH_BASENAME unless needs_globset() routes it to globset (it has a '/' and either a '{' or no ** segment, or it contains one of four special bracket classes).**
  - Basis: read-in-source. Evidence: fff-search-0.12.1/src/index/constraints.rs:151-168, 383-418, 518-555, 575-606
- **The same glob functions serve watch-subscription globs, and fff-query-parser's has_wildcards looks for the same characters (* ? [ {) in both builds.**
  - Basis: read-in-source. Evidence: fff-search-0.12.1/src/watcher/watch.rs:2, 94, 173, 206, 230; fff-query-parser-0.12.1/src/glob_detect.rs:8-18
- **On Windows the ignore crate treats the HIDDEN file attribute as hidden while zlob looks at the dot-name only, and zlob does not descend directory symlinks or junctions on Windows.**
  - Basis: read-on-web. Evidence: ignore-0.4.35/src/pathutil.rs:19-39, 56-76; zlob src/walker/worker.zig#L745 and #L1343-L1345; src/walker/types.zig#L225-L227
- **Both walkers drop per-directory errors silently. Only the zlob walker can fail as a whole (Error::WalkFailed); ScanJob::run then logs 'scan walk failed' and returns without committing an index.**
  - Basis: read-in-source. Evidence: fff-search-0.12.1/src/walk/ripgrep.rs:52-54; src/walk/zlob.rs:51-52, 71-73, 189-193; src/scan.rs:225-239; zlob rust/src/walk.rs#L321 (errfunc: None)
- **walk_filesystem sorts the walker's output (files by directory then name, directories by path) before building the index, so the walker's emission order does not reach search results.**
  - Basis: read-in-source. Evidence: fff-search-0.12.1/src/file_picker.rs:2406-2420
- **fff passes the indexing pool's thread count (half the cores, at least 2, by default). The ignore crate starts exactly that many threads; zlob treats it as an upper bound, caps the pool at 8 on macOS and starts at most 6 workers unless the walk is I/O-bound. zlob's scan counter advances in steps of 13 per worker.**
  - Basis: read-in-source. Evidence: fff-search-0.12.1/src/file_picker.rs:2388-2389; src/parallelism.rs:50-55; ignore-0.4.35/src/walk.rs:1581-1587; zlob src/walker/walker.zig#L231-L262 and src/walker/worker.zig#L53-L60; fff-search-0.12.1/src/walk/zlob.rs:16, 183-185, 204
- **Only new_with_shared_state_and_ignore_options accepts ignore options. FilePicker::new and new_from_snapshot construct with the defaults, there is no setter, rescans reuse the picker's options, and no test in the pinned crate exercises extra_ignore or disable_ignore_files.**
  - Basis: read-in-source. Evidence: fff-search-0.12.1/src/file_picker.rs:1066-1068, 1154-1159, 848-851; src/file_picker/layer_ops.rs:425-440 (`Default::default()` at :438); src/scan.rs:119-129; grep over src/ and tests/ finds only src/walk/mod.rs:398-465 (disable_git)

## Where the write-up is wrong or incomplete

- Build: the write-up says zlob ships prebuilt libraries and needs Zig only without one. That is true of the zlob crate, but fff-search 0.12.1's own build.rs (lines 19-26) panics whenever its zlob feature is on and a `zig` program cannot be started. Every build machine and CI runner needs a zig on PATH; this Mac has none.
- The write-up treats the built-in folder list as the same under both walkers. It is not. The ripgrep walker matches each entry at any depth (!**/<entry>/). The zlob walker passes the entries verbatim as gitignore lines, so every entry with a slash (all 14 Library/... entries, target/debug, go/pkg/mod, AppData/Local, bin/Debug ...) is anchored to the location root. Switching the walker alone therefore changes what is indexed for locations above the home folder (/, /Users) and for build folders below the root. Inferred from source, not run.
- '!Library/Preferences should bring that folder back' holds in my trace only when the location root directly contains Library (the home folder), only in exactly that letter case, and only because Library is not a dot-name. For a location of / or /Users the built-in rule does not match the per-user folder under zlob in the first place.
- 'the hidden-file skip stay[s]' is right but understated: no extra_ignore rule can bring back a hidden file or folder (zlob checks the dot-name before any rule), and no rule can bring back a child of a folder that stays excluded. The only way to get hidden files in a non-repository location is disable_git.
- 'disable_git on a non-repository ... so everything but .git is indexed' is incomplete: .ignore files still apply unless disable_ignore_files is also set, and extra_ignore still applies. It also drops the whole built-in list, so ~/Library/Caches, Containers, .cargo/registry, node_modules and the rest all come in unless fffinder re-adds them as extra_ignore rules.
- 'on a location that is a repository it turns git handling off' leaves out the main effect: every file the repository's .gitignore, info/exclude and global excludes left out is indexed, in nested repositories too, and git status and git recency stop for that location.
- The problem statement says the index leaves out 'files a .gitignore excludes'. Under today's ripgrep walker a .gitignore counts only inside a git repository; .ignore files, .git/info/exclude and the global excludes file also count; symlinks are not indexed unless Follow symlinks is on. Under zlob a .gitignore outside any repository starts counting too.
- The write-up does not mention that the zlob feature also swaps the matcher for globs in search queries (every slash-free glob and every glob with a ** segment moves from globset to zlob), for fffinder's Search Only in <folder> scope globs, and for watch-subscription globs. The manual documents glob behaviour, so this needs its own tests.
- The write-up does not mention that a location that is a subfolder of a repository loses the repository root's ignore rules under zlob (no GITIGNORE_PARENTS). This affects temporary indexes of repository subfolders. Inferred, not run.
- Test plan: 'node_modules or target/debug serve' is not safe under zlob. target/debug is skipped only at <root>/target/debug, so a test that expects a deeper target/debug to be skipped by default will fail. node_modules (any depth) is the portable choice.
- Plan step 5 wants the manual to carry the full folder list: IGNORED_DIRS is pub(crate) in a private module, so fffinder has to keep its own copy and cannot check it against the library at compile time.
- Plan step 3: FilePicker::new_from_snapshot, which fffinder's saved indexes use, always builds the picker with default ignore options and offers no way to pass any. Keying the saved index by the rules is therefore necessary, as the write-up says, and the opened snapshot picker will not carry the location's options.
- The write-up attributes 'a ! prefix re-includes a path' to fff's README. That sentence is in the upstream repository README (line 755 at the crate's commit), which adds that ignored parent directories must be re-included too. The README shipped in the pinned crate says nothing about it, and the pinned crate has no test that uses extra_ignore.

## Open questions

- Is the root-anchored matching of the built-in list under zlob intended upstream, or an oversight? The ripgrep side adds **/ and the zlob side does not, and upstream main is identical to 0.12.1 here. fffinder could restore any-depth behaviour itself by adding **/-prefixed copies of the list as extra_ignore rules, but that only works for locations where it wants them.
- Does fffinder build and link with the zlob feature on all three systems, with the prebuilt library and a zig on PATH only to satisfy fff-search's build script? Nothing was built.
- Does enabling both features (ripgrep and zlob) compile cleanly? The cfg structure says yes; not built.
- How large do the index, scan time, memory and watcher load become for a home folder and for / under zlob, with and without disable_git? Not measured.
- Does zlob's glob matcher agree with globset on what docs/manual.md promises (* and ? stop at /, slash-free globs match names at any depth) and on the patterns fffinder generates: [xX] case classes, the [*] [?] [[] []] escapes from folder_glob, leading-dot folders, names with spaces or non-ASCII letters? I read the routing, not the matcher.
- On macOS, does the zlob scanner list iCloud Drive files that are not downloaded? It silently skips any entry for which getattrlistbulk reports a per-entry error (scan_darwin.zig#L257-L261); I could not tell from source whether that happens for such files.
- Can a deep or wide tree exhaust file descriptors under zlob (it keeps a parent folder open while its children are queued), and would the resulting failed opens go unnoticed? Not measured.
- How should a rule typed in Settings be compared with names on disk that differ only in letter case or in Unicode normalisation (NFC against NFD)? zlob compares bytes.
- Should hidden files in a non-repository location be reachable without disable_git? fff-search 0.12.1 offers no such combination; it would need an upstream change or accepting disable_git plus re-added exclusions.
- Was IGNORED_DIRS really the same in 0.11.0? The write-up says so; 0.11.0 is not in the local registry and I did not check.

## Risks

- Build break: with the zlob feature on, fff-search's build script panics on any machine without a `zig` program on PATH, including this Mac and any CI runner that does not install one.
- Index growth and watcher noise for Index Entire Disk and for any location above the home folder: under zlob the per-user Library/Caches, Containers, Application Support, Group Containers and similar folders are no longer skipped by the built-in list (inferred).
- Silent loss of results after the switch: stray .gitignore files outside repositories start hiding files under zlob (a ~/.gitignore, or one in an unpacked source tree).
- Silent gain of unwanted results: a location or temporary index that is a subfolder of a repository no longer honours the repository root's .gitignore under zlob, so node_modules, build output and the like inside it get indexed (inferred).
- Windows: zlob ignores the HIDDEN attribute, so folders such as AppData are skipped only where the anchored built-in entries match; and with Follow symlinks on, zlob does not descend directory symlinks or junctions on Windows.
- With Follow symlinks on, zlob visits each physical directory once and the path it appears under can depend on thread scheduling, so results may differ between scans; a followed directory link may also be missing from folder results.
- Query-glob regressions: most user globs and all Search Only in <folder> scope globs move from globset to zlob's matcher; any divergence shows up as wrong search results rather than an error.
- Rules fail silently: a mistyped, wrongly cased, backslash-separated (Windows) or unparseable extra_ignore line is accepted and does nothing; a line starting with # is a comment; a rule containing a newline becomes two rules. fff validates only NUL bytes, so Settings has to validate and explain.
- A `!` rule for a child of an excluded folder, or for a hidden folder, does nothing; users will expect it to work unless Settings says otherwise.
- disable_git on a home folder or on / drops the whole built-in list and every .gitignore at once; without re-added exclusions the index may grow by millions of files.
- A failed zlob walk (in practice out of memory) leaves the location with an empty index and only a log line; fffinder would show a finished scan with no files.
- extra_ignore and disable_ignore_files have no test in the pinned Rust crate; fffinder would be an early Rust consumer of this path.
- The zlob code was read on the web at the commit the crate records, not from the artefact that would be linked; the prebuilt static library could not be inspected.
- The watcher's new-directory walk applies the anchored built-in entries relative to the new folder when extra_ignore is empty, which can disagree with the next full scan (inferred).

---

## The full digest

# Walkers and ignore rules in fff-search 0.12.1 (as pinned by fffinder at 9ee5c9d)

## 0. Sources and limits

Tags: **[SRC]** read in a local source file, **[WEB]** read on a public page, **[INF]** inferred from the cited lines. Nothing was built or run.

Local sources:
- FFF = `~/.cargo/registry/src/index.crates.io-*/fff-search-0.12.1`
- QP = `~/.cargo/registry/src/index.crates.io-*/fff-query-parser-0.12.1`
- GREP = `~/.cargo/registry/src/index.crates.io-*/fff-grep-0.12.1`
- IGN = `~/.cargo/registry/src/index.crates.io-*/ignore-0.4.35` (the version in `Cargo.lock:4299-4300`)
- GS = `~/.cargo/registry/src/index.crates.io-*/globset-0.4.22`

**zlob is not on this machine.** It is not in the cargo registry and not in fffinder's `Cargo.lock` (0 matches), because the feature was never enabled. fff-search pins `zlob = "=1.8.4"` (FFF/Cargo.toml:358-360). I read zlob 1.8.4 on the web:
- docs.rs: https://docs.rs/zlob/1.8.4/zlob/walk/
- GitHub at the commit the published crate records (`dc8b987eaa783346d03ef36dbac7ea6dcbc4baca`, per https://docs.rs/crate/zlob/1.8.4/source/.cargo_vcs_info.json).
- ZLOB below = https://github.com/dmtrKovalenko/zlob/blob/dc8b987eaa783346d03ef36dbac7ea6dcbc4baca (the crate ships the repo's `src/` as `zig-src/`).

I spot-checked the two most load-bearing passages (hidden check order in `walker/worker.zig`, anchoring in `gitignore.zig`) against docs.rs's copy of the published crate: same code. The prebuilt static library that would normally be linked could not be inspected.

FFF `src/ignore.rs`, `src/walk/zlob.rs`, `src/walk/ripgrep.rs` and `build.rs` are byte-identical to upstream at the crate's commit (a0ad633f, FFF/.cargo_vcs_info.json) and to upstream `main` on the day of reading. docs.rs "latest" for fff-search is 0.12.1.

`src/walk/` holds exactly `mod.rs` (466 lines), `ripgrep.rs` (95), `zlob.rs` (217).

## 1. IGNORED_DIRS

**[SRC]** FFF/src/ignore.rs:3-65, `pub(crate) const IGNORED_DIRS: &[&str]`. The doc comment says the directories are excluded when walking a non-git root. The list, exactly as written:

Every OS (15):
`"node_modules"`, `"__pycache__"`, `"venv"`, `".venv"`, `"target/debug"`, `"target/release"`, `"target/rust-analyzer"`, `"target/criterion"`, `"go/pkg/mod"`, `".cargo/registry"`, `".rustup/toolchains"`, `".gradle/caches"`, `".m2/repository"`, `".npm/_cacache"`, `".pub-cache"`

`#[cfg(not(target_os = "windows"))]` (1): `".local/state"`

`#[cfg(target_os = "macos")]` (14):
`"Library/Application Support"`, `"Library/Caches"`, `"Library/Containers"`, `"Library/Group Containers"`, `"Library/pnpm"`, `"Library/Metadata"`, `"Library/Developer/CoreSimulator"`, `"Library/Android"`, `"Library/Logs"`, `"Library/Daemon Containers"`, `"Library/Trial"`, `"Library/Preferences"`, `"Library/Messages"`, `"Library/IdentityServices"`

`#[cfg(target_os = "windows")]` (6): `"bin/Debug"`, `"bin/Release"`, `"Program Files"`, `"Program Files (x86)"`, `"AppData/Local"`, `"AppData/Roaming"`

Totals: macOS 30, Linux 16, Windows 21. The write-up's list is correct.

The const is `pub(crate)` in a private module (`mod ignore;`, FFF/src/lib.rs:166). fffinder cannot read it from the library, so the manual's full list has to be kept by hand.

The same list is matched in **three different ways**:

| Where | How it matches | Lines |
|---|---|---|
| ripgrep walker | Override glob `!**/<entry>/` per entry. Directories only, any depth below the root. Applied only when the location is not in a git repository. Overrides have the highest precedence in the ignore crate, so nothing re-includes them. | **[SRC]** FFF/src/ignore.rs:67-80, FFF/src/walk/ripgrep.rs:34-38, IGN/src/dir.rs:557-566, IGN/src/overrides.rs:97-110, IGN/src/gitignore.rs:513-597 |
| zlob walker | Entries passed verbatim as gitignore lines, then the caller's `extra_ignore`. Applied only when `backend.is_none() && !disable_git`. A slash-free entry matches a file or folder of that name at any depth. An entry with a slash is anchored: it matches only the exact root-relative path. | **[SRC]** FFF/src/walk/zlob.rs:36, 59-74. **[WEB]** ZLOB/src/gitignore.zig#L712-L724, #L404-L430, #L903-L907 |
| watcher fallback `is_non_code_directory` | Case-sensitive substring of the base-relative path (`path_str.contains(dir)`), so `venv` matches any path containing those letters. Used only when the picker has no walker rules, no repository and `disable_git` is off. | **[SRC]** FFF/src/ignore.rs:82-97, FFF/src/watcher/background_watcher.rs:1053-1062 |

"Not in a git repository" means libgit2's `Repository::discover` finds no repository at or above the location. A location that is a subfolder of a repository counts as a repository (**[SRC]** FFF/src/scm/backend.rs:54-71, FFF/src/scm/git/backend.rs:12-27).

## 2. The ripgrep walker (today's)

**[SRC]** FFF/src/walk/ripgrep.rs:14-95. Builder at :23-32: `.hidden(backend.is_none())`, `.git_ignore(true)`, `.git_exclude(true)`, `.git_global(true)`, `.ignore(true)`, `.follow_links(follow_symlinks)`, `.threads(threads)`. Crate defaults left in place: `parents: true`, `require_git: true`, `ignore_case_insensitive: false` (IGN/src/dir.rs:838-848), `max_depth: None`, `same_file_system: false` (IGN/src/walk.rs:583-596).

- **Hidden files:** skipped only when the location is not in a repository. Hidden means a dot-name; on Windows also the HIDDEN attribute (IGN/src/pathutil.rs:19-39, 56-76). The hidden test runs after the rules and only when no rule matched, so a `!` line in a `.ignore` file can bring a hidden entry back (IGN/src/dir.rs:527-536; comment at ripgrep.rs:90).
- **`.gitignore`:** applies only where some directory in the chain holds `.git` or `.jj` (`require_git`, IGN/src/dir.rs:386-398, 602-603, 621-627). A stray `.gitignore` outside every repository is not applied. Rules stop at the nearest `.git` going up.
- **`.ignore`:** always applies, outranks git rules (IGN/src/dir.rs:721-726), and is also read from ancestors above the location (`parents`, IGN/src/dir.rs:204-274).
- **`.git/info/exclude`, global excludes:** on, inside repositories only (IGN/src/dir.rs:461-482, 712-719). The global file's anchored patterns are relative to the process working directory (IGN/src/walk.rs:522-534).
- **Nested repositories in a non-repo location:** their own rules apply inside them; the built-in list and the hidden skip apply everywhere.
- **`.git`:** in a repository location the walker descends into `.git` and fff discards each entry (ripgrep.rs:59-63, 73; FFF/src/scm/mod.rs:84-88).
- **Symlinks:** off means symlinks are not indexed at all. On means file links are indexed with the target's metadata and directory links are descended; only a link to an ancestor is refused (IGN/src/walk.rs:1931-1950, 2087-2118).
- **Depth:** unlimited. **Mount points:** crossed.
- **Special files:** only `ft.is_file()` is indexed (ripgrep.rs:56).
- **Errors (permission, loops, broken links):** dropped silently (`let Ok(entry) = result else { return Continue }`, ripgrep.rs:52-54). The function always returns `Ok`.

**FilePickerIgnoreOptions:** the parameters are named `_ignore_options` and `_scope` and are never read (ripgrep.rs:20-21). `FilePicker::new_with_shared_state_and_ignore_options` (FFF/src/file_picker.rs:1154-1159) checks first, before creating anything (:1160-1177):

- non-empty `extra_ignore` gives `Error::WalkFailed("extra ignore rules require the zlob walker")`
- `disable_git || disable_ignore_files` gives `Error::WalkFailed("disabling Git or .ignore files requires the zlob walker")`
- any rule containing NUL gives `Error::WalkFailed("extra ignore rules cannot contain NUL bytes")` (both builds)

Display is `Filesystem walk failed: {0}` (FFF/src/error.rs:126-127). The write-up is confirmed; there are two distinct messages.

## 3. The zlob walker

**[SRC]** FFF/src/walk/zlob.rs:27-217.

```
use_non_git_defaults = backend.is_none() && !ignore_options.disable_git      (:36)
flags = GITIGNORE                                                           (:37)
disable_git          -> | SKIP_GITIGNORE | NO_GIT_EXCLUDE | NO_GIT_GLOBAL   (:38-40)
disable_ignore_files -> | SKIP_DOT_IGNORE                                   (:41-43)
use_non_git_defaults -> | SKIP_HIDDEN                                       (:44-46)
follow_symlinks      -> | FOLLOW_SYMLINKS                                   (:47-49)
rules = (IGNORED_DIRS if use_non_git_defaults) ++ extra_ignore              (:59-74)
```

Never set: `GITIGNORE_PARENTS`, `KEEP_GIT_DIR`, `ABORT_ON_ERROR`, a depth limit, an error callback (the binding passes `errfunc: None`, ZLOB/rust/src/walk.rs#L321).

### 3.1 Order of rules per directory entry

**[WEB]** ZLOB/src/walker/worker.zig#L723-L887:

1. **Hidden**, L745: `if (!opts.include_hidden and name[0] == '.') return;`. First and absolute. Name-based only.
2. **`.git` directory**, L762: always skipped in fff's configuration.
3. **Extra rule set** (built-ins, then `extra_ignore`, one gitignore document), L764-L772. If it gives a verdict, that is final both ways: ignored means skipped and pruned; a matching `!` line means kept and on-disk rules are not consulted. Inside the document the last matching line wins (ZLOB/src/gitignore.zig#L956-L961).
4. **On-disk rules**, only if step 3 gave no verdict (L773-L779; ZLOB/src/walker/ignore_rules.zig#L20-L43). The nearest matching `.ignore` wins outright. Otherwise the nearest matching git node within the nearest `.git`/`.jj` boundary. A git node is `core.excludesFile`, then `info/exclude`, then that folder's `.gitignore` (worker.zig#L1097).
5. fff's visitor then drops anything named `.git`, applies the watcher's scope, keeps regular files (and link targets when following), and records directories (zlob.rs:95-153).

An ignored directory is not descended, so nothing below it can be re-included.

### 3.2 Pattern syntax for `extra_ignore`

**[WEB]** ZLOB/src/gitignore.zig#L649-L782. Rules are joined with `\n` (ZLOB/rust/src/walk.rs#L241-L250).

- A newline inside one rule makes two rules. A trailing `\r` is dropped.
- An empty line or one starting with `#` is ignored. `\#` and `\!` give literal characters.
- Trailing unescaped spaces are trimmed; leading spaces are kept.
- A leading `!` negates. A bare `!` is ignored.
- A trailing `/` restricts the rule to directories.
- A leading `/`, or a `/` anywhere else, anchors the rule to the location root. `a/b` equals `/a/b`.
- No slash: matched against the entry name at any depth.
- `**/name` with no further slash is rewritten to `name` (L702-L710). `a/**/b` spans zero or more folders. A trailing `/**` needs at least one segment, so it matches the contents and not the folder (ZLOB/src/path_matcher.zig#L112-L118).
- `*`, `?`, `[...]` are byte-wise within one segment.
- **Case:** always byte-exact, also on case-insensitive volumes. zlob's own test pins this as a known gap against git (ZLOB/rust/tests/git_compat_known_gaps.rs#L32-L72).
- A line that fails to parse is silently dropped. fff validates only NUL.

### 3.3 Does `!` bring a built-in folder back? (traced, not executed)

- **`!Library/Preferences`** **[INF]**: both the built-in line and the negation are anchored literals under the same hash-map key; the later one replaces the earlier (gitignore.zig#L404-L414), the lookup returns "not ignored" (#L903-L907), and the folder is reported and descended. It works only for `<root>/Library/Preferences`, that is, when the location is the home folder. `!/Library/Preferences` and `!Library/Preferences/` also work. `!library/preferences` does not.
- **`!node_modules`** **[INF]**: replaces the built-in basename literal. Every `node_modules` at any depth comes back, including inside nested repositories whose `.gitignore` excludes it, because the extra verdict pre-empts on-disk rules.
- **`!**/node_modules/`** **[INF]**: rewritten to `!node_modules/`. Directories of that name at any depth come back.
- **`!**/Library/Preferences/`** **[INF]**: an anchored wildcard with a later index than the built-in. Any directory path ending in `Library/Preferences` comes back, the root-level one included.
- **In a repository location** the built-in list is not applied at all (zlob.rs:60-64). A `!` rule there overrides the repository's `.gitignore` for the entry it matches.
- **Limits:** no rule re-includes a hidden entry while SKIP_HIDDEN is on, or `.git`, or a child of a folder that stays excluded (ZLOB/test/test_gitignore.zig#L354-L397). The upstream README at the crate's commit says the same about parents (line 755).

The pinned crate has **no test** that uses `extra_ignore`, `disable_ignore_files` or `new_with_shared_state_and_ignore_options`. Only `disable_git` has one (FFF/src/walk/mod.rs:398-465).

## 4. disable_git and disable_ignore_files

**disable_git** **[SRC]**:
- `FileSync::discover_scm(.., disabled)` returns `None` (FFF/src/file_picker.rs:2345-2352). There is no repository handle, git status or git recency (FFF/src/scan.rs:210, 268).
- `use_non_git_defaults` becomes false whether or not the location is a repository (zlob.rs:36). So there is no SKIP_HIDDEN (:44-46) and no IGNORED_DIRS (:60-64).
- `.gitignore`, `info/exclude` and the global excludes file are all off, everywhere in the walk, nested repositories included (:38-40).
- Anything named `.git` is skipped (:95-98, :151-153).
- `.ignore` files **still apply**. `extra_ignore` still applies.
- The watcher no longer rescans on `.gitignore` changes (FFF/src/watcher/background_watcher.rs:471-475).

Upstream's test asserts this: with `disable_git`, `from-gitignore`, `from-exclude` and `from-global` are indexed, `from-dot` (excluded by `.ignore`) is not, and nothing under `.git/` is (FFF/src/walk/mod.rs:451-464).

- **Non-repository:** the write-up's "everything but `.git`" needs correcting to "everything but `.git`, what `.ignore` files exclude, and what `extra_ignore` excludes". Symlinks (unless followed), special files, unreadable folders and over-long paths stay out as always.
- **Repository:** hidden files were already in and the built-in list was never applied. What changes is that every git-ignored file comes in and git status and recency go away.
- **[INF]** There is no combination that includes hidden files in a non-repository location while still honouring `.gitignore`: SKIP_HIDDEN is on exactly when `backend.is_none() && !disable_git`.

**disable_ignore_files** **[SRC]** zlob.rs:41-43: only `SKIP_DOT_IGNORE`. Files named `.ignore` stop counting. Nothing else changes. The watcher no longer rescans on `.ignore` changes.

## 5. What changes when only the walker is switched

1. **Built-in list scope.** **[INF]** Under zlob, entries with a slash apply only directly under the location root. For a location of `/` (fffinder's Index Entire Disk, `src/finder/dialogs.rs:461-464`) or `/Users`, per-user `Library/Caches`, `Library/Containers`, `Library/Application Support` and `Library/Preferences` become indexed; only `/Library/...` is skipped. `target/debug`, `bin/Debug` and the like below the root are no longer skipped. For the default location (home, `crates/fffinder-core/src/config.rs:474-476`) the `Library/...` entries behave as before.
2. **`.gitignore` outside repositories.** ripgrep ignores them; zlob honours them (**[WEB]** ZLOB/src/walker/types.zig#L231-L234, ZLOB/test/test_walk.zig#L293-L361). A `~/.gitignore`, or one in an unpacked source archive, starts hiding files.
3. **Ancestor rules.** **[INF]** zlob does not read ignore files above the location (ZLOB/src/walker/walker.zig#L344-L346). A location that is a subfolder of a repository loses the repository root's `.gitignore`, `info/exclude` and global excludes, and has no built-in list either. This matters for temporary indexes of repository subfolders.
4. **Hidden.** On Windows zlob does not look at the HIDDEN attribute. A `!` line in `.ignore` no longer brings back a hidden entry.
5. **`.git`.** zlob prunes it; ripgrep walks it and discards.
6. **Symlinks with Follow on.** zlob visits each physical directory once, and which path wins can depend on scheduling (worker.zig#L796-L810). On Windows zlob does not descend directory links (types.zig#L225-L227, worker.zig#L1343-L1345). **[INF]** A followed directory link is not recorded as a directory unless it holds files directly (zlob.rs:109-137, FFF/src/file_picker.rs:2576-2584).
7. **Global excludes.** Anchored patterns are relative to the worktree root under zlob, to the process working directory under ripgrep. zlob also reads the repository's own `core.excludesFile`; upstream's test for that is zlob-only (FFF/src/walk/mod.rs:344-396). A symlinked `.gitignore` is not followed by zlob (worker.zig#L1058-L1065).
8. **Watcher filter.** **[INF]** Under zlob a successful walk always yields rules (zlob.rs:206-210), so the watcher always filters with the walker's rules, never libgit2. Each query does an `lstat` (ZLOB/src/walker/ignore_rules.zig#L97-L98). The extra rules are part of those rules (#L104-L135), so a re-included folder passes the filter.
9. **New-directory walks.** **[INF]** With empty `extra_ignore` the watcher walks a new folder as its own root (background_watcher.rs:877-894), so the anchored built-ins apply relative to that folder, unlike in a full scan.
10. **Order of results.** No change: fff sorts the walker's output before building the index (FFF/src/file_picker.rs:2406-2420).
11. **Threads and batching.** fff passes the indexing pool's size (half the cores, at least 2; FFF/src/parallelism.rs:50-55, file_picker.rs:2388-2389). The ignore crate starts that many threads and takes one shared lock and one extra stat per file (ripgrep.rs:42-45, 65). zlob caps the pool at 8 on macOS and starts at most 6 workers unless I/O-bound (ZLOB/src/walker/walker.zig#L231-L262), gets size and mtime with the listing (zlob.rs:56-57), and uses per-worker shards. The scan counter moves in steps of 13 per worker (zlob.rs:16, 183-185, 204).
12. **Errors.** Per-directory errors are silent in both. Only zlob can fail as a whole (zlob.rs:51-52, 71-73, 189-193). `ScanJob::run` then logs "scan walk failed" and returns without committing (FFF/src/scan.rs:225-239): an empty index on a first scan, the old one on a rescan. **[INF]** In fff's configuration that is in practice only out-of-memory.
13. **Deep trees.** zlob does not descend once the absolute path reaches 1024 bytes on macOS, 4096 elsewhere (types.zig#L13-L16, worker.zig#L749-L755, #L846). **[INF]** It keeps a parent folder's descriptor open while its children are queued (worker.zig#L72-L86; LIFO queue, ZLOB/src/walker/queue.zig#L113-L123); a failed open is silent.
14. **Memory.** zlob keeps every parsed ignore file for the picker's life (ignore_rules.zig#L10-L18). Not measured.
15. **macOS listing.** An entry for which `getattrlistbulk` reports a per-entry error is skipped silently (ZLOB/src/walker/scan_darwin.zig#L257-L261).

## 6. Outside the walker: query globs

**[SRC]** FFF/src/index/constraints.rs.

- **ripgrep only:** `GlobPattern = globset::GlobMatcher` (:156-157). `compile_globset` (:593-606) prefixes `**/` to a slash-free pattern and sets `literal_separator(true)`.
- **zlob:** `compile_one` (:518-526) and `match_glob_pattern` (:535-550) use `zlob::ZlobPattern::compile` / `zlob::zlob_match_paths_indices` with `RECOMMENDED | PERIOD | MATCH_BASENAME` (:166-168), unless `needs_globset` (:575-589) routes to globset. That happens when the pattern has a `/` and either a `{` or no `**` segment, or when it contains one of the classes `[{]`, `[}]`, `[,]`, `[\]`.

So after the switch, **zlob's matcher handles** every slash-free glob (`*.textClipping`, `*notes*`, fffinder's case-folded `*[tT][aA][xX]*`) and every glob with a `**` segment. That includes fffinder's scope globs from `folder_glob` (`crates/fffinder-core/src/engine.rs:3869-3882`, `name/.../**`) unless the folder name contains `{`, `}` or a backslash. Globs like `src/*.rs` stay on globset.

Upstream's stated reasons for the split are comments at :577-578 and :584, and at :159-164 for the two extra flags. Upstream tests that both builds must pass: FFF/tests/slashless_glob_test.rs, FFF/tests/dotdir_glob_constraint_test.rs, FFF/tests/path_separator_constraint_test.rs.

Both matchers are byte-wise for `?` and classes (GS/src/glob.rs:696; ZLOB/src/fnmatch.zig#L162-L180). I did not audit zlob's compiled-pattern matcher against the behaviours in `docs/manual.md:363-378`.

The same functions serve watch-subscription globs (FFF/src/watcher/watch.rs:2, 94, 173, 206, 230).

Glob detection does not change: QP/src/glob_detect.rs:8-18 looks for `*`, `?`, `[`, `{` in both builds. fff-grep has no features (GREP/Cargo.toml).

## 7. Both features together

**[SRC]** Yes. The zlob walker is used whenever `zlob` is on (FFF/src/walk/mod.rs:11-19). The ripgrep walker and `non_git_repo_overrides` compile only under `all(not(zlob), ripgrep)` (FFF/src/ignore.rs:67). Enabling neither is a `compile_error!` (FFF/src/lib.rs:100-104). The query parser states that zlob overrides ripgrep when set (QP/Cargo.toml.orig:16). Both features pull in globset (FFF/Cargo.toml.orig:63, 69).

**[INF]** With both on, the ignore crate is compiled and unused by fff-search. It stays in fffinder's graph anyway through `globwalk` (`Cargo.lock:2658-2664`).

fff-search is declared once at `Cargo.toml:13` under `[workspace.dependencies]`, so features have to be set there.

## 8. Build requirement the write-up misses

**[SRC]** FFF/build.rs:19-26: when `CARGO_FEATURE_ZLOB` is set and `zig version` cannot be started, the build script panics with "The `zlob` feature is enabled but Zig is not installed. ...". The probe (:47-54) only checks that a `zig` program can be spawned.

**[WEB]** zlob 1.8.4 itself links a prebuilt library and its README says Zig is not needed (ZLOB/rust/README.md; ZLOB/rust/build.rs#L51-L74). The prebuilt crates carry `aarch64-apple-darwin`, `x86_64-apple-darwin`, `x86_64`/`aarch64`/`i686-pc-windows-msvc` and the common Linux targets (docs.rs source listings of `zlob-prebuilt-*` 1.8.4).

So zlob needs no Zig on fffinder's three systems, but fff-search's own script still demands a `zig` on PATH on every build machine. This Mac has none (`which zig`: not found).

## 9. API facts for the build

- `FilePickerIgnoreOptions { extra_ignore: Arc<[String]>, disable_git: bool, disable_ignore_files: bool }`, `Clone + Debug + Default` (FFF/src/file_picker.rs:699-708); read back with `picker.ignore_options()` (:848-851). No setter: changing a location's rules means a new picker.
- Only `new_with_shared_state_and_ignore_options` takes options. `FilePicker::new` (:1066-1068) and `FilePicker::new_from_snapshot` (FFF/src/file_picker/layer_ops.rs:425-440, `Default::default()` at :438) use the defaults. fffinder's saved indexes open through `new_from_snapshot` (`crates/fffinder-core/src/saved_index.rs:136-148`).
- `import_base`'s doc comment puts checking the snapshot's ignore policy on the caller (layer_ops.rs:460-464). That supports keying saved indexes by the rules.
- Rescans reuse the picker's options (FFF/src/scan.rs:119-129).
- fffinder builds pickers at `crates/fffinder-core/src/engine.rs:88` with `picker_options` at :300-317.
- Upstream regression tests for the two issues the write-up names are in the pinned source: #982 at FFF/src/walk/mod.rs:273-342 (both builds), #874 at :344-396 (zlob only). Not run.
