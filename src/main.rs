use std::{
    env::current_dir,
    process::{self, ExitCode},
};

use anyhow::{Context, Result, ensure};
use log::{error, info};
mod container;
mod credentials;
mod logger;
mod setup;
mod update;
mod welcome;
mod workspace;

use clap::{Parser, Subcommand};

use crate::{
    container::{Container, is_claudestine_image},
    welcome::welcome_message,
    workspace::Workspace,
};

#[derive(Parser)]
#[command(version, about, long_about = None)]
struct Cli {
    /// Show debug messages, the docker commands being run and other details
    #[arg(long, global = true)]
    debug: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Inspect the configuration
    Config {
        #[command(subcommand)]
        command: ConfigCommand,
    },
    /// Start claude in the workspace container, or attach to it if it's already running
    #[command(visible_alias = "attach", alias = "run")]
    Start {
        /// Start the session with this prompt
        #[arg(long, default_value = None)]
        prompt: Option<String>,
    },
    /// Open a shell in the workspace container, starting it if it isn't running
    Shell {},
    /// Stop all running containers of this workspace
    Stop {},
    /// Show which files are hidden from claude and what else it can see
    Check {},
    /// Set up claudestine in the current directory, keeping existing files
    Init {
        /// Recreate all files except config.local.toml
        #[arg(long, default_value_t = false)]
        force: bool,
    },
    /// Copy the claude credentials from the keychain (only needed on macOS)
    Setup {},
    /// Rebuild the image from scratch, e.g. to get newer tool versions
    Build {},
    /// Remove all claudestine images that aren't in use
    Cleanup {},
    /// Update claudestine to the latest release
    Update {},
}
#[derive(Subcommand)]
enum ConfigCommand {
    /// Print the config with the local overrides applied
    Show {},
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    logger::init(cli.debug);
    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            error!("{:#}", e);
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<()> {
    match cli.command {
        Command::Config { command } => match command {
            ConfigCommand::Show {} => {
                print!("{}", load_workspace()?.config.to_toml()?);
                Ok(())
            }
        },
        Command::Start { prompt } => {
            let workspace = load_workspace()?;
            info!("{}", welcome_message(&workspace));
            Container::new(&workspace).start(prompt)
        }
        Command::Shell {} => {
            let workspace = load_workspace()?;
            Container::new(&workspace)
                .shell()
                .context("Couldn't open a shell")
        }
        Command::Stop {} => {
            let workspace = load_workspace()?;
            Container::new(&workspace)
                .stop()
                .context("Couldn't stop the containers")
        }
        Command::Check {} => {
            let workspace = load_workspace()?;
            print!("{}", Container::new(&workspace).check()?);
            Ok(())
        }
        Command::Init { force } => {
            init(force).context("Couldn't initialize claudestine for that project")
        }
        Command::Build {} => {
            let workspace = load_workspace()?;
            Container::new(&workspace)
                .build(true)
                .context("Couldn't build the container")
        }
        Command::Setup {} => {
            info!("Setting up claudestine...");
            setup::setup().context("Couldn't setup claudestine")?;
            info!("Claudestine is set up!");
            Ok(())
        }
        Command::Update {} => update::update(cli.debug),
        Command::Cleanup {} => cleanup().context("Couldn't clean up"),
    }
}

fn load_workspace() -> Result<Workspace> {
    Workspace::new(current_dir()?).context("Couldn't load the workspace")
}

fn init(force: bool) -> Result<()> {
    Workspace::init(current_dir()?, force)?;
    info!("claudestine successfully initialized.");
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
