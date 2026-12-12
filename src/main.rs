#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod coach;
mod desktop;
mod platform;
mod protocol;
mod rl;

use std::path::PathBuf;

fn main() {
    if let Err(error) = run() {
        eprintln!("Spire Visor: {error}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let mut replay_file: Option<PathBuf> = None;
    if let Some(command) = args.first().and_then(|a| a.to_str()) {
        match command {
            "--install-bridge" if args.len() == 1 => {
                println!("{}", platform::game::install_bridge()?);
                return Ok(());
            }
            "--diagnose" if args.len() == 1 => {
                println!("{}", platform::game::diagnose()?);
                return Ok(());
            }
            "--replay" if args.len() == 2 => {
                let path = std::fs::canonicalize(&args[1]).map_err(|e| e.to_string())?;
                platform::bridge::read_snapshot(&path)?;
                replay_file = Some(path);
            }
            _ => {
                return Err(
                    "Usage: spire-visor [--install-bridge | --diagnose | --replay SNAPSHOT.json]"
                        .into(),
                )
            }
        }
    }
    desktop::run(replay_file).map_err(|e| e.to_string())
}
