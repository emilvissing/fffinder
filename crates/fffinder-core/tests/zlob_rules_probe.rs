//! A probe, not a test of fffinder: what fff-search's index rules
//! ([`FilePickerIgnoreOptions`]) do on its zlob walker, run over small trees
//! in the temp folder that are in no git repository. Each test prints what
//! the index holds and asserts it, so that a later fff-search that behaves
//! another way is noticed. It needs fff-search built with the zlob feature:
//! on the default features the library refuses every rule.

use fff_search::file_picker::{FFFMode, FilePicker};
use fff_search::{FilePickerIgnoreOptions, FilePickerOptions, SharedFilePicker, SharedFrecency};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How long a scan or a watcher gets before a probe gives up on it.
const PATIENCE: Duration = Duration::from_secs(20);

/// An empty folder for one probe.
fn probe_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("fff-rules-probe-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Make each of `files`, paths inside `dir`, and the folders they are in.
fn make_files(dir: &Path, files: &[&str]) {
    for file in files {
        let path = dir.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "1").unwrap();
    }
}

fn git_init(dir: &Path) {
    let git = std::process::Command::new("git")
        .args(["init", "-q"])
        .arg(dir)
        .output()
        .unwrap();
    assert!(git.status.success(), "git init");
}

/// The rules of one index, as the library takes them.
#[derive(Default, Clone, Copy)]
struct Rules<'a> {
    extra: &'a [&'a str],
    disable_git: bool,
    disable_ignore_files: bool,
    watch: bool,
    follow_symlinks: bool,
}

/// One fff-search index, started the way fffinder's engine starts one but
/// for the rules.
struct Index {
    picker: SharedFilePicker,
    frecency: SharedFrecency,
}

impl Index {
    fn start(location: &Path, rules: Rules) -> Index {
        let picker = SharedFilePicker::default();
        let frecency = SharedFrecency::noop();
        FilePicker::new_with_shared_state_and_ignore_options(
            picker.clone(),
            frecency.clone(),
            FilePickerOptions {
                base_path: location.to_string_lossy().into_owned(),
                mode: FFFMode::Neovim,
                watch: rules.watch,
                follow_symlinks: rules.follow_symlinks,
                enable_fs_root_scanning: true,
                enable_home_dir_scanning: true,
                ..Default::default()
            },
            FilePickerIgnoreOptions {
                extra_ignore: Arc::from(
                    rules
                        .extra
                        .iter()
                        .map(|rule| rule.to_string())
                        .collect::<Vec<_>>(),
                ),
                disable_git: rules.disable_git,
                disable_ignore_files: rules.disable_ignore_files,
            },
        )
        .expect("the zlob walker takes the rules");
        assert!(picker.wait_for_scan(PATIENCE), "the scan ends");
        if rules.watch {
            assert!(picker.wait_for_watcher(PATIENCE), "the watcher starts");
        }
        Index { picker, frecency }
    }

    /// The files the index holds, as sorted paths inside its location.
    fn files(&self) -> Vec<String> {
        let guard = self.picker.read().unwrap();
        let picker = guard.as_ref().unwrap();
        let mut files: Vec<String> = picker
            .get_files()
            .iter()
            .filter(|file| !file.is_deleted())
            .map(|file| file.relative_path(picker))
            .collect();
        files.sort();
        files
    }

    fn in_git(&self) -> bool {
        self.picker.read().unwrap().as_ref().unwrap().has_git_repo()
    }

    /// Wait, no longer than [`PATIENCE`], until the index holds `file`.
    fn wait_for(&self, file: &str) {
        let deadline = Instant::now() + PATIENCE;
        while !self.files().iter().any(|held| held == file) {
            assert!(
                Instant::now() < deadline,
                "the watcher never took in {file}; the index holds {:?}",
                self.files()
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Make two files in `location` one after the other and wait for the
    /// watcher to take each in. It handles what happened in order, so it is
    /// through with everything made before them by then.
    fn settle(&self, location: &Path) {
        for last in ["zz-last.txt", "zz-very-last.txt"] {
            let _ = std::fs::remove_file(location.join(last));
            // A removal the watcher has yet to see would hide the new file.
            let deadline = Instant::now() + PATIENCE;
            while self.files().iter().any(|held| held == last) {
                assert!(Instant::now() < deadline, "{last} never left the index");
                std::thread::sleep(Duration::from_millis(20));
            }
            std::fs::write(location.join(last), "1").unwrap();
            self.wait_for(last);
        }
    }

    /// The files but for the two that [`Self::settle`] makes.
    fn files_but_the_last(&self) -> Vec<String> {
        let mut files = self.files();
        files.retain(|file| !file.starts_with("zz-"));
        files
    }

    /// Scan the location again and wait for it.
    fn rescan(&self) {
        assert!(self.picker.wait_for_indexing_complete(PATIENCE));
        self.picker
            .trigger_full_rescan_async(&self.frecency)
            .unwrap();
        assert!(self.picker.wait_for_indexing_complete(PATIENCE));
    }
}

impl Drop for Index {
    fn drop(&mut self) {
        self.picker.cancel();
    }
}

/// What a scan of `location` under `extra` rules holds.
fn scanned(location: &Path, extra: &[&str]) -> Vec<String> {
    let rules = Rules {
        extra,
        ..Default::default()
    };
    Index::start(location, rules).files()
}

/// A home folder, a folder of home folders and a whole disk in one tree: a
/// `Library` at the top, one folder down and two.
#[cfg(target_os = "macos")]
const LIBRARIES: &[&str] = &[
    "mark.txt",
    "Library/mark.txt",
    "Library/Preferences/mark.plist",
    "Library/Preferences/.mark.plist",
    "Library/Preferences/deeper/mark.plist",
    "Library/Caches/mark.txt",
    "someone/Library/mark.txt",
    "someone/Library/Preferences/mark.plist",
    "someone/Library/Caches/mark.txt",
    "Users/someone/Library/mark.txt",
    "Users/someone/Library/Preferences/mark.plist",
    "Users/someone/Library/Caches/mark.txt",
];

#[cfg(target_os = "macos")]
#[test]
fn probe_1_library_preferences_by_default() {
    let dir = probe_dir("library-default");
    make_files(&dir, LIBRARIES);
    let held = scanned(&dir, &[]);
    println!("(1) no rules: {held:#?}");
    assert_eq!(
        held,
        [
            "Library/mark.txt",
            "Users/someone/Library/Caches/mark.txt",
            "Users/someone/Library/Preferences/mark.plist",
            "Users/someone/Library/mark.txt",
            "mark.txt",
            "someone/Library/Caches/mark.txt",
            "someone/Library/Preferences/mark.plist",
            "someone/Library/mark.txt",
        ]
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(target_os = "macos")]
#[test]
fn probe_2_4_library_preferences_brought_back() {
    let dir = probe_dir("library-back");
    make_files(&dir, LIBRARIES);
    let by_default = scanned(&dir, &[]);
    let held = scanned(&dir, &["!Library/Preferences"]);
    println!("(2, 4) !Library/Preferences: {held:#?}");
    let back = [
        "Library/Preferences/deeper/mark.plist",
        "Library/Preferences/mark.plist",
    ];
    let mut expected: Vec<&str> = by_default.iter().map(String::as_str).chain(back).collect();
    expected.sort();
    assert_eq!(held, expected);

    // Other ways to write the rule, and whether each brings the folder back.
    for (rule, works) in [
        ("!Library/Preferences/", true),
        ("!/Library/Preferences", true),
        ("!Library/Preferences ", true),
        (" !Library/Preferences", false),
        ("!Library/Preferences/**", false),
        ("!**/Library/Preferences", true),
        ("!Preferences", true),
        ("!Library", false),
        ("!Library/Preferences/mark.plist", false),
        ("# a comment", false),
        ("!", false),
    ] {
        let held = scanned(&dir, &[rule]);
        let brought_back = held == expected;
        println!("(2) {rule:?} brings it back: {brought_back}");
        assert!(brought_back || held == by_default, "{rule:?}: {held:#?}");
        assert_eq!(brought_back, works, "{rule:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(target_os = "macos")]
#[test]
fn probe_3_4_a_watcher_and_a_rescan_in_a_folder_brought_back() {
    let dir = probe_dir("library-watched");
    make_files(
        &dir,
        &[
            "mark.txt",
            "Library/Preferences/mark.plist",
            "Library/Caches/mark.txt",
        ],
    );
    let rules = Rules {
        extra: &["!Library/Preferences"],
        watch: true,
        ..Default::default()
    };
    let index = Index::start(&dir, rules);
    make_files(
        &dir,
        &[
            "Library/Preferences/new.plist",
            "Library/Preferences/.new.plist",
            "Library/Preferences/NewFolder/inner.plist",
            "Library/Preferences/NewFolder/.inner.plist",
            "Library/Caches/new.txt",
            "Library/Caches/NewFolder/inner.txt",
        ],
    );
    // A folder that arrives whole, as one moved in does.
    make_files(
        &dir,
        &["away/Moved/inner.plist", "away/Moved/deeper/inner.plist"],
    );
    index.settle(&dir);
    std::fs::rename(
        dir.join("away/Moved"),
        dir.join("Library/Preferences/Moved"),
    )
    .unwrap();
    index.settle(&dir);
    let watched = index.files_but_the_last();
    println!("(3, 4) taken in by the watcher: {watched:#?}");
    index.rescan();
    let rescanned = index.files_but_the_last();
    println!("(3, 4) after a rescan: {rescanned:#?}");
    let expected = [
        "Library/Preferences/Moved/deeper/inner.plist",
        "Library/Preferences/Moved/inner.plist",
        "Library/Preferences/NewFolder/inner.plist",
        "Library/Preferences/mark.plist",
        "Library/Preferences/new.plist",
        "mark.txt",
    ];
    assert_eq!(watched, expected);
    assert_eq!(rescanned, expected);
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(target_os = "macos")]
#[test]
fn probe_5_a_rule_with_two_stars_at_any_depth() {
    let dir = probe_dir("library-stars");
    make_files(&dir, LIBRARIES);
    make_files(
        &dir,
        &["target/debug/mark.txt", "a/b/target/debug/mark.txt"],
    );
    let by_default = scanned(&dir, &[]);
    println!("(5) no rules: {by_default:#?}");

    let held = scanned(&dir, &["**/Library/Caches"]);
    println!("(5) **/Library/Caches: {held:#?}");
    let mut expected = by_default.clone();
    expected.retain(|file| !file.contains("Library/Caches"));
    assert_eq!(held, expected);

    // The list of today's walker, which skips its folders at any depth.
    let held = scanned(
        &dir,
        &[
            "**/Library/Caches",
            "**/Library/Preferences",
            "**/target/debug",
        ],
    );
    println!("(5) the three at any depth: {held:#?}");
    assert_eq!(
        held,
        [
            "Library/mark.txt",
            "Users/someone/Library/mark.txt",
            "mark.txt",
            "someone/Library/mark.txt",
        ]
    );

    // A bring-back rule after it, for the top of the location alone and
    // for every depth.
    let held = scanned(&dir, &["**/Library/Preferences", "!Library/Preferences"]);
    println!("(5) **/Library/Preferences, !Library/Preferences: {held:#?}");
    let preferences = |held: &[String]| -> Vec<String> {
        let held = held.iter().filter(|file| file.contains("/Preferences/"));
        held.cloned().collect()
    };
    assert_eq!(
        preferences(&held),
        [
            "Library/Preferences/deeper/mark.plist",
            "Library/Preferences/mark.plist"
        ]
    );
    let held = scanned(&dir, &["**/Library/Preferences", "!**/Library/Preferences"]);
    println!("(5) **/Library/Preferences, !**/Library/Preferences: {held:#?}");
    assert_eq!(
        preferences(&held),
        [
            "Library/Preferences/deeper/mark.plist",
            "Library/Preferences/mark.plist",
            "Users/someone/Library/Preferences/mark.plist",
            "someone/Library/Preferences/mark.plist",
        ]
    );
    // The order decides: the later rule wins.
    let held = scanned(&dir, &["!Library/Preferences", "**/Library/Preferences"]);
    println!("(5) !Library/Preferences, **/Library/Preferences: {held:#?}");
    assert_eq!(preferences(&held), Vec::<String>::new());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn probe_6_node_modules_brought_back() {
    let dir = probe_dir("node-modules");
    make_files(
        &dir,
        &[
            "mark.txt",
            "node_modules/mark.js",
            "node_modules/.mark.js",
            "a/b/node_modules/mark.js",
            "repo/mark.txt",
            "repo/node_modules/mark.js",
            "repo/mark-ignored.txt",
            "dotignore/node_modules/mark.js",
        ],
    );
    git_init(&dir.join("repo"));
    std::fs::write(
        dir.join("repo/.gitignore"),
        "node_modules/\nmark-ignored.txt\n",
    )
    .unwrap();
    std::fs::write(dir.join("dotignore/.ignore"), "node_modules/\n").unwrap();
    let by_default = scanned(&dir, &[]);
    println!("(6) no rules: {by_default:#?}");
    assert_eq!(by_default, ["mark.txt", "repo/mark.txt"]);
    let held = scanned(&dir, &["!node_modules"]);
    println!("(6) !node_modules: {held:#?}");
    assert_eq!(
        held,
        [
            "a/b/node_modules/mark.js",
            "dotignore/node_modules/mark.js",
            "mark.txt",
            "node_modules/mark.js",
            "repo/mark.txt",
            "repo/node_modules/mark.js",
        ]
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn probe_7_git_turned_off_outside_a_repository() {
    let dir = probe_dir("git-off");
    make_files(
        &dir,
        &[
            "mark.txt",
            ".mark.txt",
            ".hidden/mark.txt",
            "mark-ignored.txt",
            "mark-dot-ignored.txt",
            "node_modules/mark.js",
            "target/debug/mark.txt",
            "Library/Caches/mark.txt",
            "repo/mark.txt",
            "repo/mark-repo-ignored.txt",
        ],
    );
    git_init(&dir.join("repo"));
    make_files(&dir, &["repo/.git/mark.txt"]);
    std::fs::write(dir.join(".gitignore"), "mark-ignored.txt\n").unwrap();
    std::fs::write(dir.join(".ignore"), "mark-dot-ignored.txt\n").unwrap();
    std::fs::write(dir.join("repo/.gitignore"), "mark-repo-ignored.txt\n").unwrap();
    let marked = |index: &Index| -> Vec<String> {
        let mut files = index.files();
        files.retain(|file| file.contains("mark"));
        files
    };

    // Without rules, on this walker: the `.gitignore` that is in no
    // repository counts, as the pin tests of fffinder's engine show.
    let by_default = Index::start(&dir, Rules::default());
    println!("(7) no rules: {:#?}", by_default.files());
    assert!(!by_default.in_git());
    assert_eq!(by_default.files(), ["mark.txt", "repo/mark.txt"]);
    let held = scanned(&dir, &["!.hidden", "!.mark.txt", "!.hidden/mark.txt"]);
    println!("(7) rules that name the hidden entries: {held:#?}");
    assert_eq!(
        held,
        by_default.files(),
        "no rule brings back a hidden entry"
    );

    let git_off = Rules {
        disable_git: true,
        ..Default::default()
    };
    let index = Index::start(&dir, git_off);
    println!("(7) git off: {:#?}", index.files());
    assert!(!index.in_git());
    let mut expected = vec![
        ".hidden/mark.txt",
        ".mark.txt",
        "mark-ignored.txt",
        "mark.txt",
        "node_modules/mark.js",
        "repo/mark-repo-ignored.txt",
        "repo/mark.txt",
        "target/debug/mark.txt",
    ];
    if cfg!(target_os = "macos") {
        expected.push("Library/Caches/mark.txt");
    }
    expected.sort();
    assert_eq!(marked(&index), expected);

    let both_off = Rules {
        disable_git: true,
        disable_ignore_files: true,
        ..Default::default()
    };
    let index = Index::start(&dir, both_off);
    println!("(7) git off, .ignore files off: {:#?}", index.files());
    expected.push("mark-dot-ignored.txt");
    expected.sort();
    assert_eq!(marked(&index), expected);

    let ignore_files_off = Rules {
        disable_ignore_files: true,
        ..Default::default()
    };
    let index = Index::start(&dir, ignore_files_off);
    println!("(7) .ignore files off alone: {:#?}", index.files());
    assert_eq!(
        index.files(),
        ["mark-dot-ignored.txt", "mark.txt", "repo/mark.txt"]
    );

    // Rules still count with git off, and a `!` rule outranks a `.ignore`.
    let with_rules = Rules {
        disable_git: true,
        extra: &["node_modules", "!mark-dot-ignored.txt"],
        ..Default::default()
    };
    let index = Index::start(&dir, with_rules);
    println!(
        "(7) git off, rules node_modules and !mark-dot-ignored.txt: {:#?}",
        index.files()
    );
    expected.retain(|file| !file.contains("node_modules"));
    assert_eq!(marked(&index), expected);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn probe_8_a_rule_in_another_letter_case() {
    let dir = probe_dir("letter-case");
    make_files(
        &dir,
        &[
            "mark.txt",
            "node_modules/mark.js",
            "Documents/mark.txt",
            "Library/Preferences/mark.plist",
        ],
    );
    let folds_case = dir.join("DOCUMENTS/mark.txt").exists();
    println!("(8) the volume takes DOCUMENTS for Documents: {folds_case}");
    let by_default = scanned(&dir, &[]);
    println!("(8) no rules: {by_default:#?}");
    for rule in [
        "!NODE_MODULES",
        "!Node_Modules",
        "DOCUMENTS",
        "documents/",
        "!library/preferences",
        "!LIBRARY/PREFERENCES",
    ] {
        let held = scanned(&dir, &[rule]);
        println!("(8) {rule:?} changes something: {}", held != by_default);
        assert_eq!(held, by_default, "{rule:?}");
    }
    // The same rules as the folders are spelled.
    let held = scanned(&dir, &["!node_modules", "Documents"]);
    println!("(8) !node_modules, Documents: {held:#?}");
    assert!(held.iter().any(|file| file == "node_modules/mark.js"));
    assert!(!held.iter().any(|file| file == "Documents/mark.txt"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Beside the rules: what the pin test of fffinder's engine ran into. A
/// folder moved into a watched location, with a `target/debug` at its top
/// and one two folders down.
#[test]
fn probe_9_a_new_folder_under_a_watcher_and_under_a_rescan() {
    for extra in [&[][..], &["no-file-has-this-name"][..]] {
        let dir = probe_dir("moved-in");
        make_files(
            &dir,
            &[
                "home/mark.txt",
                "away/fresh/mark.txt",
                "away/fresh/target/debug/mark.txt",
                "away/fresh/a/target/debug/mark.txt",
                "away/fresh/node_modules/mark.js",
            ],
        );
        let home = dir.join("home");
        let rules = Rules {
            extra,
            watch: true,
            ..Default::default()
        };
        let index = Index::start(&home, rules);
        std::fs::rename(dir.join("away/fresh"), home.join("fresh")).unwrap();
        index.settle(&home);
        let watched = index.files_but_the_last();
        println!("(9) rules {extra:?}, taken in by the watcher: {watched:#?}");
        index.rescan();
        let rescanned = index.files_but_the_last();
        println!("(9) rules {extra:?}, after a rescan: {rescanned:#?}");
        assert_eq!(
            rescanned,
            [
                "fresh/a/target/debug/mark.txt",
                "fresh/mark.txt",
                "fresh/target/debug/mark.txt",
                "mark.txt",
            ],
            "a scan skips `target/debug` at the top of the location alone"
        );
        // Without rules the watcher walks the new folder as if it were a
        // location, and skips the `target/debug` at its top. With a rule,
        // whatever it says, the watcher walks from the location's top.
        let agree = watched == rescanned;
        println!("(9) rules {extra:?}, the watcher and the rescan agree: {agree}");
        assert_eq!(agree, !extra.is_empty());
        if extra.is_empty() {
            assert_eq!(
                watched,
                [
                    "fresh/a/target/debug/mark.txt",
                    "fresh/mark.txt",
                    "mark.txt"
                ]
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// Beside the rules: the one test of fffinder's that failed on this walker
/// and was there before. A folder that is in the location under its own
/// name and under a link's, with links followed.
#[cfg(unix)]
#[test]
fn probe_10_a_folder_reached_by_its_name_and_by_a_link() {
    let dir = probe_dir("links");
    make_files(
        &dir,
        &[
            "root/src/lib/parser.rs",
            "root/top.rs",
            "elsewhere/far/parser-far.rs",
        ],
    );
    std::os::unix::fs::symlink(dir.join("root/src/lib"), dir.join("root/inside")).unwrap();
    std::os::unix::fs::symlink(dir.join("elsewhere/far"), dir.join("root/outside")).unwrap();
    let rules = Rules {
        follow_symlinks: true,
        ..Default::default()
    };
    // Today's walker holds the folder under both names. This one holds it
    // under one, here the link's in every scan that was looked at.
    for scan in 0..5 {
        let held = Index::start(&dir.join("root"), rules).files();
        println!("(10) scan {scan}, links followed: {held:?}");
        let by_link = held.iter().any(|file| file == "inside/parser.rs");
        let by_name = held.iter().any(|file| file == "src/lib/parser.rs");
        assert!(by_link != by_name, "{held:?}");
        assert!(held.iter().any(|file| file == "outside/parser-far.rs"));
    }
    let held = Index::start(&dir.join("root"), Rules::default()).files();
    println!("(10) links not followed: {held:?}");
    assert_eq!(held, ["src/lib/parser.rs", "top.rs"]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn probe_11_a_rule_the_library_refuses() {
    let dir = probe_dir("refused");
    make_files(&dir, &["mark.txt"]);
    let start = |rule: &str| {
        FilePicker::new_with_shared_state_and_ignore_options(
            SharedFilePicker::default(),
            SharedFrecency::noop(),
            FilePickerOptions {
                base_path: dir.to_string_lossy().into_owned(),
                watch: false,
                ..Default::default()
            },
            FilePickerIgnoreOptions {
                extra_ignore: Arc::from(vec![rule.to_string()]),
                ..Default::default()
            },
        )
    };
    let refused = start("a\0b").expect_err("a NUL in a rule");
    println!("(11) a rule with a NUL: {refused}");
    assert_eq!(
        refused.to_string(),
        "Filesystem walk failed: extra ignore rules cannot contain NUL bytes"
    );
    // Anything else is taken, and a line that is no rule does nothing.
    for rule in ["", "   ", "[", "\\", "a\nb", "**", "/"] {
        assert!(start(rule).is_ok(), "{rule:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
