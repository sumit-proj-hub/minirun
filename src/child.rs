use std::{
    ffi::CString,
    path::{Path, PathBuf},
};

use nix::{
    errno::Errno,
    fcntl::{OFlag, open},
    mount::{MntFlags, MsFlags, mount, umount2},
    sys::stat::Mode,
    unistd::{chdir, execve, mkdir, pivot_root, sethostname},
};

use crate::container::Config;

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

fn setup_rootfs(rootfs: &PathBuf) -> nix::Result<()> {
    mount(
        Some(rootfs),
        rootfs,
        None::<&str>,
        MsFlags::MS_BIND,
        None::<&str>,
    )?;

    mount(
        Some("proc"),
        &rootfs.join("proc"),
        Some("proc"),
        MsFlags::MS_NOSUID | MsFlags::MS_NODEV | MsFlags::MS_NOEXEC,
        None::<&str>,
    )?;

    let dev_dir = rootfs.join("dev");
    mount(
        Some("tmpfs"),
        &dev_dir,
        Some("tmpfs"),
        MsFlags::MS_NOSUID | MsFlags::MS_STRICTATIME,
        Some("mode=755,size=64k"),
    )?;

    ["null", "zero", "full", "random", "urandom", "tty"]
        .iter()
        .try_for_each(|s| bind_device(s, &dev_dir))?;

    Ok(())
}

pub fn entry_point(config: &Config) -> nix::Result<()> {
    sethostname(&config.hostname)?;
    mount(
        None::<&str>,
        "/",
        None::<&str>,
        MsFlags::MS_REC | MsFlags::MS_PRIVATE,
        None::<&str>,
    )?;
    setup_rootfs(&config.rootfs)?;
    chdir(&config.rootfs)?;

    const OLD_ROOT: &str = ".old_root";
    match mkdir(OLD_ROOT, Mode::S_IRWXU) {
        Ok(()) | Err(Errno::EEXIST) => {}
        Err(e) => return Err(e),
    }
    pivot_root(".", OLD_ROOT)?;
    chdir("/")?;
    umount2(OLD_ROOT, MntFlags::MNT_DETACH)?;

    let to_cstring = |s: &str| CString::new(s).unwrap();
    let program = to_cstring(&config.program);
    let mut args = vec![program.clone()];
    args.extend(config.args.iter().map(|a| to_cstring(a)));

    let env = [
        CString::new("PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin").unwrap(),
        CString::new("TERM=xterm-256color").unwrap(),
    ];

    execve(&program, &args, &env)?;
}
