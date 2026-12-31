use std::io::{Read, Write};

use anyhow::Context;
use nix::{
    sched::{CloneFlags, clone, unshare},
    sys::{
        signal::{Signal, kill},
        socket::{AddressFamily, SockFlag, SockType, socketpair},
        wait::{WaitStatus, waitpid},
    },
    unistd::{getgid, getuid},
};

use crate::{
    cgroup::Cgroup,
    child,
    map_id::IdMap,
    network::start_pasta,
    terminal::{loop_mirror_pty_master, receive_pty_master},
};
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
        | CloneFlags::CLONE_NEWNET
        | CloneFlags::CLONE_NEWUTS
        | CloneFlags::CLONE_NEWIPC;

    let (mut reader, writer) = std::io::pipe().context("create sync pipe")?;
    let mut writer = Some(writer);
    let (parent_sock, child_sock) = socketpair(
        AddressFamily::Unix,
        SockType::Stream,
        None,
        SockFlag::SOCK_CLOEXEC,
    )
    .context("failed to create socketpair")?;
    let mut parent_sock = Some(parent_sock);

    let cgroup = Cgroup::create(&config.cgroup).context("create cgroup")?;

    let clone_clb = Box::new(|| {
        drop(parent_sock.take());
        drop(writer.take());

        if let Err(e) = nix::sys::prctl::set_pdeathsig(Signal::SIGKILL) {
            eprintln!("minirun: set pdeathsig: {e}");
            return 125;
        }

        if let Err(e) = reader.read_exact(&mut [0u8; 1]) {
            eprintln!("error waiting for parent: {e}");
            return 125;
        }

        if let Err(e) = cgroup.join() {
            eprintln!("failed child cgroup.join(): {e}");
            return 125;
        }

        if let Err(e) = unshare(CloneFlags::CLONE_NEWCGROUP) {
            eprintln!("minirun: unshare cgroup namespace: {e}");
            return 125;
        }

        match child::entry_point(&config, &child_sock) {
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

    if let Err(e) = write_uid_map(child_pid, &uid_maps)
        .and_then(|()| write_gid_map(child_pid, &gid_maps))
        .context("mapping IDs")
        .and_then(|()| start_pasta(child_pid).context("network setup"))
    {
        drop(writer);
        let _ = waitpid(child_pid, None);
        return Err(e);
    }

    if let Some(mut w) = writer {
        w.write_all(&[1]).context("signal child")?;
    }

    drop(child_sock);
    match receive_pty_master(&parent_sock.unwrap()) {
        Ok(pty_master) => {
            if let Err(e) = loop_mirror_pty_master(pty_master) {
                let _ = kill(child_pid, Signal::SIGKILL);
                let _ = waitpid(child_pid, None);
                return Err(e).context("loop_mirror_pty_master");
            }
        }
        Err(e) => {
            let _ = waitpid(child_pid, None);
            return Err(e).context("receive_pty_master");
        }
    }

    let code = match waitpid(child_pid, None).context("waitpid")? {
        WaitStatus::Exited(_, code) => code,
        WaitStatus::Signaled(_, sig, _) => 128 + sig as i32,
        other => anyhow::bail!("unexpected wait status: {other:?}"),
    };
    Ok(code)
}
