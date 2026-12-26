use std::ffi::CString;

use anyhow::Context;
use nix::{
    mount::{MntFlags, MsFlags, mount, umount2},
    unistd::{chdir, execve, pivot_root, sethostname},
};

use crate::{config::Config, rootfs::bind_onto_itself};
use crate::{constants::OLD_ROOT, rootfs::write_resolv_conf};
use crate::{rootfs::setup_container_fs, security::drop_privileges};

pub fn entry_point(config: &Config) -> anyhow::Result<()> {
    sethostname(&config.hostname).context("sethostname")?;

    mount(
        None::<&str>,
        "/",
        None::<&str>,
        MsFlags::MS_REC | MsFlags::MS_PRIVATE,
        None::<&str>,
    )
    .context("making root rprivate")?;

    bind_onto_itself(&config.rootfs).context("mount rootfs")?;

    let resolv = std::fs::read("/etc/resolv.conf").context("read host resolv.conf")?;
    chdir(&config.rootfs).context("chdir rootfs")?;

    std::fs::create_dir_all(OLD_ROOT).context("creating old_root")?;
    pivot_root(".", OLD_ROOT).context("pivot_root")?;
    chdir("/").context("chdir /")?;

    setup_container_fs().context("setting up container fs")?;
    umount2(OLD_ROOT, MntFlags::MNT_DETACH).context("detaching old_root")?;
    std::fs::remove_dir(OLD_ROOT).context("removing old_root")?;

    write_resolv_conf(&resolv).context("writing /etc/resolv.conf")?;

    drop_privileges(config.keep_caps).context("drop privileges")?;

    let to_cstring = |s: &str| CString::new(s).unwrap();
    let program = to_cstring(&config.program);
    let mut args = vec![program.clone()];
    args.extend(config.args.iter().map(|a| to_cstring(a)));

    let env = [
        CString::new("HOME=/root").unwrap(),
        CString::new("PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin").unwrap(),
        CString::new("TERM=xterm-256color").unwrap(),
    ];

    execve(&program, &args, &env).context("execve")?;
}
