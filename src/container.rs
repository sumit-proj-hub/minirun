use nix::{
    sched::{CloneFlags, clone},
    sys::{
        signal::Signal,
        wait::{WaitStatus, waitpid},
    },
};
use std::path::PathBuf;

use crate::child;

pub struct Config {
    pub rootfs: PathBuf,
    pub program: String,
    pub args: Vec<String>,
    pub hostname: String,
}

pub fn run(config: Config) -> nix::Result<()> {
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
                    eprintln!("error occurred in child process: {e}");
                    1
                },
                Ok(()) => 0
            }),
            &mut stack,
            flags,
            Some(Signal::SIGCHLD as i32),
        )?
    };

    match waitpid(child_pid, None)? {
        WaitStatus::Exited(_, code) => println!("Child exited with code {code}"),
        status => println!("Child stopped/signaled: {status:?}"),
    }

    Ok(())
}
