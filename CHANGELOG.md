# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [1.0.0] - 2026-12-27

<!-- Optional: one or two sentences summarizing the release, with a link to the update guide -->

This is the first stable release. It introduces some utility commands, reworks the behaviour of how a workspace is valued and treated in the code and gives better usability of both host environments and performance.

### Breaking

- The following Dockerfile instructions are now ignored: `WORKDIR`, `ENTRYPOINT`. Claudestine will take care of it.

`WORKDIR` gets now ignored since this is controllable via `mount_path` in `config.toml`

`ENTRYPOINT` gets now ignored because we can attach multiple claude sessions into one container. Furthermore, with `claudestine shell` it would have been obsolete anyway.

- Unknown fields in the `config.toml` are now forbidden.

### Added

- `claudestine shell` now starts / attaches to a workspace container and enters into the `bash` shell. This is useful for debugging purposes and inspecting the state of claude / the project inside the container.
- `claudestine stop` now stops all containers associated to that current workspace.
- `claudestine check` now lists all volume mappings and ignored types in the Terminal.
- In the `config.toml`, `build_files` can now be specified to declare a direct dependency between those files and the Dockerfile build state. Changing a file which changes the Docker image (e.g. `mise.toml` with mise tool installations at build time) would result in the same cache key and no new build, so there would be a divergence between declaration and runtime state.
- A local-only `config.local.toml` can now be created which overrides specified properties of the config.toml. This can be useful for user-based custom volume mappings such as screenshot directories which vary per host or person.
- `include_claudestine_assets` can now be specified in the config file which determines whether the `.claudestine` folder should get excluded by default when starting a new claude code session. This is off by default, but can be toggled to on, when working on claudestines configuration with claudestine is necessary.
- In the `config.toml`, `custom_mappings` can now be specified to mount arbitrary files and folders into the container to be reachable for claude code.

### Changed

- Renamed the `run` command to `start`. `attach` is an alias and `run` is the legacy command which is still working.
- `claudestine start` now doesn't start a new docker container automatically. If a container with the same cache key is already running for that workspace, it attaches the process with starting claude in the container via `docker exec`. This is useful for claude code sessions to talk to each other at runtime via their sockets.
- The logger is now simpler by default and expands via `--debug` globally.

### Fixed

- ignore declarations with a `#` in it, could have resulted in wrong mappings (e.g. `.env#note`).
- ignore declarations with a `!` in it, could have resulted in either faulty or no mappings. (e.g. `!config/*.env`)
- Error display for docker build is now improved and the exit code is adhered to correctly.
- `dockerfile_path` in the config was always rejected.
- `config show` now prints valid toml of the resolved config files (`config.toml` and `config.local.toml`) instead of the raw struct representation of the original config file.

### Security

- Updated dependencies
