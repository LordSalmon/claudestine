use std::{
    fs,
    path::{Component, Path},
};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

/// A host path bind-mounted into the container, as configured in `custom_mappings`.
#[derive(Debug, Deserialize, Serialize)]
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

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub workspace_identifier: String,
    pub ignore_files: Vec<String>,
    /// Files the Dockerfile copies into the image, relative to the workspace root.
    /// Changing one of them rebuilds the image on the next start.
    #[serde(default)]
    pub build_files: Vec<String>,
    pub dockerfile_path: Option<String>,
    /// Absolute path in the container the workspace is mounted at.
    pub mount_path: Option<String>,
    pub include_claudestine_assets: Option<bool>,
    #[serde(default)]
    pub custom_mappings: Vec<CustomMapping>,
}

/// Personal overrides on top of [`Config`]. Every field is optional.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct LocalConfig {
    workspace_identifier: Option<String>,
    #[serde(default)]
    ignore_files: Vec<String>,
    #[serde(default)]
    build_files: Vec<String>,
    dockerfile_path: Option<String>,
    mount_path: Option<String>,
    include_claudestine_assets: Option<bool>,
    #[serde(default)]
    custom_mappings: Vec<CustomMapping>,
}

impl Config {
    /// The config as TOML, in a form that can be used as a config file again.
    pub fn to_toml(&self) -> Result<String> {
        toml::to_string_pretty(self).context("Couldn't format the config")
    }

    /// Parses the config at `path` and applies the one at `local_path` on top, if it exists.
    pub fn load(path: &Path, local_path: &Path) -> Result<Self> {
        let mut config: Self = parse_file(path)?;
        if local_path.exists() {
            config.apply_local(parse_file(local_path)?);
        }
        if let Some(mount_path) = &config.mount_path {
            validate_mount_path(mount_path)?;
        }
        Ok(config)
    }

    /// Single values are replaced, lists are extended.
    fn apply_local(&mut self, local: LocalConfig) {
        if let Some(identifier) = local.workspace_identifier {
            self.workspace_identifier = identifier;
        }
        self.dockerfile_path = local.dockerfile_path.or(self.dockerfile_path.take());
        self.mount_path = local.mount_path.or(self.mount_path.take());
        self.include_claudestine_assets = local
            .include_claudestine_assets
            .or(self.include_claudestine_assets);
        self.ignore_files.extend(local.ignore_files);
        self.build_files.extend(local.build_files);
        self.custom_mappings.extend(local.custom_mappings);
    }
}

fn validate_mount_path(mount_path: &str) -> Result<()> {
    let path = Path::new(mount_path);
    let valid = path.is_absolute()
        && path.parent().is_some()
        && !path.components().any(|c| c == Component::ParentDir)
        && !mount_path.contains(':');
    ensure!(
        valid,
        "Invalid mount_path \"{}\": expected an absolute container path other than `/`, \
         without `..` or `:`",
        mount_path
    );
    Ok(())
}

fn parse_file<T: DeserializeOwned>(path: &Path) -> Result<T> {
    let file_content = fs::read_to_string(path)
        .with_context(|| format!("Couldn't read the config file {}", path.display()))?;
    toml::from_str(&file_content)
        .with_context(|| format!("Couldn't parse the config file {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_config_replaces_values_and_extends_lists() {
        let mut config: Config = toml::from_str(
            r#"
            workspace_identifier = "shared"
            ignore_files = [".gitignore"]
            build_files = ["mise.toml"]
            dockerfile_path = "Dockerfile"
            mount_path = "/usr/src/shared"
            include_claudestine_assets = true
            custom_mappings = ["/a:/a"]
            "#,
        )
        .unwrap();
        let local: LocalConfig = toml::from_str(
            r#"
            ignore_files = ["private"]
            build_files = ["mise.local.toml"]
            mount_path = "/usr/src/mine"
            include_claudestine_assets = false
            custom_mappings = ["/b:/b:ro"]
            "#,
        )
        .unwrap();

        config.apply_local(local);

        assert_eq!(config.workspace_identifier, "shared");
        assert_eq!(config.dockerfile_path.as_deref(), Some("Dockerfile"));
        assert_eq!(config.mount_path.as_deref(), Some("/usr/src/mine"));
        assert_eq!(config.include_claudestine_assets, Some(false));
        assert_eq!(config.ignore_files, [".gitignore", "private"]);
        assert_eq!(config.build_files, ["mise.toml", "mise.local.toml"]);
        let mapped: Vec<_> = config.custom_mappings.iter().map(|m| &m.mapped).collect();
        assert_eq!(mapped, ["/a", "/b"]);
    }

    fn parse_mapping(toml: &str) -> Result<(String, String, bool), String> {
        let config =
            format!("workspace_identifier = \"a\"\nignore_files = []\ncustom_mappings = [{toml}]");
        let mut config: Config = toml::from_str(&config).map_err(|e| e.to_string())?;
        let mapping = config.custom_mappings.remove(0);
        Ok((mapping.host, mapping.mapped, mapping.readonly))
    }

    #[test]
    fn parses_custom_mappings() {
        for (toml, readonly) in [
            (r#""~/a:/b""#, false),
            (r#""~/a:/b:rw""#, false),
            (r#""~/a:/b:ro""#, true),
            (r#"{ host = "~/a", mapped = "/b" }"#, false),
            (r#"{ host = "~/a", mapped = "/b", readonly = true }"#, true),
            (r#"{ host = "~/a", mapped = "/b", read_only = true }"#, true),
        ] {
            assert_eq!(
                parse_mapping(toml),
                Ok(("~/a".to_string(), "/b".to_string(), readonly)),
                "{toml}"
            );
        }
    }

    #[test]
    fn rejects_invalid_custom_mappings() {
        for toml in [
            r#""/a""#,
            r#"":/b""#,
            r#""/a:""#,
            r#""/a:/b:rx""#,
            r#""/a:/b:ro:x""#,
            r#"{ host = "/a" }"#,
            r#"{ host = "/a", mapped = "/b", typo = true }"#,
        ] {
            assert!(parse_mapping(toml).is_err(), "{toml}");
        }
    }

    #[test]
    fn validates_the_mount_path() {
        for path in ["/usr/src/app", "/work/", "/with space"] {
            assert!(validate_mount_path(path).is_ok(), "{path:?}");
        }
        for path in ["", "/", "relative/app", "~/app", "/usr/../app", "/app:ro"] {
            assert!(validate_mount_path(path).is_err(), "{path:?}");
        }
    }

    #[test]
    fn rejects_unknown_keys() {
        let config = "workspace_identifier = \"a\"\nignore_files = []\nmount_paht = \"/a\"";
        let error = toml::from_str::<Config>(config).unwrap_err().to_string();
        assert!(error.contains("mount_paht"), "{error}");

        let error = toml::from_str::<LocalConfig>("ignore_file = [\".env\"]")
            .unwrap_err()
            .to_string();
        assert!(error.contains("ignore_file"), "{error}");
    }

    #[test]
    fn formats_a_config_that_can_be_parsed_again() {
        let config: Config = toml::from_str(
            r#"
            workspace_identifier = "my \"app\""
            ignore_files = [".gitignore"]
            mount_path = "/usr/src/app"
            custom_mappings = ["~/a:/b:ro", { host = "/c:d", mapped = "/e" }]
            "#,
        )
        .unwrap();
        let formatted = config.to_toml().unwrap();
        let parsed: Config = toml::from_str(&formatted).unwrap();
        assert_eq!(format!("{parsed:?}"), format!("{config:?}"));
    }
}
