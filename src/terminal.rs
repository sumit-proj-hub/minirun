use std::{
    io::{IoSlice, IoSliceMut, Read, Write},
    os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd},
};

use anyhow::Context;
use nix::{
    cmsg_space,
    libc::{self},
    pty::openpty,
    sys::socket::{ControlMessage, ControlMessageOwned, MsgFlags, recvmsg, sendmsg},
    unistd::{dup2_stderr, dup2_stdin, dup2_stdout, setsid},
};

pub fn setup_pty_pair(child_sock: &OwnedFd) -> anyhow::Result<()> {
    let pty = openpty(None, None).context("failed to create PTY pair")?;
    let master = pty.master;
    let slave = pty.slave;

    setsid().context("setsid")?;
    let ret = unsafe { libc::ioctl(slave.as_raw_fd(), libc::TIOCSCTTY, 0) };
    if ret == -1 {
        return Err(std::io::Error::last_os_error()).context("ioctl TIOCSCTTY");
    }

    dup2_stdin(&slave).context("dup2 stdin")?;
    dup2_stdout(&slave).context("dup2 stdout")?;
    dup2_stderr(&slave).context("dup2 stderr")?;

    let iov = [IoSlice::new(&[0u8])];
    let fds = [master.as_raw_fd()];
    let cmsgs = [ControlMessage::ScmRights(&fds)];
    sendmsg::<()>(
        child_sock.as_raw_fd(),
        &iov,
        &cmsgs,
        MsgFlags::empty(),
        None,
    )
    .context("send PTY master to parent")?;

    Ok(())
}

pub fn receive_pty_master(parent_sock: &OwnedFd) -> anyhow::Result<OwnedFd> {
    let mut buf = [0u8];
    let mut iov = [IoSliceMut::new(&mut buf)];
    let mut cmsg_space = cmsg_space!([RawFd; 1]);

    let msg = recvmsg::<()>(
        parent_sock.as_raw_fd(),
        &mut iov,
        Some(&mut cmsg_space),
        MsgFlags::MSG_CMSG_CLOEXEC,
    )
    .context("recvmsg PTY master")?;

    if msg.bytes == 0 {
        anyhow::bail!("child socket closed without sending PTY master");
    }

    for cmsg in msg.cmsgs()? {
        if let ControlMessageOwned::ScmRights(fds) = cmsg
            && let Some(fd) = fds.into_iter().next()
        {
            let owned_fd = unsafe { OwnedFd::from_raw_fd(fd) };
            return Ok(owned_fd);
        }
    }

    anyhow::bail!("no PTY master FD received")
}

pub fn loop_mirror_pty_master(pty_master: OwnedFd) -> anyhow::Result<()> {
    let mut master = std::fs::File::from(pty_master);
    let mut out = std::io::stdout();
    let mut buf = [0u8; 4096];

    loop {
        match master.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                out.write_all(&buf[..n])
                    .context("write stdout from PTY master")?;
                out.flush().context("flush stdout")?;
            }
            Err(e) if e.raw_os_error() == Some(libc::EIO) => break,
            Err(e) => return Err(e).context("read PTY master"),
        }
    }

    Ok(())
}
