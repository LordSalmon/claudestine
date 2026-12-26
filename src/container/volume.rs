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
    let real_destinations: std::collections::HashSet<PathBuf> = mappings
        .iter()
        .filter(|m| m.source.is_some() && m.source.as_deref() != Some(empty_file_mount().as_path()))
        .map(|m| m.destination.clone())
        .collect();
    mappings.retain(|m| {
        m.source.as_deref() != Some(empty_file_mount().as_path())
            || !real_destinations.contains(&m.destination)
    });
    mappings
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

    #[test]
    fn exceptions_win_over_ignored_files() {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join(".env"), "").unwrap();
        let rules = [false, true].map(|exclude| IgnoreRule {
            files: vec![PathBuf::from(".env")],
            exclude,
        });
        let mappings = volume_mappings_by_ignore_rule_sets(
            root.path(),
            vec![IgnoreRuleSet {
                rules: rules.into(),
            }],
        );
        let env: Vec<_> = serialized(&mappings)
            .into_iter()
            .filter(|mapping| mapping.ends_with("/.env"))
            .collect();
        assert_eq!(env, ["./.env:/usr/src/claudestine/.env"]);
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
