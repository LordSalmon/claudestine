pub mod env;
mod ignore;
mod volume;

use std::{
    os::unix::process::CommandExt,
    process::{Command, Stdio},
    rc::Rc,
};

use anyhow::{Context, Result, bail};
use log::{info, warn};

use crate::container::{
    env::EnvRecord,
    ignore::parse_ignore_rule_set,
    volume::{
        VolumeMapping, apply_custom_mappings, claudestine_config_mapping, custom_mapping,
        volume_mappings_by_ignore_rule_sets,
    },
};
use crate::workspace::Workspace;

/// The process started inside the container, both for `docker run` and `docker exec`.
const CLAUDE_EXECUTABLE: &str = "claude";

pub struct Flags {
    pub debug: bool,
    pub prompt: Option<String>,
}

pub struct Container<'a> {
    workspace: &'a Workspace,
    flags: Rc<Flags>,
}

impl<'a> Container<'a> {
    pub fn new(workspace: &'a Workspace, flags: Rc<Flags>) -> Self {
        Self { workspace, flags }
    }

    /// Builds the workspace image unconditionally.
    pub fn build(&self, no_cache: bool) -> Result<()> {
        info!("Building Dockerfile. This may take a while...");
        let dockerfile = self.workspace.resolved_dockerfile_path();
        let image_name = self.image_name();
        let mut command = Command::new("docker");
        command
            .arg("build")
            .arg("--file")
            .arg(&dockerfile)
            .arg("--tag")
            .arg(&image_name);
        if no_cache {
            command.arg("--no-cache");
        }
        command.arg(".");
        self.log_command(&command);

        if self.flags.debug {
            let status = command.status()?;
            if !status.success() {
                bail!("docker build failed with {}", status);
            }
        } else {
            let output = command.output()?;
            if !output.status.success() {
                bail!(
                    "docker build failed with {}:\n{}",
                    output.status,
                    String::from_utf8_lossy(&output.stderr).trim()
                );
            }
        }

        info!("Built Dockerfile");
        Ok(())
    }

    /// Entry point for both `start` and `attach`: attaches a new claude process to the
    /// workspace container if one is already running, otherwise builds the image (if
    /// needed) and starts a fresh container.
    ///
    /// On success this never returns, since the current process is replaced by docker.
    pub fn start(&self) -> Result<()> {
        if let Some(container_name) = self.running_container_name()? {
            self.attach(&container_name)
        } else {
            self.ensure_image()?;
            self.run()
        }
    }

    /// Runs `docker exec` to spawn another claude process inside a running container.
    fn attach(&self, container_name: &str) -> Result<()> {
        if container_name != self.container_name() {
            warn!(
                "The running container {} was started with an outdated workspace configuration. \
                 Stop it to pick up the changes.",
                container_name
            );
        }
        info!("Attaching to running container {}...", container_name);
        let mut command = Command::new("docker");
        command
            .arg("exec")
            .arg("--interactive")
            .arg("--tty")
            .arg("--env")
            .arg("TERM=xterm-256color")
            .arg(container_name)
            .arg(CLAUDE_EXECUTABLE);
        self.push_claude_arguments(&mut command);
        self.exec(command)
    }

    /// Runs `docker run` to start a new workspace container with claude as its main process.
    fn run(&self) -> Result<()> {
        info!("Starting Claudestine...");
        let environment_records: [Option<EnvRecord>; 0] = [];

        let mut mappings = volume_mappings_by_ignore_rule_sets(
            self.workspace
                .ignore_files()
                .into_iter()
                .map(parse_ignore_rule_set)
                .collect(),
        );
        if !self
            .workspace
            .config
            .include_claudestine_assets
            .unwrap_or(false)
        {
            mappings.push(claudestine_config_mapping());
        }
        apply_custom_mappings(&mut mappings, self.custom_mappings()?);

        let mut command = Command::new("docker");
        command
            .arg("run")
            .arg("--rm")
            .arg("--interactive")
            .arg("--tty")
            .arg("--env")
            .arg("TERM=xterm-256color")
            .arg("--name")
            .arg(self.container_name())
            // Overrides the image's entrypoint: Dockerfiles from older claudestine versions
            // set it to claude, which would turn a `claude` command into a prompt.
            .arg("--entrypoint")
            .arg(CLAUDE_EXECUTABLE);
        for environment_record in environment_records.iter().flatten() {
            command.arg("--env").arg(environment_record.serialize());
        }
        for mapping in mappings {
            command.arg("--volume").arg(mapping.serialize());
        }
        command.arg(self.image_name());
        self.push_claude_arguments(&mut command);
        self.exec(command)
    }

    /// The `custom_mappings` from the config, with host paths resolved.
    fn custom_mappings(&self) -> Result<Vec<VolumeMapping>> {
        self.workspace
            .config
            .custom_mappings
            .iter()
            .map(|mapping| -> Result<VolumeMapping> {
                let host = self
                    .workspace
                    .resolve_host_path(&mapping.host)
                    .with_context(|| format!("Invalid custom mapping for {}", mapping.mapped))?;
                Ok(custom_mapping(host, &mapping.mapped, mapping.readonly))
            })
            .collect()
    }

    /// Builds the image only if no image for the current cache key exists yet.
    fn ensure_image(&self) -> Result<()> {
        if self.image_exists()? {
            info!("Using existing image {}", self.image_name());
            Ok(())
        } else {
            self.build(false)
        }
    }

    fn image_exists(&self) -> Result<bool> {
        let status = Command::new("docker")
            .args(["image", "inspect", self.image_name().as_str()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()?;
        Ok(status.success())
    }

    /// Name of the running claudestine container of this checkout, regardless of the
    /// cache key it was started with.
    fn running_container_name(&self) -> Result<Option<String>> {
        let prefix = self.container_name_prefix();
        let output = Command::new("docker")
            .args([
                "ps",
                "--filter",
                format!("name=^{}", prefix).as_str(),
                "--format",
                "{{.Names}}",
            ])
            .output()?;
        if !output.status.success() {
            bail!(
                "docker ps failed with {}:\n{}",
                output.status,
                String::from_utf8_lossy(&output.stderr).trim()
            );
        }
        Ok(String::from_utf8_lossy(&output.stdout)
            .lines()
            .map(str::trim)
            .find(|name| name.starts_with(&prefix))
            .map(str::to_owned))
    }

    fn push_claude_arguments(&self, command: &mut Command) {
        if let Some(prompt) = &self.flags.prompt {
            command.arg(prompt);
        }
    }

    /// Replaces the current process with the given command. Only returns on failure.
    fn exec(&self, mut command: Command) -> Result<()> {
        self.log_command(&command);
        let error = command.exec();
        bail!("Couldn't run docker: {}", error)
    }

    fn log_command(&self, command: &Command) {
        if self.flags.debug {
            let command_line = std::iter::once(command.get_program())
                .chain(command.get_args())
                .map(|s| s.to_string_lossy())
                .collect::<Vec<_>>()
                .join(" ");
            info!("Running: {}", command_line);
        }
    }

    fn image_name(&self) -> String {
        format!(
            "{}-claudestine:{}-{}",
            self.workspace.identifier(),
            env!("CARGO_PKG_VERSION"),
            self.workspace.cache_key(),
        )
    }

    /// Identifies this checkout, so another one with the same identifier is never attached to.
    fn container_name_prefix(&self) -> String {
        format!(
            "claudestine-{}-{}--",
            self.workspace.identifier(),
            self.workspace.path_hash()
        )
    }

    fn container_name(&self) -> String {
        format!(
            "{}{}",
            self.container_name_prefix(),
            self.workspace.cache_key()
        )
    }
}

/// Whether `image` (`repository:tag`) was built by claudestine, in any version. Accepts
/// both `<version>-<cache key>` tags and the legacy ones without a cache key.
pub fn is_claudestine_image(image: &str) -> bool {
    let Some((repository, tag)) = image.rsplit_once(':') else {
        return false;
    };
    let version = match tag.split_once('-') {
        Some((version, key)) if is_cache_key(key) => version,
        Some(_) => return false,
        None => tag,
    };
    repository.ends_with("-claudestine") && is_version(version)
}

fn is_cache_key(key: &str) -> bool {
    key.len() == 16 && key.chars().all(|c| c.is_ascii_hexdigit())
}

fn is_version(version: &str) -> bool {
    let parts: Vec<&str> = version.split('.').collect();
    parts.len() == 3
        && parts
            .iter()
            .all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_current_and_legacy_images() {
        assert!(is_claudestine_image(
            "app-claudestine:0.6.0-cbf2ff942b9be8f2"
        ));
        assert!(is_claudestine_image("app-claudestine:0.6.0"));
        assert!(is_claudestine_image("app-claudestine:0.5.1"));
    }

    #[test]
    fn rejects_other_images() {
        for image in [
            "app:0.6.0",
            "app-claudestine:latest",
            "app-claudestine:<none>",
            "app-claudestine:0.6.0-beta",
            "app-claudestine:0.6.0-cbf2ff942b9be8f",
            "app-claudestine:0.6.0-zzf2ff942b9be8f2",
        ] {
            assert!(!is_claudestine_image(image), "{image}");
        }
    }
}
