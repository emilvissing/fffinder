//! What the index of each search location holds where that differs from an
//! index with no rules. The rules are kept in a file of their own beside the
//! settings: an fffinder from before there were rules neither reads nor writes
//! it, and the settings keep their plain list of folders for it.

use crate::config::{config_dir, write_file};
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
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                return Ok(LocationRules::default());
            }
            Err(err) => return Err(format!("reading {}: {err}", path.display())),
        };
        serde_json::from_str(&text)
            .map_err(|err| format!("{} holds no index rules: {err}", path.display()))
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
