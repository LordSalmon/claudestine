mod check;
mod ignore;
mod volume;

use std::{
    os::unix::process::CommandExt,
    process::{Command, Stdio},
};

use anyhow::{Context, Result, bail};
use log::{debug, info, warn};

use crate::container::{
    ignore::{IgnoreRuleSet, parse_ignore_rule_set},
    volume::{
        VolumeMapping, apply_custom_mappings, claudestine_config_mapping, custom_mapping,
        volume_mappings_by_ignore_rule_sets,
    },
};
use crate::workspace::Workspace;

/// The processes started inside the container, both for `docker run` and `docker exec`.
const CLAUDE_EXECUTABLE: &str = "claude";
const SHELL_EXECUTABLE: &str = "bash";

pub struct Container<'a> {
    workspace: &'a Workspace,
}

impl<'a> Container<'a> {
    pub fn new(workspace: &'a Workspace) -> Self {
        Self { workspace }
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

        // Docker's output stays visible, since a build can take minutes.
        let status = command.status()?;
        if !status.success() {
            bail!("docker build failed with {}", status);
        }

        info!("Built Dockerfile");
        Ok(())
    }

    /// Entry point for both `start` and `attach`: attaches a new claude process to the
    /// workspace container if one is already running, otherwise builds the image (if
    /// needed) and starts a fresh container.
    ///
    /// On success this never returns, since the current process is replaced by docker.
    pub fn start(&self, prompt: Option<String>) -> Result<()> {
        self.open(CLAUDE_EXECUTABLE, prompt.as_slice())
    }

    /// Like [`Self::start`], but opens a shell instead of claude.
    pub fn shell(&self) -> Result<()> {
        self.open(SHELL_EXECUTABLE, &[])
    }

    /// Stops all running containers of this checkout, including ones started with an
    /// older configuration.
    pub fn stop(&self) -> Result<()> {
        let names = self.running_container_names()?;
        if names.is_empty() {
            info!("No running containers to stop.");
            return Ok(());
        }
        info!(
            "Stopping {}. This may take a few seconds...",
            names.join(", ")
        );
        let mut command = Command::new("docker");
        command.arg("stop").args(&names);
        self.log_command(&command);
        let output = command.output()?;
        if !output.status.success() {
            bail!(
                "docker stop failed with {}:\n{}",
                output.status,
                String::from_utf8_lossy(&output.stderr).trim()
            );
        }
        info!("Stopped {} container(s)", names.len());
        Ok(())
    }

    fn open(&self, executable: &str, arguments: &[String]) -> Result<()> {
        let names = self.running_container_names()?;
        // Prefer the container with the current configuration.
        let current = names.iter().find(|name| **name == self.container_name());
        if let Some(container_name) = current.or(names.first()) {
            self.attach(container_name, executable, arguments)
        } else {
            self.ensure_image()?;
            self.run(executable, arguments)
        }
    }

    /// Runs `docker exec` to spawn another process inside a running container.
    fn attach(&self, container_name: &str, executable: &str, arguments: &[String]) -> Result<()> {
        if container_name != self.container_name() {
            warn!(
                "The running container {} was started with an outdated workspace configuration. \
                 Run `claudestine stop` and start again to pick up the changes.",
                container_name
            );
        }
        info!("Attaching to running container {}...", container_name);
        self.exec(self.attach_command(container_name, executable, arguments))
    }

    fn attach_command(
        &self,
        container_name: &str,
        executable: &str,
        arguments: &[String],
    ) -> Command {
        let mut command = Command::new("docker");
        command
            .arg("exec")
            .arg("--interactive")
            .arg("--tty")
            .arg("--env")
            .arg("TERM=xterm-256color")
            .arg(container_name)
            .arg(executable)
            .args(arguments);
        command
    }

    /// Runs `docker run` to start a new workspace container with `executable` as its main process.
    fn run(&self, executable: &str, arguments: &[String]) -> Result<()> {
        info!("Starting...");
        self.exec(self.run_command(executable, arguments)?)
    }

    /// Describes what a new container could and couldn't see. Doesn't need docker.
    pub fn check(&self) -> Result<String> {
        let rule_sets = self.ignore_rule_sets();
        Ok(check::report(
            self.workspace.directory(),
            self.workspace.mount_path(),
            &rule_sets,
            &self.volume_mappings(&rule_sets)?,
        ))
    }

    fn ignore_rule_sets(&self) -> Vec<IgnoreRuleSet> {
        self.workspace
            .ignore_files()
            .into_iter()
            .map(|file| parse_ignore_rule_set(self.workspace.directory(), file))
            .collect()
    }

    /// Everything that is mounted into a new container.
    fn volume_mappings(&self, rule_sets: &[IgnoreRuleSet]) -> Result<Vec<VolumeMapping>> {
        let mut mappings = volume_mappings_by_ignore_rule_sets(
            self.workspace.directory(),
            self.workspace.mount_path(),
            rule_sets,
        );
        if !self
            .workspace
            .config
            .include_claudestine_assets
            .unwrap_or(false)
        {
            mappings.push(claudestine_config_mapping(self.workspace.mount_path()));
        }
        apply_custom_mappings(&mut mappings, self.custom_mappings()?);
        Ok(mappings)
    }

    fn run_command(&self, executable: &str, arguments: &[String]) -> Result<Command> {
        let mappings = self.volume_mappings(&self.ignore_rule_sets())?;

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
            .arg(executable)
            // Always start in the workspace, no matter which WORKDIR the Dockerfile sets.
            .arg("--workdir")
            .arg(self.workspace.mount_path());
        for mapping in mappings {
            command.arg("--volume").arg(mapping.serialize());
        }
        command.arg(self.image_name()).args(arguments);
        Ok(command)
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
                Ok(custom_mapping(
                    self.workspace.mount_path(),
                    host,
                    &mapping.mapped,
                    mapping.readonly,
                ))
            })
            .collect()
    }

    /// Builds the image only if no image for the current cache key exists yet.
    fn ensure_image(&self) -> Result<()> {
        if self.image_exists()? {
            debug!("Using existing image {}", self.image_name());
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

    /// Names of all running claudestine containers of this checkout, regardless of the
    /// configuration they were started with.
    fn running_container_names(&self) -> Result<Vec<String>> {
        let output = Command::new("docker")
            .args(["ps", "--format", "{{.Names}}"])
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
            .filter(|name| self.owns_container(name))
            .map(str::to_owned)
            .collect())
    }

    /// Replaces the current process with the given command. Only returns on failure.
    fn exec(&self, mut command: Command) -> Result<()> {
        self.log_command(&command);
        let error = command.exec();
        bail!("Couldn't run docker: {}", error)
    }

    fn log_command(&self, command: &Command) {
        let command_line = std::iter::once(command.get_program())
            .chain(command.get_args())
            .map(|s| s.to_string_lossy())
            .collect::<Vec<_>>()
            .join(" ");
        debug!("Running: {}", command_line);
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

    /// Whether the container was started from this checkout. Goes by the path only, so it
    /// also recognizes containers from before the workspace identifier was changed.
    fn owns_container(&self, name: &str) -> bool {
        name.strip_prefix("claudestine-")
            .and_then(|name| name.split_once("--"))
            .and_then(|(checkout, _)| checkout.rsplit_once('-'))
            .is_some_and(|(_, path_hash)| path_hash == self.workspace.path_hash())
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
    use std::{fs, path::Path};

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

    fn workspace(directory: &Path, extra_config: &str) -> Workspace {
        fs::create_dir_all(directory).unwrap();
        Workspace::init(directory.to_path_buf(), false).unwrap();
        fs::write(
            directory.join(".claudestine/config.toml"),
            format!("workspace_identifier = \"my-app\"\nignore_files = []\n{extra_config}"),
        )
        .unwrap();
        Workspace::new(directory.to_path_buf()).unwrap()
    }

    fn container(workspace: &Workspace) -> Container<'_> {
        Container::new(workspace)
    }

    fn args(command: &Command) -> Vec<String> {
        command
            .get_args()
            .map(|arg| arg.to_str().unwrap().to_owned())
            .collect()
    }

    /// All values passed for `flag`.
    fn values(args: &[String], flag: &str) -> Vec<String> {
        args.windows(2)
            .filter(|pair| pair[0] == flag)
            .map(|pair| pair[1].clone())
            .collect()
    }

    #[test]
    fn run_sets_the_entrypoint_and_passes_only_the_prompt() {
        let root = tempfile::tempdir().unwrap();
        let workspace = workspace(root.path(), "");

        let with_prompt = container(&workspace);
        let run = args(
            &with_prompt
                .run_command(CLAUDE_EXECUTABLE, &["hi there".to_string()])
                .unwrap(),
        );
        assert_eq!(values(&run, "--entrypoint"), ["claude"]);
        assert_eq!(values(&run, "--name"), [with_prompt.container_name()]);
        assert_eq!(
            run[run.len() - 2..],
            [with_prompt.image_name(), "hi there".to_string()]
        );

        let without_prompt = container(&workspace);
        let run = args(&without_prompt.run_command(CLAUDE_EXECUTABLE, &[]).unwrap());
        assert_eq!(run.last(), Some(&without_prompt.image_name()));
    }

    #[test]
    fn attach_runs_claude_in_the_given_container() {
        let root = tempfile::tempdir().unwrap();
        let workspace = workspace(root.path(), "");
        let exec = args(&container(&workspace).attach_command(
            "some-container",
            CLAUDE_EXECUTABLE,
            &["hi there".to_string()],
        ));
        assert_eq!(exec[0], "exec");
        assert_eq!(
            exec[exec.len() - 3..],
            ["some-container", "claude", "hi there"]
        );
    }

    #[test]
    fn run_hides_isolated_files_and_directories() {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir(root.path().join("secrets")).unwrap();
        fs::write(root.path().join(".env"), "").unwrap();
        let workspace = workspace(root.path(), "");
        fs::write(
            root.path().join(".claudestine/isolates"),
            ".env\nsecrets\n!secrets/public\n",
        )
        .unwrap();

        let run = args(
            &container(&workspace)
                .run_command(CLAUDE_EXECUTABLE, &[])
                .unwrap(),
        );
        let volumes = values(&run, "--volume");
        for expected in [
            ".:/usr/src/claudestine",
            "/dev/null:/usr/src/claudestine/.env",
            "/usr/src/claudestine/secrets",
            "./secrets/public:/usr/src/claudestine/secrets/public",
        ] {
            assert!(
                volumes.iter().any(|v| v == expected),
                "{expected} missing in {volumes:?}"
            );
        }
    }

    #[test]
    fn check_reports_what_is_visible_and_what_is_not() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path().canonicalize().unwrap();
        fs::create_dir_all(root.join("secrets/public")).unwrap();
        fs::create_dir(root.join("shared")).unwrap();
        fs::write(root.join(".env"), "").unwrap();
        fs::write(root.join("visible.txt"), "").unwrap();
        let config = "mount_path = \"/work\"\ncustom_mappings = [\"shared:/shared:ro\"]";
        let workspace = workspace(&root, config);
        fs::write(
            root.join(".claudestine/isolates"),
            ".env\nsecrets\n!secrets/public\n*.pem\n/gone\n",
        )
        .unwrap();

        let report = container(&workspace).check().unwrap();
        let root = root.display();
        for expected in [
            format!("{root} -> /work\n"),
            "\nHidden:\n  .claudestine/\n  .env\n  secrets/\n".to_string(),
            "\nExceptions, visible:\n  secrets/public/\n".to_string(),
            format!("  {root}/shared -> /shared (read-only)\n"),
            "\nRules that match nothing:\n  *.pem (in .claudestine/isolates)\n  \
             gone (in .claudestine/isolates)\n"
                .to_string(),
        ] {
            assert!(
                report.contains(&expected),
                "{expected:?} missing in\n{report}"
            );
        }
        assert!(!report.contains("visible.txt"));
    }

    #[test]
    fn claudestine_assets_are_hidden_unless_included() {
        let hidden = "/usr/src/claudestine/.claudestine".to_string();
        for (config, expect_hidden) in [
            ("", true),
            ("include_claudestine_assets = false", true),
            ("include_claudestine_assets = true", false),
        ] {
            let root = tempfile::tempdir().unwrap();
            let workspace = workspace(root.path(), config);
            let run = args(
                &container(&workspace)
                    .run_command(CLAUDE_EXECUTABLE, &[])
                    .unwrap(),
            );
            assert_eq!(
                values(&run, "--volume").contains(&hidden),
                expect_hidden,
                "{config:?}"
            );
        }
    }

    #[test]
    fn mount_path_moves_the_workspace_and_the_workdir() {
        let root = tempfile::tempdir().unwrap();
        fs::write(root.path().join(".env"), "").unwrap();
        let config = "mount_path = \"/work/app\"\ncustom_mappings = [\"/:rel\"]";
        let workspace = workspace(root.path(), config);
        fs::write(root.path().join(".claudestine/isolates"), ".env").unwrap();

        let run = args(
            &container(&workspace)
                .run_command(CLAUDE_EXECUTABLE, &[])
                .unwrap(),
        );
        assert_eq!(values(&run, "--workdir"), ["/work/app"]);
        let volumes = values(&run, "--volume");
        assert_eq!(
            volumes[volumes.len() - 4..],
            [
                ".:/work/app",
                "/dev/null:/work/app/.env",
                "/work/app/.claudestine",
                "/:/work/app/rel"
            ]
        );
    }

    #[test]
    fn uses_the_default_mount_path_if_none_is_configured() {
        let root = tempfile::tempdir().unwrap();
        let workspace = workspace(root.path(), "");
        let run = args(
            &container(&workspace)
                .run_command(CLAUDE_EXECUTABLE, &[])
                .unwrap(),
        );
        assert_eq!(values(&run, "--workdir"), ["/usr/src/claudestine"]);
        assert!(values(&run, "--volume").contains(&".:/usr/src/claudestine".to_string()));
    }

    #[test]
    fn shell_replaces_claude_in_new_and_running_containers() {
        let root = tempfile::tempdir().unwrap();
        let workspace = workspace(root.path(), "");
        let container = container(&workspace);

        let run = args(&container.run_command(SHELL_EXECUTABLE, &[]).unwrap());
        assert_eq!(values(&run, "--entrypoint"), ["bash"]);
        assert_eq!(run.last(), Some(&container.image_name()));

        let exec = args(&container.attach_command("some-container", SHELL_EXECUTABLE, &[]));
        assert_eq!(exec[exec.len() - 2..], ["some-container", "bash"]);
    }

    #[test]
    fn owns_all_containers_of_the_checkout_but_no_others() {
        let root = tempfile::tempdir().unwrap();
        let a = workspace(&root.path().join("a"), "");
        let b = workspace(&root.path().join("b"), "");
        let (a, b) = (container(&a), container(&b));
        let hash = a.workspace.path_hash();

        assert!(a.owns_container(&a.container_name()));
        assert!(a.owns_container(&format!("claudestine-my_app-{hash}--0123456789abcdef")));
        assert!(a.owns_container(&format!("claudestine-renamed-{hash}--0123456789abcdef")));

        assert!(!a.owns_container(&b.container_name()));
        assert!(!a.owns_container(&format!("other-my_app-{hash}--0123456789abcdef")));
        assert!(!a.owns_container("claudestine-my_app--0123456789abcdef"));
        assert!(!a.owns_container("postgres"));
    }

    #[test]
    fn checkouts_share_the_image_but_not_the_container() {
        let root = tempfile::tempdir().unwrap();
        let (a, b) = (
            workspace(&root.path().join("a"), ""),
            workspace(&root.path().join("b"), ""),
        );
        let (a, b) = (container(&a), container(&b));
        assert_eq!(a.image_name(), b.image_name());
        assert_ne!(a.container_name_prefix(), b.container_name_prefix());
        assert!(is_claudestine_image(&a.image_name()));
    }
}
