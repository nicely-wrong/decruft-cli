mod archive;
mod client;
mod commands;
mod config;
mod project_link;

use anyhow::Result;
use clap::{CommandFactory, Parser, Subcommand, ValueEnum};
use clap_complete::{Shell, generate};
use prescan::ScanEffort;
use prescan::upload::UploadFilterOptions;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum EffortArg {
    #[value(alias = "minimal", alias = "min")]
    Quick,
    #[value(alias = "medium", alias = "med")]
    Standard,
    #[value(alias = "maximum", alias = "max")]
    Deep,
}

impl From<EffortArg> for ScanEffort {
    fn from(value: EffortArg) -> Self {
        match value {
            EffortArg::Quick => Self::Minimal,
            EffortArg::Standard => Self::Medium,
            EffortArg::Deep => Self::Maximum,
        }
    }
}

#[derive(Parser)]
#[command(
    name = "decruft",
    version,
    about = "Codebase audit CLI (decruft.io)"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Authenticate with your decruft.io API key
    Auth {
        #[command(subcommand)]
        action: AuthCommands,
    },
    /// Initialize a project in this directory and add it to your dashboard
    Init {
        /// Project folder (defaults to current directory)
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Override project name
        #[arg(long)]
        name: Option<String>,
    },
    /// Preview every file that would be uploaded and flag possible secrets (offline)
    #[command(aliases = ["files", "dry-run"])]
    Preview {
        /// Project folder to inspect (defaults to current directory)
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Include untracked non-ignored files (by default only Git-tracked files are included)
        #[arg(long)]
        include_untracked: bool,
        /// Include binary/media assets (skipped by default)
        #[arg(long)]
        include_binary: bool,
        /// Exclude path/glob pattern (gitignore syntax; repeatable)
        #[arg(short = 'x', long = "exclude", value_name = "PATTERN")]
        exclude: Vec<String>,
        /// Output machine-readable JSON
        #[arg(long)]
        json: bool,
    },
    /// Count production LOC, estimate cost (quick/standard/deep), and sync to dashboard
    #[command(aliases = ["estimate", "prescan"])]
    Check {
        /// Project folder to inspect (defaults to current directory)
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Effort tier to save on the project (quick 1x, standard 3x, deep 5x)
        #[arg(short = 'e', long, value_enum)]
        effort: Option<EffortArg>,
        /// Include untracked non-ignored files (by default only Git-tracked files are included)
        #[arg(long)]
        include_untracked: bool,
        /// Include binary/media assets (skipped by default)
        #[arg(long)]
        include_binary: bool,
        /// Exclude path/glob pattern (gitignore syntax; repeatable)
        #[arg(short = 'x', long = "exclude", value_name = "PATTERN")]
        exclude: Vec<String>,
        /// Output machine-readable JSON
        #[arg(long)]
        json: bool,
    },
    /// Upload selected project files and start the audit run
    #[command(aliases = ["run", "start", "index"])]
    Scan {
        /// Project folder to scan (defaults to current directory)
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Scan effort tier: quick (1x), standard (3x), or deep (5x)
        #[arg(short = 'e', long, value_enum)]
        effort: Option<EffortArg>,
        /// Override project name
        #[arg(long)]
        name: Option<String>,
        /// Reuse an existing project ID
        #[arg(long)]
        project_id: Option<String>,
        /// Incremental re-scan (80% off after a previous scan)
        #[arg(long)]
        incremental: bool,
        /// Include untracked non-ignored files (by default only Git-tracked files are included)
        #[arg(long)]
        include_untracked: bool,
        /// Include binary/media assets (skipped by default)
        #[arg(long)]
        include_binary: bool,
        /// Exclude path/glob pattern (gitignore syntax; repeatable)
        #[arg(short = 'x', long = "exclude", value_name = "PATTERN")]
        exclude: Vec<String>,
        /// List every file that would be uploaded and estimate cost without uploading anything
        #[arg(long)]
        dry_run: bool,
        /// Allow non-interactive upload even when possible secrets are flagged
        #[arg(long)]
        allow_secrets: bool,
        /// Skip confirmation prompt
        #[arg(short = 'y', long)]
        yes: bool,
        /// Return immediately after queueing
        #[arg(long)]
        detach: bool,
        /// Save completed Markdown report to a file
        #[arg(short = 'o', long = "out")]
        out: Option<PathBuf>,
    },
    /// Show credit balance and recent transactions
    Balance,
    /// List your projects
    Projects,
    /// Delete one or more projects from your dashboard (by ID, name, or current directory)
    #[command(aliases = ["rm", "remove"])]
    Delete {
        /// Project ID(s) or name(s) (defaults to linked project in current directory)
        targets: Vec<String>,
        /// Skip confirmation prompt
        #[arg(short = 'y', long)]
        yes: bool,
    },
    /// Print or save a completed Markdown report
    Report {
        project_id: String,
        #[arg(short = 'o', long = "out")]
        out: Option<PathBuf>,
    },
    /// Generate shell completions
    Completions { shell: Shell },
    /// Remove local credentials and CLI binary
    Uninstall,
}

#[derive(Subcommand)]
enum AuthCommands {
    /// Save server URL and personal API key
    Login {
        #[arg(long)]
        server: Option<String>,
        #[arg(long)]
        api_key: Option<String>,
    },
    /// Verify current authentication and balance
    Status,
    /// Remove local credentials
    Logout,
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Commands::Auth { action } => match action {
            AuthCommands::Login { server, api_key } => {
                commands::auth::login(server, api_key).await
            }
            AuthCommands::Status => commands::auth::status().await,
            AuthCommands::Logout => commands::auth::logout().await,
        },
        Commands::Init { path, name } => commands::init::run(&path, name.as_deref()).await,
        Commands::Preview {
            path,
            include_untracked,
            include_binary,
            exclude,
            json,
        } => commands::preview::run(
            &path,
            UploadFilterOptions {
                include_untracked,
                include_binary,
                exclude_patterns: exclude,
            },
            json,
        ),
        Commands::Check {
            path,
            effort,
            include_untracked,
            include_binary,
            exclude,
            json,
        } => {
            commands::prescan::run(
                &path,
                effort.map(Into::into),
                UploadFilterOptions {
                    include_untracked,
                    include_binary,
                    exclude_patterns: exclude,
                },
                json,
            )
            .await
        }
        Commands::Scan {
            path,
            effort,
            name,
            project_id,
            incremental,
            include_untracked,
            include_binary,
            exclude,
            dry_run,
            allow_secrets,
            yes,
            detach,
            out,
        } => {
            commands::scan::run(commands::scan::ScanOptions {
                path,
                effort: effort.map(Into::into),
                name,
                project_id,
                incremental,
                include_untracked,
                include_binary,
                exclude_patterns: exclude,
                dry_run,
                allow_secrets,
                yes,
                detach,
                out_file: out,
            })
            .await
        }
        Commands::Balance => commands::account::balance().await,
        Commands::Projects => commands::account::projects().await,
        Commands::Delete { targets, yes } => {
            commands::account::delete_projects(&targets, yes).await
        }
        Commands::Report { project_id, out } => {
            commands::account::report(&project_id, out.as_deref()).await
        }
        Commands::Completions { shell } => {
            let mut cmd = Cli::command();
            generate(shell, &mut cmd, "decruft", &mut std::io::stdout());
            Ok(())
        }
        Commands::Uninstall => commands::account::uninstall().await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effort_flag_accepts_new_and_legacy_names() {
        for (arg, expected) in [
            ("quick", ScanEffort::Minimal),
            ("minimal", ScanEffort::Minimal),
            ("standard", ScanEffort::Medium),
            ("medium", ScanEffort::Medium),
            ("deep", ScanEffort::Maximum),
            ("maximum", ScanEffort::Maximum),
        ] {
            let parsed = Cli::try_parse_from(["decruft", "check", "--effort", arg]).unwrap();
            match parsed.command {
                Commands::Check { effort, .. } => {
                    assert_eq!(effort.map(ScanEffort::from), Some(expected));
                }
                _ => panic!("expected Check command"),
            }
        }
    }

    #[test]
    fn map_flag_is_rejected() {
        assert!(Cli::try_parse_from(["decruft", "check", "--map"]).is_err());
        assert!(Cli::try_parse_from(["decruft", "scan", "--map"]).is_err());
    }
}
