#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod art;
mod bridge;
mod coach;
mod desktop;
mod evaluation;
mod game;

fn main() {
    if let Err(error) = run() {
        eprintln!("Spiresmith: {error}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if let Some(command) = args.first().and_then(|a| a.to_str()) {
        match command {
            "--install-bridge" if args.len() == 1 => {
                println!("{}", game::install_bridge()?);
                return Ok(());
            }
            "--diagnose" if args.len() == 1 => {
                println!("{}", game::diagnose()?);
                return Ok(());
            }
            "--replay" if args.len() == 2 => {
                let path = std::fs::canonicalize(&args[1]).map_err(|e| e.to_string())?;
                bridge::read_snapshot(&path)?;
                std::env::set_var("SPIRESMITH_REPLAY_FILE", path);
            }
            "--evaluate" if args.len() == 2 => {
                let report = evaluation::evaluate(std::path::Path::new(&args[1]))?;
                println!("{}", serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?);
                return Ok(());
            }
            _ => return Err("Usage: spiresmith [--install-bridge | --diagnose | --replay SNAPSHOT.json | --evaluate DECISIONS.json]".into()),
        }
    }
    desktop::run().map_err(|e| e.to_string())
}
