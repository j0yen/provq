use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand, ValueEnum};

mod decode;
mod scan;
mod show;

#[derive(Parser)]
#[command(name = "provq", version, about = "Query provfs xattrs on files and trees")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Show provfs xattrs for one file.
    Show {
        path: PathBuf,
        #[arg(long, value_enum, default_value_t = ShowFormat::Json)]
        format: ShowFormat,
    },
    /// Scan a directory tree, filter, and print matches.
    Scan {
        dir: PathBuf,
        #[arg(long)]
        since: Option<String>,
        #[arg(long)]
        session: Option<String>,
        #[arg(long)]
        tool: Option<String>,
        #[arg(short = 'r', long, default_value_t = true)]
        recursive: bool,
        #[arg(long, conflicts_with = "recursive")]
        no_recursive: bool,
        #[arg(short = 'z', long)]
        null: bool,
        #[arg(long)]
        include_skipped: bool,
        #[arg(long, value_enum, default_value_t = ScanFormat::Json)]
        format: ScanFormat,
    },
}

#[derive(Copy, Clone, ValueEnum)]
enum ShowFormat {
    Json,
    Table,
    Raw,
}

#[derive(Copy, Clone, ValueEnum)]
enum ScanFormat {
    Json,
    Table,
    Paths,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match cli.cmd {
        Cmd::Show { path, format } => show::run(&path, format),
        Cmd::Scan {
            dir,
            since,
            session,
            tool,
            recursive,
            no_recursive,
            null,
            include_skipped,
            format,
        } => {
            let recurse = recursive && !no_recursive;
            scan::run(scan::Args {
                dir,
                since,
                session,
                tool,
                recursive: recurse,
                null,
                include_skipped,
                format,
            })
        }
    }
}
