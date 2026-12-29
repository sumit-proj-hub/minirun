# minirun

A small rootless Linux container runtime written in Rust, built directly on kernel primitives, without Docker, runc or a container library.

It is a personal learning project: the aim is to understand each mechanism a container is made of. It is a prototype, **not a security boundary to run untrusted code in**.

## Features

- **Namespaces:** PID, user, mount, UTS, IPC and cgroup
- **Rootless:** root inside the container maps to your own user on the host
- **Filesystem:** throwaway OverlayFS on tmpfs, `pivot_root`, and a minimal `/proc` and `/dev`
- **Resource limits:** cgroup v2 limits on processes, memory and CPU
- **Hardening:** reduced capabilities, `no_new_privs`, a seccomp deny-list, masked and read-only `/proc` paths

## Requirements

- Linux 6.6 or newer, with cgroup v2 and unprivileged user namespaces
- Rust 1.100 or newer
- `newuidmap` and `newgidmap` (the `uidmap` package on Debian and Ubuntu)
- systemd, for a delegated cgroup scope

## Getting started

Build:

```sh
cargo build
```

Get a root filesystem. Download the x86_64 "Mini root filesystem" from [Alpine Linux](https://alpinelinux.org/downloads/) and extract it as your normal user:

```sh
mkdir alpine-rootfs
tar -xzf alpine-minirootfs-*.tar.gz -C alpine-rootfs
```

Run a shell inside a container:

```sh
systemd-run --user --scope -p Delegate=yes \
  ./target/debug/minirun run ./alpine-rootfs /bin/sh
```

## Usage

```
minirun run <rootfs> <command> [args...]
```

- The command must be a full path inside the container, such as `/bin/ls`. There is no `PATH` search.
- The rootfs must not be under `/tmp`, and its path must not contain `,` or `:`.
- The exit code is the program's own, `128 + signal` if it was killed, or `125` for a runtime error.

## Defaults

There are no command-line options for these yet. They are set in `src/main.rs`.

| Setting | Value |
|---|---|
| Hostname | `minirun` |
| Max processes | 64 |
| Memory | 256 MiB, no swap |
| CPU | half of one core |
| Filesystem changes | discarded on exit |

With the overlay disabled in the config, changes are written directly to the rootfs. This is useful for installing applications into it. Don't do this while another container is using the same rootfs.

## Project layout

| File | Role |
|---|---|
| `main.rs` | Command line and configuration |
| `config.rs` | Settings for one run |
| `container.rs` | Parent side: cgroup, `clone`, ID maps, wait |
| `child.rs` | Setup inside the container, then `execve` |
| `rootfs.rs` | All container mounts |
| `cgroup.rs` | cgroup v2 creation, limits and cleanup |
| `map_id.rs` | UID and GID mapping |
| `security.rs`, `security/seccomp.rs` | Capabilities, `no_new_privs`, seccomp |
| `caps.rs` | Capability definitions |
| `constants.rs` | Shared paths |

## Limitations

- The container shares the host network.
- There is no PTY, signal forwarding or init process.
- Only one UID and GID are mapped, so some package installs may fail.
- Files written to the overlay use RAM and count against the memory limit.
- On kernels with x32 enabled, x32 syscalls can bypass the seccomp filter.

## Roadmap

1. Networking (network namespace, likely with `pasta`)
2. PTY, signal forwarding and a minimal init
3. Lifecycle commands (`create`, `start`, `stop`, `delete`, `ps`, `exec`) and JSON configuration
