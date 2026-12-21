use anyhow::Context;
use nix::{
    sched::{CloneFlags, clone},
    sys::{
        signal::Signal,
        wait::{WaitStatus, waitpid},
    },
};

use crate::child;
use crate::config::Config;

pub fn run(config: Config) -> anyhow::Result<i32> {
    const STACK_SIZE: usize = 1024 * 1024;
    let mut stack = vec![0u8; STACK_SIZE];
    let flags = CloneFlags::CLONE_NEWPID
        | CloneFlags::CLONE_NEWNS
        | CloneFlags::CLONE_NEWUTS
        | CloneFlags::CLONE_NEWIPC;
    let child_pid = unsafe {
        clone(
            Box::new(|| match child::entry_point(&config) {
                Err(e) => {
                    eprintln!("error occurred in child process: {e:?}");
                    125
                }
                Ok(()) => 0,
            }),
            &mut stack,
            flags,
            Some(Signal::SIGCHLD as i32),
        )
        .context("clone")?
    };

    let code = match waitpid(child_pid, None).context("waitpid")? {
        WaitStatus::Exited(_, code) => code,
        WaitStatus::Signaled(_, sig, _) => 128 + sig as i32,
        other => anyhow::bail!("unexpected wait status: {other:?}"),
    };
    Ok(code)
}
