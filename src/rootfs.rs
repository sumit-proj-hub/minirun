use std::{
    os::{fd::OwnedFd, unix::fs::symlink},
    path::{Path, PathBuf},
};

use crate::{constants::OLD_ROOT_DEV, terminal::setup_pty_pair};
use anyhow::Context;
use nix::{
    NixPath,
    errno::Errno,
    fcntl::{OFlag, open},
    libc,
    mount::{MsFlags, mount},
    sys::stat::Mode,
};

const MASKED_MOUNTS: &[&str] = &[
    "/proc/acpi",
    "/proc/asound",
    "/proc/interrupts",
    "/proc/kcore",
    "/proc/keys",
    "/proc/latency_stats",
    "/proc/sched_debug",
    "/proc/scsi",
    "/proc/timer_list",
    "/proc/timer_stats",
];

const READONLY_MOUNTS: &[&str] = &[
    "/proc/bus",
    "/proc/fs",
    "/proc/irq",
    "/proc/sys",
    "/proc/sysrq-trigger",
];

fn mask_path(path: &str) -> anyhow::Result<()> {
    let target = Path::new(path);

    if !target.exists() {
        return Ok(());
    }

    if target.is_dir() {
        mount(
            Some("tmpfs"),
            target,
            Some("tmpfs"),
            MsFlags::MS_RDONLY,
            None::<&str>,
        )?;
    } else {
        mount(
            Some("/dev/null"),
            target,
            None::<&str>,
            MsFlags::MS_BIND,
            None::<&str>,
        )?;
    }

    Ok(())
}

fn readonly_path(path: &str) -> anyhow::Result<()> {
    if !Path::new(path).exists() {
        return Ok(());
    }

    mount(
        Some(path),
        path,
        None::<&str>,
        MsFlags::MS_BIND | MsFlags::MS_REC,
        None::<&str>,
    )?;

    let attr = libc::mount_attr {
        attr_set: libc::MOUNT_ATTR_RDONLY,
        attr_clr: 0,
        propagation: 0,
        userns_fd: 0,
    };
    let ret = path.with_nix_path(|p| unsafe {
        libc::syscall(
            libc::SYS_mount_setattr,
            libc::AT_FDCWD,
            p.as_ptr(),
            libc::AT_RECURSIVE,
            &attr,
            size_of::<libc::mount_attr>(),
        )
    })?;
    Errno::result(ret).context("mount_setattr")?;
    Ok(())
}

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

pub fn write_resolv_conf(contents: &[u8]) -> anyhow::Result<()> {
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
    mount(
        Some(dir),
        dir,
        None::<&str>,
        MsFlags::MS_BIND | MsFlags::MS_REC,
        None::<&str>,
    )?;
    Ok(())
}

pub fn setup_container_fs(child_sock: &OwnedFd) -> anyhow::Result<()> {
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

    setup_pty_pair(child_sock).context("setup_pty_pair")?;

    for p in MASKED_MOUNTS {
        mask_path(p).with_context(|| format!("mask {p}"))?;
    }
    for p in READONLY_MOUNTS {
        readonly_path(p).with_context(|| format!("make {p} readonly"))?;
    }

    Ok(())
}

// IMPORTANT missing edge case: mount fails if lower is under /tmp before call
pub fn mount_overlay(lower: &Path, size: u64) -> anyhow::Result<PathBuf> {
    let base = Path::new("/tmp");
    let tmpfs_options = format!("size={size}");
    mount(
        Some("tmpfs"),
        base,
        Some("tmpfs"),
        MsFlags::MS_NOSUID | MsFlags::MS_NODEV,
        Some(tmpfs_options.as_str()),
    )
    .context("mount overlay tmpfs")?;

    let [upper, work, merged] = ["upper", "work", "merged"].map(|d| base.join(d));
    for dir in [&upper, &work, &merged] {
        std::fs::create_dir(dir).with_context(|| format!("create {}", dir.display()))?;
    }

    let overlay_options = format!(
        "lowerdir={},upperdir={},workdir={},userxattr",
        lower.display(),
        upper.display(),
        work.display()
    );
    mount(
        Some("overlay"),
        &merged,
        Some("overlay"),
        MsFlags::empty(),
        Some(overlay_options.as_str()),
    )
    .context("mount overlay")?;

    Ok(merged)
}
