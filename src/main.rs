use std::{
    env::current_dir,
    process::{self, ExitCode, Stdio},
    rc::Rc,
};

use anyhow::{Context, Result, ensure};
use log::{error, info};
mod container;
mod credentials;
mod setup;
mod workspace;

use clap::{Parser, Subcommand};

use crate::{
    container::{Container, Flags, is_claudestine_image},
    workspace::Workspace,
};

#[derive(Parser)]
#[command(version, about, long_about = None)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    Config {
        #[command(subcommand)]
        command: ConfigCommand,
    },
    /// Start claude in the workspace container, or attach to it if it's already running
    #[command(visible_alias = "attach", alias = "run")]
    Start {
        #[arg(long, default_value_t = false)]
        debug: bool,
        #[arg(long, default_value = None)]
        prompt: Option<String>,
    },
    /// Open a shell in the workspace container, starting it if it isn't running
    Shell {
        #[arg(long, default_value_t = false)]
        debug: bool,
    },
    /// Stop all running containers of this workspace
    Stop {
        #[arg(long, default_value_t = false)]
        debug: bool,
    },
    Init {
        #[arg(long, default_value_t = false)]
        force: bool,
    },
    Setup {},
    Build {
        #[arg(long, default_value_t = false)]
        debug: bool,
    },
    Cleanup {},
    Update {
        #[arg(long, default_value_t = false)]
        debug: bool,
    },
}
#[derive(Subcommand)]
enum ConfigCommand {
    Show {},
}

fn main() -> ExitCode {
    simple_logger::init_utc().unwrap();
    match run(Cli::parse().command) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            error!("{:#}", e);
            ExitCode::FAILURE
        }
    }
}

fn run(command: Command) -> Result<()> {
    match command {
        Command::Config { command } => match command {
            ConfigCommand::Show {} => {
                load_workspace()?.config.pretty_print();
                Ok(())
            }
        },
        Command::Start { debug, prompt } => {
            let workspace = load_workspace()?;
            info!("Welcome to claudestine!");
            Container::new(&workspace, Rc::new(Flags { debug, prompt })).start()
        }
        Command::Shell { debug } => {
            let workspace = load_workspace()?;
            container(&workspace, debug)
                .shell()
                .context("Couldn't open a shell")
        }
        Command::Stop { debug } => {
            let workspace = load_workspace()?;
            container(&workspace, debug)
                .stop()
                .context("Couldn't stop the containers")
        }
        Command::Init { force } => init(force).context("Couldn't initialize Claudestine"),
        Command::Build { debug } => {
            let workspace = load_workspace()?;
            container(&workspace, debug)
                .build(true)
                .context("Couldn't build the container")
        }
        Command::Setup {} => {
            info!("Setting up Claudestine...");
            setup::setup().context("Couldn't setup Claudestine")?;
            info!("Claudestine is set up!");
            Ok(())
        }
        Command::Update { debug } => update(debug),
        Command::Cleanup {} => cleanup().context("Couldn't clean up"),
    }
}

fn load_workspace() -> Result<Workspace> {
    Workspace::new(current_dir()?).context("Couldn't load the workspace")
}

fn container(workspace: &Workspace, debug: bool) -> Container<'_> {
    let flags = Flags {
        debug,
        prompt: None,
    };
    Container::new(workspace, Rc::new(flags))
}

fn init(force: bool) -> Result<()> {
    Workspace::init(current_dir()?, force)?;
    info!("Claudestine successfully initialized.");
    Ok(())
}

fn update(debug: bool) -> Result<()> {
    info!("Updating Claudestine...");
    let install_script =
        "https://raw.githubusercontent.com/LordSalmon/claudestine/main/scripts/install.sh";
    let output = || {
        if debug {
            Stdio::inherit()
        } else {
            Stdio::null()
        }
    };
    let status = process::Command::new("sh")
        .args(["-c", &format!("curl -fsSL '{}' | sh", install_script)])
        .stdout(output())
        .stderr(output())
        .status()
        .context("Couldn't run the update script")?;
    ensure!(status.success(), "Update failed");
    info!("Claudestine is now updated!");
    Ok(())
}

/// Removes all claudestine images that aren't used by a running container.
fn cleanup() -> Result<()> {
    let in_use = docker_lines(&["ps", "--format", "{{.Image}}"])?;
    let to_delete: Vec<String> = docker_lines(&["images", "--format", "{{.Repository}}:{{.Tag}}"])?
        .into_iter()
        .filter(|image| is_claudestine_image(image) && !in_use.contains(image))
        .collect();
    if to_delete.is_empty() {
        info!("No claudestine images to clean up.");
        return Ok(());
    }
    for image in &to_delete {
        info!("Removing image: {}", image);
    }
    let status = process::Command::new("docker")
        .arg("rmi")
        .args(&to_delete)
        .status()
        .context("Couldn't run docker")?;
    ensure!(status.success(), "docker rmi failed with {}", status);
    Ok(())
}

/// Runs docker with `args` and returns the lines it prints.
fn docker_lines(args: &[&str]) -> Result<Vec<String>> {
    let output = process::Command::new("docker")
        .args(args)
        .output()
        .context("Couldn't run docker")?;
    ensure!(
        output.status.success(),
        "docker {} failed with {}:\n{}",
        args[0],
        output.status,
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok(String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::to_owned)
        .collect())
}
