use std::{fs, io, path::PathBuf};

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use fairy_data::{nanoka, normalizer};

#[derive(Parser)]
#[command(about = "Fairy Nanoka 快照与目录工具")]
struct Cli {
    #[arg(long, global = true, default_value = "data/raw/nanoka")]
    cache_root: PathBuf,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    Nanoka {
        #[command(subcommand)]
        command: Nanoka,
    },
    Data {
        #[command(subcommand)]
        command: Data,
    },
}

#[derive(Subcommand)]
enum Nanoka {
    Verify { version: String },
    Fetch { version: String },
    Seal { version: String },
}

#[derive(Subcommand)]
enum Data {
    Normalize {
        version: String,
        /// Output path. Omit to write JSON to stdout.
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    Inspect {
        version: String,
    },
}

fn main() -> Result<()> {
    let Cli {
        cache_root,
        command,
    } = Cli::parse();
    match command {
        Command::Nanoka { command } => {
            let snapshot = match command {
                Nanoka::Verify { version } => nanoka::verify(&cache_root, &version),
                Nanoka::Fetch { version } => nanoka::fetch(&cache_root, &version),
                Nanoka::Seal { version } => nanoka::seal(&cache_root, &version),
            }?;
            println!(
                "Nanoka {} {} ({} files)",
                snapshot.version,
                snapshot.snapshot_id,
                snapshot.files.len()
            );
        }
        Command::Data {
            command: Data::Normalize { version, output },
        } => {
            let catalog = normalizer::normalize(&cache_root, &version)?;
            if let Some(output) = output {
                let mut writer = io::BufWriter::new(
                    fs::File::create_new(&output)
                        .with_context(|| format!("创建 {}", output.display()))?,
                );
                serde_json::to_writer_pretty(&mut writer, &catalog)?;
                io::Write::flush(&mut writer)?;
            } else {
                serde_json::to_writer_pretty(io::stdout().lock(), &catalog)?;
                println!();
            }
        }
        Command::Data {
            command: Data::Inspect { version },
        } => {
            let catalog = normalizer::normalize(&cache_root, &version)?;
            print!("{}", normalizer::inspect(&catalog));
        }
    }
    Ok(())
}
