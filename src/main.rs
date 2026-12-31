mod caps;
mod cgroup;
mod child;
mod config;
mod constants;
mod container;
mod map_id;
mod network;
mod rootfs;
mod security;
mod terminal;

use anyhow::Context;
use clap::{Parser, Subcommand};
use std::{path::PathBuf, process::ExitCode};

use crate::config::CgroupConfig;

#[derive(Parser, Debug)]
#[command(name = "minirun", version, about = "A mini container runtime")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand, Debug)]
enum Commands {
    Run {
        rootfs: PathBuf,

        #[arg(required = true, trailing_var_arg = true, allow_hyphen_values = true)]
        cmd: Vec<String>,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match real_main(cli) {
        Ok(code) => ExitCode::from(code as u8),
        Err(e) => {
            eprintln!("minirun: {e:?}");
            ExitCode::from(125)
        }
    }
}

fn real_main(cli: Cli) -> anyhow::Result<i32> {
    match cli.command {
        Commands::Run { rootfs, cmd } => {
            let mut cmd_iter = cmd.into_iter();
            let program = cmd_iter.next().expect("cmd is required");
            let args: Vec<String> = cmd_iter.collect();

            container::run(config::Config {
                rootfs: std::fs::canonicalize(rootfs).context("rootfs path not found")?,
                program,
                args,
                hostname: "minirun".to_string(),
                cgroup: CgroupConfig {
                    pids_max: Some(64),
                    memory_max: Some(256 * 1024 * 1024),
                    cpu_max: Some((50_000, 100_000)),
                },
                keep_caps: caps::DEFAULT_CAPS,
                overlay_size: Some(128 * 1024 * 1024),
            })
        }
    }
}
