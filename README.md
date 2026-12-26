# Claudestine

Run your Claude Code in a docker environment that lets you shield sensitive information and files which Claude Code could access elsewhere.

## Installation

Run:

```bash
curl -fsSL https://raw.githubusercontent.com/LordSalmon/claudestine/refs/heads/main/scripts/install.sh | bash
```

And follow the instructions

## Setup

### On Macos (not necessary for Linux)

Run:

```zsh
claudestine setup
```

### Repo setup

Run:

```bash
claudestine init
```

This creates a new folder `.claudestine` in which you can find `config.toml`, `Dockerfile` and `isolates`

`config.toml` lets you specify more isolate files, but for most cases `isolates` should suffice

`config.toml` also lets you mount additional host paths into the container, similar to volumes in docker compose:

```toml
custom_mappings = [
    "~/.ssh:/root/.ssh:ro",                                       # host:container[:ro|rw]
    { host = "../shared", mapped = "/shared", readonly = true },  # same, as a table
]
```

Host paths may start with `~` and are otherwise relative to the workspace root; they must exist. Container paths are relative to the container's working directory unless absolute. A custom mapping replaces a built-in one with the same container path.

For personal settings, create `.claudestine/config.local.toml`. It is ignored by git (via `.claudestine/.gitignore`, run `claudestine init` again to add it to an existing workspace) and takes the same keys as `config.toml`, all of them optional. Single values replace the ones from `config.toml`, while `ignore_files` and `custom_mappings` are added to them. A local mapping replaces a shared one with the same container path.

`Dockerfile` is the setup for the environment Claude Code will run in. In there you should:

- Install languages you are using for in process syntax check and linting
- Install tools claude code may be using

`isolates` is an file where you can specify the files and directories which Claude Code shouldn't be able to read. In most cases, you can just copy and paste your `.gitignore` file contents here but there may be exceptions.

## Notes

- If you are on windows: Sad story :'-(

- Docker containers are not a full isolation since they share the same kernel. There were two other project [Nanoclaw Firecracker](https://github.com/zwchristie/nanoclaw-firecracker) and [FireCClaw](https://github.com/aawlbt/FireCClaw) using firecracker but unfortunately they disappeared :( The goal for this project was to provide acceptable security measures for Claude Code with minimal DX drawbacks.

- The project is not battle tested and not illustirous to bugs.

## System requirements

Claude code installed with a plan
