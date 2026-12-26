use std::{fs, path::Path};

use anyhow::{Context, Result};
use log::debug;
use serde::Deserialize;

/// A host path bind-mounted into the container, as configured in `custom_mappings`.
#[derive(Debug, Deserialize)]
#[serde(try_from = "RawCustomMapping")]
pub struct CustomMapping {
    /// Path on the host. `~` expands to the home directory, relative paths are
    /// relative to the workspace root.
    pub host: String,
    /// Path in the container. Relative paths are relative to the container's workdir.
    pub mapped: String,
    pub readonly: bool,
}

/// The two accepted spellings, mirroring docker compose's short and long volume syntax:
///
/// ```toml
/// custom_mappings = [
///     "~/.ssh:/root/.ssh:ro",
///     { host = "../shared", mapped = "/shared", readonly = true },
/// ]
/// ```
#[derive(Deserialize)]
#[serde(
    untagged,
    expecting = "a mapping like \"host:container[:ro|rw]\" or a table \
                 { host = \"...\", mapped = \"...\", readonly = true|false }"
)]
enum RawCustomMapping {
    Short(String),
    Long(LongCustomMapping),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LongCustomMapping {
    host: String,
    mapped: String,
    #[serde(default, alias = "read_only")]
    readonly: bool,
}

impl TryFrom<RawCustomMapping> for CustomMapping {
    type Error = String;

    fn try_from(raw: RawCustomMapping) -> Result<Self, Self::Error> {
        let mapping = match raw {
            RawCustomMapping::Short(spec) => parse_short_mapping(&spec)?,
            RawCustomMapping::Long(LongCustomMapping {
                host,
                mapped,
                readonly,
            }) => CustomMapping {
                host,
                mapped,
                readonly,
            },
        };
        if mapping.host.trim().is_empty() || mapping.mapped.trim().is_empty() {
            return Err("custom mappings need both a host and a container path".to_string());
        }
        Ok(mapping)
    }
}

fn parse_short_mapping(spec: &str) -> Result<CustomMapping, String> {
    let parts: Vec<&str> = spec.split(':').collect();
    let (host, mapped, readonly) = match parts.as_slice() {
        [host, mapped] => (*host, *mapped, false),
        [host, mapped, "ro"] => (*host, *mapped, true),
        [host, mapped, "rw"] => (*host, *mapped, false),
        [_, _, mode] => {
            return Err(format!(
                "unknown mode `{}` in custom mapping \"{}\", expected `ro` or `rw`",
                mode, spec
            ));
        }
        _ => {
            return Err(format!(
                "invalid custom mapping \"{}\", expected \"host:container[:ro|rw]\" \
                 (use the table form for paths containing `:`)",
                spec
            ));
        }
    };
    Ok(CustomMapping {
        host: host.to_string(),
        mapped: mapped.to_string(),
        readonly,
    })
}

#[derive(Debug, Deserialize)]
pub struct Config {
    pub workspace_identifier: String,
    pub ignore_files: Vec<String>,
    pub dockerfile_path: Option<String>,
    pub include_claudestine_assets: Option<bool>,
    #[serde(default)]
    pub custom_mappings: Vec<CustomMapping>,
}

impl Config {
    pub fn pretty_print(&self) {
        debug!("{:#?}", self);
    }

    pub fn parse(path: &Path) -> Result<Self> {
        let file_content = fs::read_to_string(path)
            .with_context(|| format!("Couldn't read the config file {}", path.display()))?;
        toml::from_str(&file_content)
            .with_context(|| format!("Couldn't parse the config file {}", path.display()))
    }
}
