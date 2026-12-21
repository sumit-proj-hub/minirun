use std::path::Path;

use anyhow::Context;
use nix::{
    fcntl::{OFlag, open},
    mount::{MsFlags, mount},
    sys::stat::Mode,
};

fn bind_device(name: &str, dev_dir: &Path) -> nix::Result<()> {
    let target = dev_dir.join(name);
    open(
        &target,
        OFlag::O_CREAT | OFlag::O_WRONLY,
        Mode::from_bits_truncate(0o666),
    )?;
    mount(
        Some(&Path::new("/dev").join(name)),
        &target,
        None::<&str>,
        MsFlags::MS_BIND,
        None::<&str>,
    )?;

    Ok(())
}

pub fn setup_rootfs(rootfs: &Path) -> anyhow::Result<()> {
    mount(
        Some(rootfs),
        rootfs,
        None::<&str>,
        MsFlags::MS_BIND,
        None::<&str>,
    )
    .context("mount rootfs")?;

    mount(
        Some("proc"),
        &rootfs.join("proc"),
        Some("proc"),
        MsFlags::MS_NOSUID | MsFlags::MS_NODEV | MsFlags::MS_NOEXEC,
        None::<&str>,
    )
    .context("mount proc")?;

    let dev_dir = rootfs.join("dev");
    mount(
        Some("tmpfs"),
        &dev_dir,
        Some("tmpfs"),
        MsFlags::MS_NOSUID | MsFlags::MS_STRICTATIME,
        Some("mode=755,size=64k"),
    )
    .context("mount dev")?;

    ["null", "zero", "full", "random", "urandom", "tty"]
        .iter()
        .try_for_each(|s| bind_device(s, &dev_dir).with_context(|| format!("binding /dev/{s}")))?;

    Ok(())
}
