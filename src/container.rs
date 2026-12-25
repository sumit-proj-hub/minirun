use std::io::{Read, Write};

use anyhow::Context;
use nix::{
    sched::{CloneFlags, clone, unshare},
    sys::{
        signal::Signal,
        wait::{WaitStatus, waitpid},
    },
    unistd::{getgid, getuid},
};

use crate::{cgroup::Cgroup, child, config::CgroupConfig, map_id::IdMap};
use crate::{
    config::Config,
    map_id::{write_gid_map, write_uid_map},
};

pub fn run(config: Config) -> anyhow::Result<i32> {
    const STACK_SIZE: usize = 1024 * 1024;
    let mut stack = vec![0u8; STACK_SIZE];
    let flags = CloneFlags::CLONE_NEWPID
        | CloneFlags::CLONE_NEWUSER
        | CloneFlags::CLONE_NEWNS
        | CloneFlags::CLONE_NEWUTS
        | CloneFlags::CLONE_NEWIPC;

    let (mut reader, writer) = std::io::pipe().context("create sync pipe")?;
    let mut writer = Some(writer);

    let cgroup = Cgroup::create(&CgroupConfig {
        pids_max: Some(64),
        memory_max: Some(256 * 1024 * 1024),
        cpu_max: Some((50_000, 100_000)), // half a CPU
    })
    .context("create cgroup")?;

    let clone_clb = Box::new(|| {
        drop(writer.take());
        if let Err(e) = reader.read_exact(&mut [0u8; 1]) {
            eprintln!("error waiting for parent: {e}");
            return 125;
        }

        if let Err(e) = cgroup.join() {
            eprint!("failed child cgroup.join(): {e}");
            return 125;
        }

        if let Err(e) = unshare(CloneFlags::CLONE_NEWCGROUP) {
            eprintln!("minirun: unshare cgroup namespace: {e}");
            return 125;
        }

        match child::entry_point(&config) {
            Err(e) => {
                eprintln!("error occurred in child process: {e:?}");
                125
            }
            Ok(()) => 0,
        }
    });

    let child_pid = unsafe {
        clone(clone_clb, &mut stack, flags, Some(Signal::SIGCHLD as i32)).context("clone")?
    };

    let uid_maps = [IdMap {
        inside: 0,
        outside: getuid().as_raw(),
        count: 1,
    }];
    let gid_maps = [IdMap {
        inside: 0,
        outside: getgid().as_raw(),
        count: 1,
    }];
    write_uid_map(child_pid, &uid_maps).context("mapping UIDs")?;
    write_gid_map(child_pid, &gid_maps).context("mapping GIDs")?;

    if let Some(mut w) = writer {
        w.write_all(&[1]).context("signal child")?;
    }

    let code = match waitpid(child_pid, None).context("waitpid")? {
        WaitStatus::Exited(_, code) => code,
        WaitStatus::Signaled(_, sig, _) => 128 + sig as i32,
        other => anyhow::bail!("unexpected wait status: {other:?}"),
    };
    Ok(code)
}
