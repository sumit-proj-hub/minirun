use std::{
    io::{IoSlice, IoSliceMut, IsTerminal, Read, Write},
    os::fd::{AsFd, AsRawFd, FromRawFd, OwnedFd, RawFd},
};

use anyhow::Context;
use nix::{
    cmsg_space,
    fcntl::{FcntlArg, OFlag, fcntl},
    libc::{self},
    poll::{PollFd, PollFlags, PollTimeout, poll},
    pty::openpty,
    sys::{
        signal::{SigSet, Signal},
        signalfd::{SfdFlags, SignalFd},
        socket::{ControlMessage, ControlMessageOwned, MsgFlags, recvmsg, sendmsg},
        termios::{SetArg, Termios, cfmakeraw, tcgetattr, tcsetattr},
    },
    unistd::{dup2_stderr, dup2_stdin, dup2_stdout, read, setsid},
};

struct RawMode {
    original: Termios,
}

impl RawMode {
    fn enable() -> anyhow::Result<Option<Self>> {
        let stdin = std::io::stdin();
        if !stdin.is_terminal() {
            return Ok(None);
        }
        let original = tcgetattr(&stdin).context("tcgetattr(stdin)")?;
        let mut raw = original.clone();
        cfmakeraw(&mut raw);
        tcsetattr(&stdin, SetArg::TCSANOW, &raw).context("set terminal raw mode")?;
        Ok(Some(RawMode { original }))
    }
}

impl Drop for RawMode {
    fn drop(&mut self) {
        let _ = tcsetattr(std::io::stdin(), SetArg::TCSANOW, &self.original);
    }
}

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

fn copy_window_size(master: &std::fs::File) {
    let mut size: libc::winsize = unsafe { std::mem::zeroed() };
    if unsafe { libc::ioctl(libc::STDIN_FILENO, libc::TIOCGWINSZ, &mut size) } == 0 {
        unsafe {
            libc::ioctl(master.as_raw_fd(), libc::TIOCSWINSZ, &size);
        }
    }
}

pub fn loop_mirror_pty_master(pty_master: OwnedFd) -> anyhow::Result<()> {
    let _raw = RawMode::enable().context("failed to enable terminal rawmode")?;
    let stdin = std::io::stdin();
    let mut stdin_open = true;
    let mut master = std::fs::File::from(pty_master);
    let mut out = std::io::stdout();
    let mut buf = [0u8; 4096];

    let flags = fcntl(&master, FcntlArg::F_GETFL).context("get master flags")?;
    let flags = OFlag::from_bits_retain(flags) | OFlag::O_NONBLOCK;
    fcntl(&master, FcntlArg::F_SETFL(flags)).context("set master non-blocking")?;
    let mut pending = Vec::new();

    let mut mask = SigSet::empty();
    mask.add(Signal::SIGWINCH);
    mask.thread_block().context("block SIGWINCH")?;
    let winch = SignalFd::with_flags(&mask, SfdFlags::SFD_CLOEXEC).context("signalfd")?;
    copy_window_size(&master);

    loop {
        let (winch_ready, master_events, stdin_ready) = {
            let mut master_wants = PollFlags::POLLIN;
            if !pending.is_empty() {
                master_wants |= PollFlags::POLLOUT;
            }
            let mut fds = [
                PollFd::new(winch.as_fd(), PollFlags::POLLIN),
                PollFd::new(master.as_fd(), master_wants),
                PollFd::new(stdin.as_fd(), PollFlags::POLLIN),
            ];
            let watch_stdin = stdin_open && pending.is_empty();
            let n = if watch_stdin { 3 } else { 2 };
            poll(&mut fds[..n], PollTimeout::NONE).context("poll")?;
            (
                fds[0].any() == Some(true),
                fds[1].revents().unwrap_or(PollFlags::empty()),
                watch_stdin && fds[2].any() == Some(true),
            )
        };

        if winch_ready {
            winch.read_signal().context("read signalfd")?;
            copy_window_size(&master);
        }

        if master_events.intersects(PollFlags::POLLIN | PollFlags::POLLHUP | PollFlags::POLLERR) {
            match master.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    out.write_all(&buf[..n]).context("write stdout")?;
                    out.flush().context("flush stdout")?;
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(e) if e.raw_os_error() == Some(libc::EIO) => break,
                Err(e) => return Err(e).context("read PTY master"),
            }
        }

        if stdin_ready {
            match read(&stdin, &mut buf).context("read stdin")? {
                0 => stdin_open = false,
                n => pending.extend_from_slice(&buf[..n]),
            }
        }

        if !pending.is_empty() {
            match master.write(&pending) {
                Ok(n) => {
                    pending.drain(..n);
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(e) => return Err(e).context("write PTY master"),
            }
        }
    }

    Ok(())
}
