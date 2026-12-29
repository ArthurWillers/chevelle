use clap::Parser;

use chevelle::cli::Cli;

#[tokio::main]
async fn main() {
    let cli = Cli::parse();
    if let Some(cmd) = cli.command {
        if let Err(err) = chevelle::commands::run_command(cmd).await {
            eprintln!("Chevelle error: {err}");
            std::process::exit(1);
        }
        return;
    }

    if let Err(err) = chevelle::ui::run_tui(cli).await {
        eprintln!("Chevelle error: {err}");
        std::process::exit(1);
    }
}
