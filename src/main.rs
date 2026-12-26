use std::{env::current_dir, rc::Rc};

use anyhow::{Context, Result};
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

fn main() {
    simple_logger::init_utc().unwrap();
    let cli = Cli::parse();

    match cli.command {
        Command::Config { command } => match command {
            ConfigCommand::Show {} => match load_workspace() {
                Ok(workspace) => workspace.config.pretty_print(),
                Err(e) => error!("{:#}", e),
            },
        },
        Command::Start { debug, prompt } => match load_workspace() {
            Ok(workspace) => {
                info!("Welcome to claudestine!");
                let container = Container::new(&workspace, Rc::new(Flags { debug, prompt }));
                if let Err(e) = container.start() {
                    error!("{:#}", e);
                    if !debug {
                        error!("Try running it with --debug");
                    }
                }
            }
            Err(e) => error!("{:#}", e),
        },
        Command::Shell { debug } => match load_workspace() {
            Ok(workspace) => {
                let flags = Flags {
                    debug,
                    prompt: None,
                };
                if let Err(e) = Container::new(&workspace, Rc::new(flags)).shell() {
                    error!("Couldn't open a shell: {:#}", e);
                }
            }
            Err(e) => error!("{:#}", e),
        },
        Command::Stop { debug } => match load_workspace() {
            Ok(workspace) => {
                let flags = Flags {
                    debug,
                    prompt: None,
                };
                if let Err(e) = Container::new(&workspace, Rc::new(flags)).stop() {
                    error!("Couldn't stop the containers: {:#}", e);
                }
            }
            Err(e) => error!("{:#}", e),
        },
        Command::Init { force } => {
            if let Err(e) = init(force) {
                error!("Couldn't initialize Claudestine: {:#}", e);
            }
        }
        Command::Build { debug } => match load_workspace() {
            Ok(workspace) => {
                let container = Container::new(
                    &workspace,
                    Rc::new(Flags {
                        debug,
                        prompt: None,
                    }),
                );
                if let Err(e) = container.build(true) {
                    error!("Couldn't build the container: {:#}", e);
                }
            }
            Err(e) => error!("{:#}", e),
        },
        Command::Setup {} => {
            info!("Setting up Claudestine...");
            if let Err(e) = setup::setup() {
                error!("Couldn't setup Claudestine");
                error!("{:?}", e);
            } else {
                info!("Claudestine is set up!");
            }
        }
        Command::Update { debug } => {
            info!("Updating Claudestine...");
            let install_script =
                "https://raw.githubusercontent.com/LordSalmon/claudestine/main/scripts/install.sh";
            let status = std::process::Command::new("sh")
                .args(["-c", &format!("curl -fsSL '{}' | sh", install_script)])
                .stdout(if debug {
                    std::process::Stdio::inherit()
                } else {
                    std::process::Stdio::null()
                })
                .stderr(if debug {
                    std::process::Stdio::inherit()
                } else {
                    std::process::Stdio::null()
                })
                .status()
                .expect("Failed to run update script");
            if status.success() {
                info!("Claudestine is now updated!");
            } else {
                error!("Update failed");
            }
        }
        Command::Cleanup {} => {
            let in_use: std::collections::HashSet<String> = {
                let out = std::process::Command::new("docker")
                    .args(["ps", "--format", "{{.Image}}"])
                    .output()
                    .expect("Failed to run docker ps");
                String::from_utf8_lossy(&out.stdout)
                    .lines()
                    .map(str::to_owned)
                    .collect()
            };
            let output = std::process::Command::new("docker")
                .args(["images", "--format", "{{.Repository}}:{{.Tag}}"])
                .output()
                .expect("Failed to run docker images");
            let stdout = String::from_utf8_lossy(&output.stdout);
            let to_delete: Vec<&str> = stdout
                .lines()
                .filter(|line| is_claudestine_image(line) && !in_use.contains(*line))
                .collect();
            if to_delete.is_empty() {
                info!("No claudestine images to clean up.");
            } else {
                for image in &to_delete {
                    info!("Removing image: {}", image);
                }
                let status = std::process::Command::new("docker")
                    .arg("rmi")
                    .args(&to_delete)
                    .status()
                    .expect("Failed to run docker rmi");
                if !status.success() {
                    error!("docker rmi failed");
                }
            }
        }
    }
}

fn load_workspace() -> Result<Workspace> {
    Workspace::new(current_dir()?).context("Couldn't load the workspace")
}

fn init(force: bool) -> Result<()> {
    Workspace::init(current_dir()?, force)?;
    info!("Claudestine successfully initialized.");
    Ok(())
}
