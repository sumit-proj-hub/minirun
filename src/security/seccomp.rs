use std::{collections::BTreeMap, env::consts::ARCH};

use anyhow::Context;
use nix::libc;
use seccompiler::{
    BpfProgram, SeccompAction, SeccompCmpArgLen, SeccompCondition, SeccompFilter, SeccompRule,
    apply_filter,
};

pub fn install() -> anyhow::Result<()> {
    let new_userns = || -> anyhow::Result<SeccompRule> {
        let userns_flag = libc::CLONE_NEWUSER as u64;
        Ok(SeccompRule::new(vec![SeccompCondition::new(
            0,
            SeccompCmpArgLen::Qword,
            seccompiler::SeccompCmpOp::MaskedEq(userns_flag),
            userns_flag,
        )?])?)
    };

    let denied = BTreeMap::from([
        (libc::SYS_unshare, vec![new_userns()?]),
        (libc::SYS_clone, vec![new_userns()?]),
        (libc::SYS_keyctl, vec![]),
        (libc::SYS_add_key, vec![]),
        (libc::SYS_request_key, vec![]),
        (libc::SYS_bpf, vec![]),
        (libc::SYS_perf_event_open, vec![]),
        (libc::SYS_userfaultfd, vec![]),
        (libc::SYS_io_uring_setup, vec![]),
        (libc::SYS_mount, vec![]),
        (libc::SYS_umount2, vec![]),
        (libc::SYS_pivot_root, vec![]),
        (libc::SYS_setns, vec![]),
        (libc::SYS_open_tree, vec![]),
        (libc::SYS_move_mount, vec![]),
        (libc::SYS_fsopen, vec![]),
        (libc::SYS_fsmount, vec![]),
        (libc::SYS_fsconfig, vec![]),
        (libc::SYS_fspick, vec![]),
        (libc::SYS_mount_setattr, vec![]),
        (libc::SYS_init_module, vec![]),
        (libc::SYS_finit_module, vec![]),
        (libc::SYS_delete_module, vec![]),
        (libc::SYS_kexec_load, vec![]),
        (libc::SYS_kexec_file_load, vec![]),
        (libc::SYS_reboot, vec![]),
    ]);

    let clone3_rule = BTreeMap::from([(libc::SYS_clone3, vec![])]);

    for (rules, errno) in [(denied, libc::EPERM), (clone3_rule, libc::ENOSYS)] {
        let filter = SeccompFilter::new(
            rules,
            SeccompAction::Allow,
            SeccompAction::Errno(errno as u32),
            ARCH.try_into()?,
        )?;
        let program: BpfProgram = filter.try_into()?;
        apply_filter(&program).context("apply seccomp filter")?;
    }

    Ok(())
}
