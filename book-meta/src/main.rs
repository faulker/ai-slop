//! book-meta binary entry point: parses CLI args and dispatches to subcommands.

use clap::Parser;

fn main() {
    let cli = book_meta::cli::Cli::parse();
    if let Err(e) = book_meta::cli::run(cli) {
        eprintln!("error: {e:#}");
        std::process::exit(1);
    }
}
