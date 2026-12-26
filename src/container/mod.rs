mod attachment;
pub mod env;
mod ignore;
mod volume;

use std::{os::unix::process::CommandExt, path::PathBuf, process::Command, rc::Rc, str::FromStr};

use anyhow::Result;
use log::info;

use crate::container::{
    env::EnvRecord,
    ignore::parse_ignore_rule_set,
    volume::{claudestine_config_mapping, volume_mappings_by_ignore_rule_sets},
};

use crate::workspace::Workspace;

pub struct Container<'a> {
    workspace: &'a Workspace,
    debug: bool,
}

pub struct Flags {
    pub debug: bool,
    pub prompt: Option<String>,
}

impl<'a> Container<'a> {
    pub fn new(workspace: &'a Workspace, flags: Rc<Flags>) -> Self {
        Self {
            workspace,
            debug: flags.debug,
        }
    }

    pub fn build(&self, no_cache: bool) -> Result<()> {
        info!("Building Dockerfile. This may take a while...");
        let mut command = Command::new("docker");
        command.args(
            [
                "build",
                "--file",
                format!("{}", self.workspace.resolved_dockerfile_path().display()).as_str(),
                "--tag",
                self.image_name().as_str(),
                { if no_cache { "--no-cache" } else { "" } },
                ".",
            ]
            .iter()
            .filter(|e| !(**e).eq("")),
        );
        if self.debug {
            command.status().expect("Failed to run docker build");
        } else {
            command.output()?;
        }

        info!("Built Dockerfile");
        Ok(())
    }

    pub fn start_or_attach(&self, flags: Rc<Flags>) -> Result<()> {
        if attachment::has_running_workspace_container(&self.workspace) {
            // self.attach()
        }
        // self.start(flags)
        Ok(())
    }

    fn start(&self, flags: Rc<Flags>) -> Result<()> {
        let environment_records: [Option<EnvRecord>; 0] = [];
        info!("Starting Claudestine...");
        let mut mappings = volume_mappings_by_ignore_rule_sets(
            self.workspace
                .ignore_files()
                .iter()
                .map(|i| parse_ignore_rule_set(PathBuf::from_str(i).unwrap()))
                .collect(),
        );
        if !self
            .workspace
            .config
            .include_claudestine_assets
            .or(Some(false))
            .unwrap()
        {
            mappings.push(claudestine_config_mapping());
        }
        let mut command_builder = Command::new("docker");
        command_builder
            .arg("run")
            .arg("--rm")
            .arg("--interactive")
            .arg("--tty")
            .arg("--env")
            .arg("TERM=xterm-256color")
            .arg("--name")
            .arg(self.container_name());
        if flags.prompt.is_some() {
            command_builder.arg(flags.prompt.clone().unwrap());
        }

        for environment_mapping in environment_records.iter().flatten() {
            command_builder
                .arg("--env")
                .arg(environment_mapping.serialize());
        }
        for rule in mappings {
            let arg = rule.serialize();
            command_builder.arg("--volume").arg(arg.as_str());
        }
        command_builder.arg(self.image_name());
        let cmd_str = std::iter::once(command_builder.get_program())
            .chain(command_builder.get_args())
            .map(|s| s.to_string_lossy())
            .collect::<Vec<_>>()
            .join(" ");
        if self.debug {
            info!("Running: {}", cmd_str);
        }
        let _ = command_builder.exec();
        info!("Stopping Claudestine");
        Ok(())
    }

    fn image_name(&self) -> String {
        format!(
            "{}-claudestine:{}-{}",
            &self.workspace.identifier(),
            env!("CARGO_PKG_VERSION"),
            &self.workspace.cache_key(),
        )
    }

    fn container_name(&self) -> String {
        format!(
            "claudestine-{}--{}",
            &self.workspace.identifier(),
            &self.workspace.cache_key()
        )
    }
}
