//! What the index of each search location holds where that differs from an
//! index with no rules. The rules are kept in a file of their own beside the
//! settings: an fffinder from before there were rules neither reads nor writes
//! it, and the settings keep their plain list of folders for it.

use crate::config::{config_dir, set_aside_bad_file, write_file};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The rules for the index of one search location.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct IndexRules {
    /// Lines as in a `.gitignore`: each leaves a folder or file out of the
    /// index, or with a `!` in front brings back one the index would skip.
    /// A line with a slash counts from the top of the location, one without
    /// matches the name wherever it is, and a later line wins.
    pub rules: Vec<String>,
    /// Index hidden files and folders, what `.gitignore` files exclude, and
    /// the folders an index outside git skips by name. The location then has
    /// no git status either. `.ignore` files and `rules` still count.
    pub index_hidden_and_ignored: bool,
    /// Leave out what `.ignore` files in the location exclude.
    pub follow_ignore_files: bool,
}

impl Default for IndexRules {
    fn default() -> Self {
        IndexRules {
            rules: Vec::new(),
            index_hidden_and_ignored: false,
            follow_ignore_files: true,
        }
    }
}

/// The rules of every search location that has any.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LocationRules {
    /// By the location's path, spelled as it is in the settings.
    locations: BTreeMap<PathBuf, IndexRules>,
}

/// What a change to the rules file left on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedRules {
    /// The rules of every location as the file has them now.
    pub rules: LocationRules,
    /// Where a file that couldn't be read is now, moved out of the way of
    /// the new one.
    pub set_aside: Option<PathBuf>,
}

/// The file the rules are kept in, beside the settings file.
pub fn index_rules_path() -> PathBuf {
    config_dir().join("index_rules.json")
}

impl LocationRules {
    /// Read the rules file. One that can't be read is logged and gives no
    /// rules, so every location is still indexed, as one without rules is.
    ///
    /// # Returns
    ///
    /// The rules in the file; none if there is no file or it can't be read
    pub fn load() -> LocationRules {
        Self::read_from(&index_rules_path()).unwrap_or_else(|err| {
            log::warn!("{err}");
            LocationRules::default()
        })
    }

    /// Read the rules in the file at `path`.
    ///
    /// # Arguments
    ///
    /// * `path` - The rules file
    ///
    /// # Returns
    ///
    /// The rules in it; none when there is no such file
    ///
    /// # Errors
    ///
    /// Returns what is wrong, naming the file, if it can't be read or isn't
    /// the JSON of rules.
    pub fn read_from(path: &Path) -> Result<LocationRules, String> {
        match read_text(path)? {
            Some(text) => rules_in(&text, path),
            None => Ok(LocationRules::default()),
        }
    }

    /// Save the rules for the next launch.
    ///
    /// # Errors
    ///
    /// Returns the I/O error if the file can't be written.
    pub fn save(&self) -> std::io::Result<()> {
        self.save_to(&index_rules_path())
    }

    /// Write the rules to the file at `path`.
    ///
    /// # Arguments
    ///
    /// * `path` - The rules file
    ///
    /// # Errors
    ///
    /// Returns the I/O error if the file can't be written, or if a location's
    /// path isn't text, which JSON can't hold.
    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        let text = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        write_file(path, &text)
    }

    /// Give one search location its rules in the rules file, and keep the
    /// rest of the file. See [`Self::save_change_to`].
    ///
    /// # Errors
    ///
    /// Returns the I/O error if the file can't be written.
    pub fn save_change(
        in_use: &LocationRules,
        location: &Path,
        rules: IndexRules,
    ) -> std::io::Result<SavedRules> {
        Self::save_change_to(&index_rules_path(), in_use, location, rules)
    }

    /// Give one search location its rules in the file at `path`. The file is
    /// read first and only that location's entry is changed in it. The rest
    /// is written back as it was read: the entries of the other locations,
    /// those of folders that are no location now, what a person or a script
    /// wrote there since it was last read, and what isn't rules at all, such
    /// as rules under a misspelt name, which count for nothing and are still
    /// what someone wrote.
    ///
    /// A file that can't be read has nothing to keep that way. It is moved
    /// aside, to `index_rules.bad.json`, so whoever wrote it can still get at
    /// it, and the new file starts from `in_use`.
    ///
    /// # Arguments
    ///
    /// * `path` - The rules file
    /// * `in_use` - The rules the indexes go by now
    /// * `location` - The location's path
    /// * `rules` - Its rules from now on
    ///
    /// # Returns
    ///
    /// The rules now in the file, and where an unreadable file went
    ///
    /// # Errors
    ///
    /// Returns the I/O error if the file can't be written, or if one that
    /// can't be read can't be moved aside, which leaves it where it is.
    pub fn save_change_to(
        path: &Path,
        in_use: &LocationRules,
        location: &Path,
        rules: IndexRules,
    ) -> std::io::Result<SavedRules> {
        let (mut file, set_aside) = match read_whole(path) {
            Ok(file) => (file, None),
            Err(problem) => {
                log::warn!("{problem}");
                (whole(in_use)?, set_aside_bad_file(path)?)
            }
        };
        set_entry(&mut file, location, rules)?;
        let text = serde_json::to_string_pretty(&file).map_err(std::io::Error::other)?;
        let all = serde_json::from_value(file).map_err(std::io::Error::other)?;
        write_file(path, &text)?;
        Ok(SavedRules {
            rules: all,
            set_aside,
        })
    }

    /// Look up the rules of a search location.
    ///
    /// # Arguments
    ///
    /// * `location` - The location's path
    ///
    /// # Returns
    ///
    /// Its rules, or those of a location that has none of its own
    pub fn of(&self, location: &Path) -> IndexRules {
        self.locations.get(location).cloned().unwrap_or_default()
    }

    /// Give a search location its rules. Rules that change nothing are not
    /// kept.
    ///
    /// # Arguments
    ///
    /// * `location` - The location's path
    /// * `rules` - Its rules from now on
    pub fn set(&mut self, location: &Path, rules: IndexRules) {
        if rules == IndexRules::default() {
            self.locations.remove(location);
        } else {
            self.locations.insert(location.to_path_buf(), rules);
        }
    }

    /// Go through the locations that have rules.
    ///
    /// # Returns
    ///
    /// Each location's path and rules, in the order of the paths
    pub fn locations(&self) -> impl Iterator<Item = (&Path, &IndexRules)> {
        self.locations
            .iter()
            .map(|(path, rules)| (path.as_path(), rules))
    }
}

/// The text of the file at `path`; `None` when there is no such file.
fn read_text(path: &Path) -> Result<Option<String>, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(format!("reading {}: {err}", path.display())),
    }
}

/// The rules in `text`, which is what the file at `path` holds.
fn rules_in(text: &str, path: &Path) -> Result<LocationRules, String> {
    serde_json::from_str(text)
        .map_err(|err| format!("{} holds no index rules: {err}", path.display()))
}

/// Everything in the rules file at `path`, with what isn't rules, for a
/// change that writes it all back. No file is an empty one. A file whose
/// rules can't be read is an error, as it is for [`LocationRules::read_from`].
fn read_whole(path: &Path) -> Result<serde_json::Value, String> {
    let Some(text) = read_text(path)? else {
        return Ok(serde_json::json!({}));
    };
    let rules = rules_in(&text, path)?;
    match serde_json::from_str(&text) {
        Ok(file @ serde_json::Value::Object(_)) => Ok(file),
        // Rules can be read from a list too, which has no room for an entry.
        _ => whole(&rules).map_err(|err| err.to_string()),
    }
}

/// `rules` as the JSON of a rules file.
fn whole(rules: &LocationRules) -> std::io::Result<serde_json::Value> {
    serde_json::to_value(rules).map_err(std::io::Error::other)
}

/// Give `location` its rules in `file`, the JSON of a rules file, and leave
/// the rest of it alone. The entry keeps its place and the spelling of its
/// path, which may end in a slash; a second entry for the same folder goes.
/// Rules that change nothing take the entry out. The file's order stays
/// because the workspace builds `serde_json` with `preserve_order`.
fn set_entry(
    file: &mut serde_json::Value,
    location: &Path,
    rules: IndexRules,
) -> std::io::Result<()> {
    let no_map = || std::io::Error::other("the rules file holds no map of locations");
    let locations = file
        .as_object_mut()
        .ok_or_else(no_map)?
        .entry("locations")
        .or_insert_with(|| serde_json::json!({}))
        .as_object_mut()
        .ok_or_else(no_map)?;
    // The name the file has for the location, where it has one, is kept.
    let named = locations
        .keys()
        .find(|name| Path::new(name.as_str()) == location)
        .cloned();
    let stays = named.as_ref().filter(|_| rules != IndexRules::default());
    locations.retain(|name, _| Path::new(name.as_str()) != location || Some(name) == stays);
    if rules == IndexRules::default() {
        return Ok(());
    }
    let name = match named {
        Some(name) => name,
        None => location
            .to_str()
            .ok_or_else(|| std::io::Error::other("a location's path isn't text"))?
            .to_string(),
    };
    locations.insert(
        name,
        serde_json::to_value(rules).map_err(std::io::Error::other)?,
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Config;

    /// An empty folder for one test, standing in for the settings folder.
    fn rules_dir(name: &str) -> std::io::Result<PathBuf> {
        let dir =
            std::env::temp_dir().join(format!("fffinder-rules-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir)?;
        Ok(dir)
    }

    const PLAIN: &str = r#"{
  "locations": {
    "/Users/me": {
      "rules": [
        "!Library/Preferences",
        "Downloads/*.iso"
      ],
      "index_hidden_and_ignored": false,
      "follow_ignore_files": true
    },
    "/Volumes/Work": {
      "rules": [],
      "index_hidden_and_ignored": true,
      "follow_ignore_files": false
    }
  }
}"#;

    #[test]
    fn a_rules_file_reads_and_writes_back_unchanged() -> Result<(), Box<dyn std::error::Error>> {
        let dir = rules_dir("round-trip")?;
        let file = dir.join("index_rules.json");
        std::fs::write(&file, PLAIN)?;

        let rules = LocationRules::read_from(&file)?;

        assert_eq!(
            rules.of(Path::new("/Users/me")),
            IndexRules {
                rules: vec!["!Library/Preferences".into(), "Downloads/*.iso".into()],
                ..Default::default()
            }
        );
        assert_eq!(
            rules.of(Path::new("/Volumes/Work")),
            IndexRules {
                rules: Vec::new(),
                index_hidden_and_ignored: true,
                follow_ignore_files: false,
            }
        );
        assert_eq!(
            rules.of(Path::new("/Users")),
            IndexRules::default(),
            "a folder above a location with rules has none"
        );
        rules.save_to(&file)?;
        assert_eq!(std::fs::read_to_string(&file)?, PLAIN);
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn a_location_is_found_by_its_path_however_it_ends() -> Result<(), Box<dyn std::error::Error>> {
        let dir = rules_dir("spelling")?;
        let file = dir.join("index_rules.json");
        // What is left out of an entry is as it is without rules.
        std::fs::write(
            &file,
            r#"{"locations": {"/Users/me/": {"rules": ["!node_modules"]}}}"#,
        )?;

        let rules = LocationRules::read_from(&file)?;

        let own = IndexRules {
            rules: vec!["!node_modules".into()],
            ..Default::default()
        };
        assert!(own.follow_ignore_files && !own.index_hidden_and_ignored);
        assert_eq!(rules.of(Path::new("/Users/me")), own);
        assert_eq!(rules.of(Path::new("/Users/Me")), IndexRules::default());

        // A field by a name that isn't one is passed over.
        std::fs::write(
            &file,
            r#"{"locations": {"/Users/me": {"rule": ["!node_modules"]}}}"#,
        )?;
        let rules = LocationRules::read_from(&file)?;
        assert_eq!(rules.of(Path::new("/Users/me")), IndexRules::default());
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn no_rules_file_means_no_rules() -> Result<(), Box<dyn std::error::Error>> {
        let dir = rules_dir("missing")?;

        let rules = LocationRules::read_from(&dir.join("index_rules.json"))?;

        assert_eq!(rules, LocationRules::default());
        assert_eq!(rules.locations().count(), 0);
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn a_rules_file_that_cant_be_read_says_so_and_is_left_alone()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = rules_dir("malformed")?;
        let file = dir.join("index_rules.json");
        let texts = [
            // A comma too many, as a hand edit leaves.
            r#"{"locations": {"/Users/me": {"rules": ["!Library/Preferences",]}}}"#,
            // One line where a list of lines belongs.
            r#"{"locations": {"/Users/me": {"rules": "!Library/Preferences"}}}"#,
            "",
        ];
        for text in texts {
            std::fs::write(&file, text)?;

            let problem = LocationRules::read_from(&file).expect_err(text);

            assert!(problem.contains("index_rules.json"), "{problem}");
            assert_eq!(std::fs::read_to_string(&file)?, text);
        }
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn a_change_to_one_location_keeps_the_rest_of_the_file()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = rules_dir("change")?;
        let file = dir.join("index_rules.json");
        std::fs::write(&file, PLAIN)?;
        let home = Path::new("/Users/me");
        let own = IndexRules {
            rules: vec!["!node_modules".into()],
            ..Default::default()
        };
        // What the indexes go by is not what the file holds: a hand edit
        // since it was read counts, and so does an entry for a folder that
        // is no location.
        let in_use = LocationRules::default();

        let saved = LocationRules::save_change_to(&file, &in_use, home, own.clone())?;

        assert_eq!(saved.set_aside, None);
        assert_eq!(saved.rules, LocationRules::read_from(&file)?);
        assert_eq!(saved.rules.of(home), own);
        let work = LocationRules::read_from(&file)?.of(Path::new("/Volumes/Work"));
        assert!(work.index_hidden_and_ignored && !work.follow_ignore_files);

        // Rules that change nothing take the location's entry away, and
        // only that one.
        let saved = LocationRules::save_change_to(&file, &in_use, home, IndexRules::default())?;
        let kept: Vec<_> = saved.rules.locations().map(|(path, _)| path).collect();
        assert_eq!(kept, [Path::new("/Volumes/Work")]);
        assert_eq!(saved.rules, LocationRules::read_from(&file)?);

        // The first change makes the file.
        std::fs::remove_file(&file)?;
        let saved = LocationRules::save_change_to(&file, &in_use, home, own.clone())?;
        assert_eq!(saved.rules.locations().count(), 1);
        assert_eq!(LocationRules::read_from(&file)?.of(home), own);
        let left: Vec<_> = std::fs::read_dir(&dir)?
            .map(|entry| entry.map(|e| e.file_name()))
            .collect::<Result<_, _>>()?;
        assert_eq!(left, ["index_rules.json"], "no temporary file stays");
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn a_change_keeps_what_the_file_holds_that_isnt_rules() -> Result<(), Box<dyn std::error::Error>>
    {
        let dir = rules_dir("change-keeps")?;
        let file = dir.join("index_rules.json");
        // Rules under a misspelt name, a field that is no rule, a note: none
        // of it counts, and all of it is what someone wrote.
        let by_hand = |own: &str| {
            format!(
                r#"{{
  "note": "mine",
  "location": {{
    "/Users/me": {{
      "rules": [
        "!Library/Preferences"
      ]
    }}
  }},
  "locations": {{
    "/Volumes/Work/": {{
      "rules": [
        "build"
      ],
      "follow_ignore_file": false
    }}{own}
  }}
}}"#
            )
        };
        let old = r#",
    "/Users/me/": {
      "rules": [
        "old"
      ],
      "why": "a test"
    },
    "/Users/me": {
      "index_hidden_and_ignored": true
    }"#;
        std::fs::write(&file, by_hand(old))?;
        let home = Path::new("/Users/me");
        let own = IndexRules {
            rules: vec!["!node_modules".into()],
            ..Default::default()
        };

        let saved = LocationRules::save_change_to(&file, &LocationRules::default(), home, own)?;

        // The location's entry is the one thing that changed, where it was
        // and under the name it had. The folder's second entry is gone.
        let new = r#",
    "/Users/me/": {
      "rules": [
        "!node_modules"
      ],
      "index_hidden_and_ignored": false,
      "follow_ignore_files": true
    }"#;
        assert_eq!(std::fs::read_to_string(&file)?, by_hand(new));
        assert_eq!(saved.set_aside, None);
        assert_eq!(saved.rules, LocationRules::read_from(&file)?);
        assert_eq!(saved.rules.locations().count(), 2);

        // Rules that change nothing take out the entry and nothing else.
        let saved = LocationRules::save_change_to(
            &file,
            &LocationRules::default(),
            home,
            IndexRules::default(),
        )?;
        assert_eq!(std::fs::read_to_string(&file)?, by_hand(""));
        assert_eq!(saved.rules, LocationRules::read_from(&file)?);

        // A file that is a list reads as no rules, and has no room for any.
        std::fs::write(&file, "[]")?;
        let own = IndexRules {
            follow_ignore_files: false,
            ..Default::default()
        };
        let saved =
            LocationRules::save_change_to(&file, &LocationRules::default(), home, own.clone())?;
        assert_eq!(saved.set_aside, None);
        assert_eq!(LocationRules::read_from(&file)?.of(home), own);
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn a_change_keeps_a_file_that_cant_be_read_beside_the_new_one()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = rules_dir("change-unreadable")?;
        let file = dir.join("index_rules.json");
        let typo = r#"{"locations": {"/Users/me": {"rules": ["!Library/Preferences",]}}}"#;
        std::fs::write(&file, typo)?;
        // The rules read before the typo was made are the ones in use.
        let mut in_use = LocationRules::default();
        let work = IndexRules {
            follow_ignore_files: false,
            ..Default::default()
        };
        in_use.set(Path::new("/Volumes/Work"), work.clone());
        let own = IndexRules {
            rules: vec!["!node_modules".into()],
            ..Default::default()
        };

        let saved =
            LocationRules::save_change_to(&file, &in_use, Path::new("/Users/me"), own.clone())?;

        let aside = dir.join("index_rules.bad.json");
        assert_eq!(saved.set_aside.as_deref(), Some(aside.as_path()));
        assert_eq!(std::fs::read_to_string(&aside)?, typo);
        let written = LocationRules::read_from(&file)?;
        assert_eq!(written, saved.rules);
        assert_eq!(written.of(Path::new("/Users/me")), own);
        assert_eq!(written.of(Path::new("/Volumes/Work")), work);

        // A second file that can't be read doesn't replace the first.
        std::fs::write(&file, "")?;
        let saved =
            LocationRules::save_change_to(&file, &in_use, Path::new("/Users/me"), own.clone())?;
        assert_eq!(
            saved.set_aside,
            Some(dir.join("index_rules.bad-2.json")),
            "{saved:?}"
        );
        assert_eq!(std::fs::read_to_string(&aside)?, typo);
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn a_change_that_cant_be_written_leaves_the_file_as_it_was()
    -> Result<(), Box<dyn std::error::Error>> {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = rules_dir("change-unwritable")?;
        let file = dir.join("index_rules.json");
        for text in [PLAIN, "{ a typo"] {
            std::fs::write(&file, text)?;
            // Nothing can be made or renamed in a folder that can't be
            // written.
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o500))?;

            let saved = LocationRules::save_change_to(
                &file,
                &LocationRules::default(),
                Path::new("/Users/me"),
                IndexRules::default(),
            );

            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))?;
            assert!(saved.is_err(), "{saved:?}");
            assert_eq!(std::fs::read_to_string(&file)?, text);
        }
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn rules_that_change_nothing_are_not_kept() {
        let mut rules = LocationRules::default();
        let own = IndexRules {
            index_hidden_and_ignored: true,
            ..Default::default()
        };

        rules.set(Path::new("/a"), own.clone());
        rules.set(Path::new("/b"), IndexRules::default());

        let kept: Vec<_> = rules.locations().collect();
        assert_eq!(kept, [(Path::new("/a"), &own)]);
        rules.set(Path::new("/a"), IndexRules::default());
        assert_eq!(rules, LocationRules::default());
    }

    #[test]
    fn saving_rules_leaves_the_settings_file_as_it_was() -> Result<(), Box<dyn std::error::Error>> {
        let dir = rules_dir("beside-settings")?;
        let settings = dir.join("settings.json");
        let config = Config {
            search_roots: vec!["/Users/me".into(), "/Volumes/Work".into()],
            ..Default::default()
        };
        config.save_to(&settings)?;
        let before = std::fs::read(&settings)?;
        let mut rules = LocationRules::default();
        rules.set(
            Path::new("/Users/me"),
            IndexRules {
                rules: vec!["!Library/Preferences".into()],
                ..Default::default()
            },
        );

        rules.save_to(&dir.join("index_rules.json"))?;

        assert_eq!(std::fs::read(&settings)?, before);
        // The locations are still the plain list of paths that an fffinder
        // from before the rules reads.
        let file: serde_json::Value = serde_json::from_slice(&before)?;
        assert_eq!(
            file["search_roots"],
            serde_json::json!(["/Users/me", "/Volumes/Work"])
        );
        assert_eq!(Config::read_from(&settings), Some(config));
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }
}
