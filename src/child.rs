use std::ffi::CString;

use anyhow::Context;
use nix::{
    errno::Errno,
    mount::{MntFlags, MsFlags, mount, umount2},
    sys::stat::Mode,
    unistd::{chdir, execve, mkdir, pivot_root, sethostname},
};

use crate::config::Config;
use crate::rootfs::setup_rootfs;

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

    setup_rootfs(&config.rootfs).context("setting up rootfs")?;
    chdir(&config.rootfs).context("chdir rootfs")?;

    const OLD_ROOT: &str = ".old_root";
    match mkdir(OLD_ROOT, Mode::S_IRWXU) {
        Ok(()) | Err(Errno::EEXIST) => {}
        Err(e) => return Err(e).context("mkdir old_root"),
    };
    pivot_root(".", OLD_ROOT).context("pivot_root")?;
    chdir("/").context("chdir /")?;
    umount2(OLD_ROOT, MntFlags::MNT_DETACH).context("detaching old_root")?;
    std::fs::remove_dir(OLD_ROOT).context("removing old_root")?;

    let to_cstring = |s: &str| CString::new(s).unwrap();
    let program = to_cstring(&config.program);
    let mut args = vec![program.clone()];
    args.extend(config.args.iter().map(|a| to_cstring(a)));

    let env = [
        CString::new("PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin").unwrap(),
        CString::new("TERM=xterm-256color").unwrap(),
    ];

    execve(&program, &args, &env).context("execve")?;
}
