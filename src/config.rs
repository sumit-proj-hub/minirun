use std::path::PathBuf;

pub struct Config {
    pub rootfs: PathBuf,
    pub program: String,
    pub args: Vec<String>,
    pub hostname: String,
    pub cgroup: CgroupConfig,
    pub keep_caps: u64,
    pub overlay_size: Option<u64>,
}

#[derive(Debug, Clone, Default)]
pub struct CgroupConfig {
    pub pids_max: Option<u64>,
    pub memory_max: Option<u64>,
    pub cpu_max: Option<(u64, u64)>,
}
