use std::{
    env::home_dir,
    path::{Path, PathBuf},
};

use crate::container::ignore::{IgnoreRule, IgnoreRuleSet};

pub struct VolumeMapping {
    source: Option<PathBuf>,
    destination: PathBuf,
    readonly: bool,
}

impl VolumeMapping {
    /// Whether this hides the destination instead of mounting something from the host.
    fn hides(&self) -> bool {
        self.source
            .as_ref()
            .is_none_or(|source| *source == empty_file_mount())
    }

    pub fn serialize(&self) -> String {
        if let Some(ref source) = self.source {
            let mode = if self.readonly { ":ro" } else { "" };
            format!(
                "{}:{}{}",
                source.display(),
                self.destination.display(),
                mode
            )
        } else {
            format!("{}", self.destination.display())
        }
    }
}

pub fn volume_mappings_by_ignore_rule_sets(
    root: &Path,
    ignore_rule_sets: Vec<IgnoreRuleSet>,
) -> Vec<VolumeMapping> {
    let mut mappings = Vec::new();
    if let Some(claude_config) = claude_config_dir_mapping() {
        mappings.push(claude_config);
    }
    if let Some(claude_config_file) = claude_config_file_mapping() {
        mappings.push(claude_config_file);
    }
    mappings.push(base_mapping());
    mappings.extend(ignore_rule_sets.iter().flat_map(|rs| {
        rs.rules
            .iter()
            .flat_map(|r| mapping_by_ignore_rule(root, r))
    }));
    unique_destinations(mappings)
}

/// Keeps one mapping per destination, since docker refuses duplicate mount points. An
/// exception (`!path`) wins over hiding the same path, otherwise the first mapping is kept.
fn unique_destinations(mappings: Vec<VolumeMapping>) -> Vec<VolumeMapping> {
    let mut unique: Vec<VolumeMapping> = Vec::new();
    for mapping in mappings {
        match unique
            .iter_mut()
            .find(|m| m.destination == mapping.destination)
        {
            Some(existing) if existing.hides() && !mapping.hides() => *existing = mapping,
            Some(_) => {}
            None => unique.push(mapping),
        }
    }
    unique
}

fn mapping_by_ignore_rule(root: &Path, ignore_rule: &IgnoreRule) -> Vec<VolumeMapping> {
    ignore_rule
        .files
        .iter()
        .map(|f| {
            let local = Path::new(".").join(f.strip_prefix("/").unwrap_or(f));
            let source = if ignore_rule.exclude {
                Some(local)
            } else if root.join(&local).is_file() {
                Some(empty_file_mount())
            } else {
                None
            };
            VolumeMapping {
                source,
                destination: workdir().join(f.strip_prefix("/").unwrap_or(f)),
                readonly: false,
            }
        })
        .collect()
}

fn base_mapping() -> VolumeMapping {
    VolumeMapping {
        source: Some(Path::new(".").to_path_buf()),
        destination: workdir(),
        readonly: false,
    }
}

fn claude_config_dir_mapping() -> Option<VolumeMapping> {
    let home_dir = home_dir();
    if let Some(home) = home_dir {
        Some(VolumeMapping {
            source: Some(home.join(".claude")),
            destination: container_user_dir().join(".claude"),
            readonly: false,
        })
    } else {
        None
    }
}

fn claude_config_file_mapping() -> Option<VolumeMapping> {
    if let Some(home_dir) = home_dir() {
        let path = home_dir.join(".claude.json");
        if path.exists() {
            Some(VolumeMapping {
                source: Some(path),
                destination: container_user_dir().join(".claude.json"),
                readonly: false,
            })
        } else {
            None
        }
    } else {
        None
    }
}

pub fn claudestine_config_mapping() -> VolumeMapping {
    VolumeMapping {
        source: None,
        destination: workdir().join(".claudestine"),
        readonly: false,
    }
}

fn container_user_dir() -> PathBuf {
    Path::new("/root").to_path_buf()
}

fn workdir() -> PathBuf {
    Path::new("/usr").join("src").join("claudestine")
}

fn empty_file_mount() -> PathBuf {
    PathBuf::from("/dev/null")
}

/// A user-configured bind mount. `destination` is taken relative to the container's
/// workdir unless it's absolute.
pub fn custom_mapping(source: PathBuf, destination: &str, readonly: bool) -> VolumeMapping {
    VolumeMapping {
        source: Some(source),
        destination: workdir().join(destination),
        readonly,
    }
}

/// Appends the custom mappings, each replacing any earlier mapping (built-in or custom)
/// with the same destination (docker refuses duplicate mount points).
pub fn apply_custom_mappings(mappings: &mut Vec<VolumeMapping>, custom: Vec<VolumeMapping>) {
    for mapping in custom {
        mappings.retain(|m| m.destination != mapping.destination);
        mappings.push(mapping);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn serialized(mappings: &[VolumeMapping]) -> Vec<String> {
        mappings.iter().map(VolumeMapping::serialize).collect()
    }

    /// The mounts below the workdir for a workspace with a `.env` file and a `secrets`
    /// directory, given one list of rules per ignore file.
    fn mounts(ignore_files: &[&[&str]]) -> Vec<String> {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join(".env"), "").unwrap();
        std::fs::create_dir(root.path().join("secrets")).unwrap();
        let rule_sets = ignore_files
            .iter()
            .map(|rules| IgnoreRuleSet {
                rules: rules
                    .iter()
                    .map(|rule| IgnoreRule {
                        files: vec![PathBuf::from(rule.trim_start_matches('!'))],
                        exclude: rule.starts_with('!'),
                    })
                    .collect(),
            })
            .collect();
        serialized(&volume_mappings_by_ignore_rule_sets(root.path(), rule_sets))
            .into_iter()
            .filter(|mapping| mapping.contains("/usr/src/claudestine/"))
            .collect()
    }

    #[test]
    fn paths_in_several_ignore_files_are_mounted_once() {
        assert_eq!(
            mounts(&[&[".env", "secrets/"], &[".env", "./.env", "secrets"]]),
            [
                "/dev/null:/usr/src/claudestine/.env",
                "/usr/src/claudestine/secrets/"
            ]
        );
    }

    #[test]
    fn exceptions_win_over_hiding_in_any_order() {
        for ignore_files in [
            [&[".env", "secrets"], &["!.env", "!secrets"]],
            [&["!.env", "!secrets"], &[".env", "secrets"]],
        ] {
            let ignore_files: Vec<&[&str]> = ignore_files.iter().map(|f| f.as_slice()).collect();
            assert_eq!(
                mounts(&ignore_files),
                [
                    "./.env:/usr/src/claudestine/.env",
                    "./secrets:/usr/src/claudestine/secrets"
                ]
            );
        }
    }

    #[test]
    fn custom_mappings_resolve_the_container_path() {
        let mappings = [
            custom_mapping("/a".into(), "relative", false),
            custom_mapping("/b".into(), "/absolute", true),
        ];
        assert_eq!(
            serialized(&mappings),
            ["/a:/usr/src/claudestine/relative", "/b:/absolute:ro"]
        );
    }

    #[test]
    fn custom_mappings_replace_earlier_ones_with_the_same_destination() {
        let mut mappings = vec![base_mapping(), claudestine_config_mapping()];
        apply_custom_mappings(
            &mut mappings,
            vec![
                custom_mapping("/a".into(), ".claudestine", false),
                custom_mapping("/b".into(), ".claudestine/", true),
            ],
        );
        assert_eq!(mappings.len(), 2);
        assert_eq!(mappings[1].source.as_deref(), Some(Path::new("/b")));
    }
}
