//! canwas CLI — snapshot inspection, validation, and project diagnostics.

use std::collections::HashMap;

use canwas_core::canvas::CanvasSnapshot;
use clap::{Parser, Subcommand, ValueEnum};
use tracing_subscriber::{fmt, EnvFilter};

#[derive(Parser)]
#[command(name = "canwas", version, about = "Infinite canvas toolkit for Rust")]
struct Cli {
    #[arg(short, long, action = clap::ArgAction::Count)]
    verbose: u8,

    #[arg(long, default_value = "text")]
    format: OutputFormat,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Clone, Copy, ValueEnum)]
enum OutputFormat {
    Text,
    Json,
}

#[derive(Subcommand)]
enum Commands {
    /// Print version and build information.
    Info,

    /// Validate a canvas snapshot file.
    Validate {
        /// Path to the snapshot JSON file.
        path: String,
    },

    /// Inspect a canvas snapshot file.
    Inspect {
        /// Path to the snapshot JSON file.
        path: String,
        /// Show per-node details.
        #[arg(long)]
        detailed: bool,
    },

    /// Print statistics for a canvas snapshot.
    Stats {
        /// Path to the snapshot JSON file.
        path: String,
    },
}

fn main() {
    let cli = Cli::parse();

    let filter = match cli.verbose {
        0 => "warn",
        1 => "info",
        2 => "debug",
        _ => "trace",
    };

    fmt()
        .with_env_filter(EnvFilter::new(filter))
        .with_target(false)
        .init();

    match cli.command {
        Commands::Info => cmd_info(),
        Commands::Validate { path } => cmd_validate(&path),
        Commands::Inspect { path, detailed } => cmd_inspect(&path, detailed),
        Commands::Stats { path } => cmd_stats(&path),
    }
}

fn cmd_info() {
    println!("canwas {}", env!("CARGO_PKG_VERSION"));
    println!("  engine:   canwas-core");
    println!("  renderer: canwas-renderer");
    println!("  edition:  2024");
}

fn cmd_validate(path: &str) {
    match load_snapshot(path) {
        Ok(snap) => {
            println!(
                "Valid snapshot: {} nodes, {} edges",
                snap.nodes.len(),
                snap.edges.len()
            );
        }
        Err(e) => {
            eprintln!("Invalid snapshot: {e}");
            std::process::exit(1);
        }
    }
}

fn cmd_inspect(path: &str, detailed: bool) {
    let snap = load_or_exit(path);

    println!("Canvas Snapshot");
    println!("  Nodes: {}", snap.nodes.len());
    println!("  Edges: {}", snap.edges.len());

    if detailed {
        println!("\nNodes:");
        for node in &snap.nodes {
            println!(
                "  {} [{}] at ({:.1}, {:.1})",
                node.id,
                node.content.type_name(),
                node.transform.position.x,
                node.transform.position.y,
            );
        }

        println!("\nEdges:");
        for edge in &snap.edges {
            println!("  {} → {}", edge.from, edge.to);
        }
    }
}

fn cmd_stats(path: &str) {
    let snap = load_or_exit(path);

    let mut type_counts: HashMap<&str, usize> = HashMap::new();
    for node in &snap.nodes {
        *type_counts.entry(node.content.type_name()).or_default() += 1;
    }

    println!("Canvas Statistics");
    println!("  Total nodes: {}", snap.nodes.len());
    println!("  Total edges: {}", snap.edges.len());
    println!("\n  Node types:");
    let mut sorted: Vec<_> = type_counts.into_iter().collect();
    sorted.sort_by_key(|(_, c)| std::cmp::Reverse(*c));
    for (name, count) in sorted {
        println!("    {name}: {count}");
    }
}

fn load_snapshot(path: &str) -> Result<CanvasSnapshot, Box<dyn std::error::Error>> {
    let data = std::fs::read_to_string(path)?;
    let snap: CanvasSnapshot = serde_json::from_str(&data)?;
    Ok(snap)
}

fn load_or_exit(path: &str) -> CanvasSnapshot {
    match load_snapshot(path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("Failed to load snapshot: {e}");
            std::process::exit(1);
        }
    }
}
