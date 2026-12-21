use std::path::PathBuf;

pub struct Config {
    pub rootfs: PathBuf,
    pub program: String,
    pub args: Vec<String>,
    pub hostname: String,
}
