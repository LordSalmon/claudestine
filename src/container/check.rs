use std::{fmt::Write, path::Path};

use crate::container::{ignore::IgnoreRuleSet, volume::VolumeMapping};

/// Describes what the container can and can't see. Goes by the final `mappings`, so it
/// shows what docker is actually told.
pub fn report(
    root: &Path,
    mount_path: &Path,
    rule_sets: &[IgnoreRuleSet],
    mappings: &[VolumeMapping],
) -> String {
    let mut hidden = Vec::new();
    let mut exceptions = Vec::new();
    let mut mounts = Vec::new();
    for mapping in mappings {
        let in_workspace = mapping.destination.strip_prefix(mount_path).ok();
        match (&mapping.source, in_workspace) {
            // Paths that don't exist are covered by the rules without a match.
            (_, Some(path)) if mapping.hides() => hidden.extend(existing_path(root, path)),
            // Only the workspace itself and exceptions have relative sources.
            (Some(source), Some(path)) if source.is_relative() => {
                if path != Path::new("") {
                    exceptions.extend(existing_path(root, path));
                }
            }
            (Some(source), _) => mounts.push(format!(
                "{} -> {}{}",
                source.display(),
                mapping.destination.display(),
                if mapping.readonly { " (read-only)" } else { "" }
            )),
            (None, _) => {}
        }
    }
    let unmatched: Vec<String> = rule_sets
        .iter()
        .flat_map(|set| set.rules.iter().map(move |rule| (set, rule)))
        .filter(|(_, rule)| !rule.files.iter().any(|file| root.join(file).exists()))
        .map(|(set, rule)| {
            let file = set.file.strip_prefix(root).unwrap_or(&set.file);
            format!("{} (in {})", rule.pattern, file.display())
        })
        .collect();

    let mut report = format!("{} -> {}\n", root.display(), mount_path.display());
    for (title, mut lines) in [
        ("Hidden", hidden),
        ("Exceptions, visible", exceptions),
        ("Other host paths, visible", mounts),
        ("Rules that match nothing", unmatched),
    ] {
        lines.sort();
        if lines.is_empty() {
            lines.push("(none)".to_string());
        }
        write!(report, "\n{title}:\n  {}\n", lines.join("\n  ")).unwrap();
    }
    report
}

/// `path` for display, with a trailing slash for directories. `None` if it doesn't exist.
fn existing_path(root: &Path, path: &Path) -> Option<String> {
    let absolute = root.join(path);
    let path = path.display().to_string();
    let path = path.trim_end_matches('/');
    absolute
        .exists()
        .then(|| format!("{path}{}", if absolute.is_dir() { "/" } else { "" }))
}
