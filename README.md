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

`mount_path` sets where the workspace is mounted in the container, which is also the directory Claude starts in:

```toml
mount_path = "/usr/src/my-app"
```

Claude keeps its memory and session history per path, so use a different one for each project to keep them apart. `claudestine init` sets it to `/usr/src/<folder name>` for new workspaces. Without it, the workspace is mounted at `/usr/src/claudestine`. A `WORKDIR` in the `Dockerfile` only applies while building the image, Claude always starts in `mount_path`. After changing it, Claude no longer finds the memory and sessions stored for the old path.

`config.toml` also lets you mount additional host paths into the container, similar to volumes in docker compose:

```toml
custom_mappings = [
    "~/.ssh:/root/.ssh:ro",                                       # host:container[:ro|rw]
    { host = "../shared", mapped = "/shared", readonly = true },  # same, as a table
]
```

Host paths may start with `~` and are otherwise relative to the workspace root; they must exist. Container paths are relative to `mount_path` unless absolute. A custom mapping replaces a built-in one with the same container path.

The image is only rebuilt when the claudestine version or the configuration (`config.toml`, `config.local.toml`, `Dockerfile` or an ignore file) changes. If your `Dockerfile` copies files from the workspace, list them in `build_files`, so that changing one of them also rebuilds the image on the next start:

```toml
build_files = ["mise.toml", "mise.lock"]
```

Paths are relative to the workspace root, and the files must exist. Use `claudestine build` to force a rebuild, e.g. to get newer tool versions.

For personal settings, create `.claudestine/config.local.toml`. It is ignored by git (via `.claudestine/.gitignore`, run `claudestine init` again to add it to an existing workspace) and takes the same keys as `config.toml`, all of them optional. Single values replace the ones from `config.toml`, while `ignore_files`, `build_files` and `custom_mappings` are added to them. A local mapping replaces a shared one with the same container path. `claudestine config show` prints the resulting config.

`Dockerfile` is the setup for the environment Claude Code will run in. In there you should:

- Install languages you are using for in process syntax check and linting
- Install tools claude code may be using

`isolates` is an file where you can specify the files and directories which Claude Code shouldn't be able to read. In most cases, you can just copy and paste your `.gitignore` file contents here but there may be exceptions.

The syntax is similar to `.gitignore`, but not the same:

- Paths are always relative to the workspace root. `.env` only hides the one in the root, use `**/.env` to hide it in subfolders too.
- Wildcards are expanded when the container starts. With `*.env`, a `new.env` created later is visible to Claude until the next `claudestine stop` and `start`.

Run `claudestine check` to see what is actually hidden.

## Usage

Run these in the root of the workspace:

- `claudestine start` starts Claude. If the workspace container is already running, it opens another session in it.
- `claudestine shell` opens a bash in the same container, e.g. to try out changes to the `Dockerfile`.
- `claudestine check` lists which files are hidden from Claude, what else it can see, and which rules match nothing. It doesn't need a running container.
- `claudestine stop` stops all running containers of this workspace, including all their sessions. Other checkouts of the same project keep running.

The first session is the main process of the container: when it ends, the container and all other sessions in it end too.

## Updating from 0.6.0 to 1.0.0

Stop all running claudestine containers, then run `claudestine update`. Check with `claudestine --version` that you are on 1.0.0, since the updater of 0.6.0 can report success even if the download failed. If you aren't, run the command from [Installation](#installation) instead.

Existing workspaces keep working, but do the following once in each of them:

1. Run `claudestine init`. It only adds missing files (e.g. `.claudestine/.gitignore`) and keeps your existing ones. Don't use `--force`, it would reset them.

2. Give the project its own path in the container. Before 1.0.0, every workspace was mounted at `/usr/src/claudestine`, so all projects shared one Claude memory and session history. Add this to `.claudestine/config.toml`:

   ```toml
   mount_path = "/usr/src/my-app"
   ```

   If your `Dockerfile` or other files refer to `/usr/src/claudestine`, adjust them too. A `WORKDIR` in the `Dockerfile` no longer affects where Claude starts, so you can remove it unless your build steps need it.

3. Claude starts with an empty memory at the new path. To keep the old one, copy it on the host. The folder name is the mount path with every character except letters and digits replaced by `-`:

   ```bash
   mkdir -p ~/.claude/projects/-usr-src-my-app
   cp -r ~/.claude/projects/-usr-src-claudestine/memory ~/.claude/projects/-usr-src-my-app/
   ```

   The old memory contains notes from all your projects, so delete the ones that don't belong to this project from the copy. Past sessions aren't moved, they stay in the old folder.

4. If your `Dockerfile` copies files from the workspace, list them in `build_files`. The image is no longer built on every start, so changes to these files would go unnoticed otherwise.

5. Check your ignore files for comments without a space before the `#`. `.env#note` used to hide `.env`, but now refers to a file with that full name, so **`.env` would become visible**. Write `.env # note` instead. This finds such lines:

   ```bash
   grep -nE '[^[:space:]]#' .claudestine/isolates
   ```

   Also check exceptions with wildcards like `!config/*.env`. They had no effect before, but now make the matching files visible.

Unknown keys in `config.toml` are now an error instead of being ignored, so typos no longer go unnoticed.

`claudestine run` is now called `claudestine start`, the old name still works. If claudestine is already running in a workspace, `start` attaches to that container instead of starting a second one. When you're done, `claudestine cleanup` removes the unused images of all versions.

## Notes

- If you are on windows: Sad story :'-(

- Docker containers are not a full isolation since they share the same kernel. There were two other project [Nanoclaw Firecracker](https://github.com/zwchristie/nanoclaw-firecracker) and [FireCClaw](https://github.com/aawlbt/FireCClaw) using firecracker but unfortunately they disappeared :( The goal for this project was to provide acceptable security measures for Claude Code with minimal DX drawbacks.

- The project is not battle tested and not illustirous to bugs.

## System requirements

Claude code installed with a plan
