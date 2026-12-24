use std::process::Command;

use anyhow::Context;
use nix::unistd::Pid;

pub struct IdMap {
    pub inside: u32,
    pub outside: u32,
    pub count: u32,
}

fn write_map(tool: &str, pid: Pid, maps: &[IdMap]) -> anyhow::Result<()> {
    let mut cmd = Command::new(tool);
    cmd.arg(pid.to_string());
    for m in maps {
        cmd.args([m.inside, m.outside, m.count].map(|n| n.to_string()));
    }

    let status = cmd.status().with_context(|| format!("running {tool}"))?;
    anyhow::ensure!(status.success(), "{tool} failed: {status}");

    Ok(())
}

pub fn write_uid_map(pid: Pid, maps: &[IdMap]) -> anyhow::Result<()> {
    write_map("newuidmap", pid, maps)
}

pub fn write_gid_map(pid: Pid, maps: &[IdMap]) -> anyhow::Result<()> {
    write_map("newgidmap", pid, maps)
}
