use std::process::Command;

use anyhow::Context;
use nix::unistd::Pid;

pub fn start_pasta(pid: Pid) -> anyhow::Result<()> {
    let status = Command::new("pasta")
        .args([
            "--config-net",
            "--no-map-gw",
            "--quiet",
            "-t",
            "none",
            "-u",
            "none",
            "-T",
            "none",
            "-U",
            "none",
            "-D",
            "none",
            "-I",
            "eth0",
        ])
        .arg(pid.to_string())
        .status()
        .context("running pasta")?;
    anyhow::ensure!(status.success(), "pasta failed: {status}");
    Ok(())
}
