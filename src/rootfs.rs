use std::{os::unix::fs::symlink, path::Path};

use crate::constants::OLD_ROOT_DEV;
use anyhow::Context;
use nix::{
    fcntl::{OFlag, open},
    mount::{MsFlags, mount},
    sys::stat::Mode,
};

fn bind_device(name: &str) -> anyhow::Result<()> {
    let target = Path::new("/dev").join(name);
    open(
        &target,
        OFlag::O_CREAT | OFlag::O_WRONLY,
        Mode::from_bits_truncate(0o666),
    )?;
    mount(
        Some(&Path::new(OLD_ROOT_DEV).join(name)),
        &target,
        None::<&str>,
        MsFlags::MS_BIND,
        None::<&str>,
    )?;

    Ok(())
}

fn setup_dev_extras() -> anyhow::Result<()> {
    let pts_dir = "/dev/pts";
    std::fs::create_dir_all(pts_dir).context("creating /dev/pts")?;
    mount(
        Some("devpts"),
        pts_dir,
        Some("devpts"),
        MsFlags::MS_NOSUID | MsFlags::MS_NOEXEC,
        Some("newinstance,ptmxmode=0666,mode=0620"),
    )
    .context("mount /dev/pts")?;

    let shm_dir = "/dev/shm";
    std::fs::create_dir_all(shm_dir).context("creating /dev/shm")?;
    mount(
        Some("shm"),
        shm_dir,
        Some("tmpfs"),
        MsFlags::MS_NOSUID | MsFlags::MS_NOEXEC | MsFlags::MS_NODEV,
        Some("mode=1777,size=64m"),
    )
    .context("mount /dev/shm")?;

    let symlinks = [
        ("pts/ptmx", "/dev/ptmx"),
        ("/proc/self/fd", "/dev/fd"),
        ("/proc/self/fd/0", "/dev/stdin"),
        ("/proc/self/fd/1", "/dev/stdout"),
        ("/proc/self/fd/2", "/dev/stderr"),
    ];

    for (target, link_path) in symlinks {
        symlink(target, link_path).with_context(|| format!("creating {link_path} link"))?;
    }

    Ok(())
}

fn write_resolv_conf(contents: &[u8]) -> anyhow::Result<()> {
    std::fs::create_dir_all("/etc")?;
    match std::fs::remove_file("/etc/resolv.conf") {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
    std::fs::write("/etc/resolv.conf", contents)?;
    Ok(())
}

pub fn bind_onto_itself(dir: &Path) -> anyhow::Result<()> {
    mount(Some(dir), dir, None::<&str>, MsFlags::MS_BIND, None::<&str>)?;
    Ok(())
}

pub fn setup_container_fs(host_resolv: &[u8]) -> anyhow::Result<()> {
    std::fs::create_dir_all("/proc").context("create /proc")?;
    mount(
        Some("proc"),
        "/proc",
        Some("proc"),
        MsFlags::MS_NOSUID | MsFlags::MS_NODEV | MsFlags::MS_NOEXEC,
        None::<&str>,
    )
    .context("mount proc")?;

    std::fs::create_dir_all("/sys/fs/cgroup").context("create /sys/fs/cgroup")?;
    mount(
        Some("cgroup2"),
        "/sys/fs/cgroup",
        Some("cgroup2"),
        MsFlags::MS_RDONLY | MsFlags::MS_NOSUID | MsFlags::MS_NODEV | MsFlags::MS_NOEXEC,
        None::<&str>,
    )
    .context("mount cgroup2")?;

    std::fs::create_dir_all("/dev").context("create /dev")?;
    mount(
        Some("tmpfs"),
        "/dev",
        Some("tmpfs"),
        MsFlags::MS_NOSUID | MsFlags::MS_STRICTATIME,
        Some("mode=755,size=64k"),
    )
    .context("mount dev")?;

    ["null", "zero", "full", "random", "urandom", "tty"]
        .iter()
        .try_for_each(|s| bind_device(s).with_context(|| format!("binding /dev/{s}")))?;

    setup_dev_extras().context("setting up /dev extras")?;
    write_resolv_conf(host_resolv).context("writing /etc/resolv.conf")?;

    Ok(())
}
