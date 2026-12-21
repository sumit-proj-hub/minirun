use clap::{Parser, Subcommand};
use std::path::PathBuf;

mod child;
mod container;

#[derive(Parser, Debug)]
#[command(name = "minirun", version, about = "A mini container runtime")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand, Debug)]
enum Commands {
    Run {
        rootfs: PathBuf,

        #[arg(required = true, trailing_var_arg = true, allow_hyphen_values = true)]
        cmd: Vec<String>,
    },
}

fn main() {
    let cli = Cli::parse();

    match cli.command {
        Commands::Run { rootfs, cmd } => {
            let mut cmd_iter = cmd.into_iter();
            let program = cmd_iter.next().expect("cmd is required");
            let args: Vec<String> = cmd_iter.collect();

            println!("Rootfs : {}", rootfs.display());
            println!("Program: {}", program);
            println!("Args   : {:?}", args);

            if let Err(error) = container::run(container::Config {
                rootfs: rootfs,
                program: program,
                args: args,
                hostname: "minirun".to_string(),
            }) {
                println!("Failed to run container: {}", error);
            }
        }
    }
}
