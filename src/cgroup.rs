use std::{fs, path::PathBuf};

use anyhow::Context;

use crate::config::CgroupConfig;

pub struct Cgroup {
    path: PathBuf,
}

impl Cgroup {
    pub fn create(cfg: &CgroupConfig) -> anyhow::Result<Self> {
        let own = fs::read_to_string("/proc/self/cgroup").context("read /proc/self/cgroup")?;
        let rel = own
            .lines()
            .find_map(|line| line.strip_prefix("0::/"))
            .context("no cgroup v2 entry in /proc/self/cgroup")?;
        let base = PathBuf::from("/sys/fs/cgroup").join(rel);

        let supervisor = base.join("supervisor");
        fs::create_dir(&supervisor).context("create supervisor cgroup")?;
        fs::write(supervisor.join("cgroup.procs"), "0").context("move minirun to supervisor")?;

        let mut controllers = vec![];
        let mut files = vec![];

        if let Some(n) = cfg.pids_max {
            controllers.push("+pids");
            files.push(("pids.max", n.to_string()));
        }
        if let Some(bytes) = cfg.memory_max {
            controllers.push("+memory");
            files.push(("memory.max", bytes.to_string()));
            files.push(("memory.swap.max", "0".to_string()));
        }
        if let Some((quota, period)) = cfg.cpu_max {
            controllers.push("+cpu");
            files.push(("cpu.max", format!("{quota} {period}")));
        }
        fs::write(base.join("cgroup.subtree_control"), controllers.join(" "))
            .context("enable controllers")?;

        let cgroup = Cgroup {
            path: base.join("container"),
        };
        fs::create_dir(&cgroup.path).context("create container cgroup")?;
        for (file, value) in files {
            fs::write(cgroup.path.join(file), value).with_context(|| format!("set {file}"))?;
        }
        Ok(cgroup)
    }

    pub fn join(&self) -> anyhow::Result<()> {
        fs::write(self.path.join("cgroup.procs"), "0").context("join cgroup")
    }
}

impl Drop for Cgroup {
    fn drop(&mut self) {
        if let Err(e) = fs::remove_dir(&self.path) {
            eprintln!("minirun: remove {}, {e}", self.path.display());
        }
    }
}
