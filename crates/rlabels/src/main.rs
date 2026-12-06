//! rlabels: a label designer for Brother P-touch printers. Without a subcommand it opens the
//! designer; `rlabels print` prints a design (with merge data) from the command line.

mod cli;
mod gui;

use clap::Parser;

fn main() {
    let args = cli::Cli::parse();
    match args.command {
        Some(command) => std::process::exit(cli::run(command)),
        None => {
            if let Err(e) = gui::run(args.file) {
                eprintln!("rlabels: {e}");
                std::process::exit(1);
            }
        }
    }
}
