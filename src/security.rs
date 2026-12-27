mod seccomp;

use anyhow::Context;
use nix::{errno::Errno, libc, sys::prctl::set_no_new_privs};

#[repr(C)]
struct CapHeader {
    version: u32,
    pid: i32,
}

#[repr(C)]
struct CapData {
    effective: u32,
    permitted: u32,
    inheritable: u32,
}

const VERSION_3: u32 = 0x2008_0522;
const ZERO: libc::c_ulong = 0;

fn drop_privileges(keep_caps: u64) -> anyhow::Result<()> {
    for cap in (0..64u32).filter(|&c| keep_caps & (1u64 << c) == 0) {
        let ret = unsafe {
            libc::prctl(
                libc::PR_CAPBSET_DROP,
                cap as libc::c_ulong,
                ZERO,
                ZERO,
                ZERO,
            )
        };
        match Errno::result(ret) {
            Ok(_) => {}
            Err(Errno::EINVAL) => break,
            Err(e) => return Err(e).context("drop bounding capability"),
        }
    }

    let ret = unsafe {
        libc::prctl(
            libc::PR_CAP_AMBIENT,
            libc::PR_CAP_AMBIENT_CLEAR_ALL,
            ZERO,
            ZERO,
            ZERO,
        )
    };
    Errno::result(ret).context("clear ambient set")?;

    let mut header = CapHeader {
        version: VERSION_3,
        pid: 0,
    };
    let half = |v: u32| CapData {
        effective: v,
        permitted: v,
        inheritable: 0,
    };
    let data = [half(keep_caps as u32), half((keep_caps >> 32) as u32)];
    let ret = unsafe { libc::syscall(libc::SYS_capset, &mut header, data.as_ptr()) };
    Errno::result(ret).context("capset")?;

    set_no_new_privs().context("set_no_new_privs")
}

pub fn restrict(keep_caps: u64) -> anyhow::Result<()> {
    drop_privileges(keep_caps).context("drop privileges")?;
    seccomp::install().context("install seccomp")
}
