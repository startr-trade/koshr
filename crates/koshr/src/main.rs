//! koshr: a git-compatible, self-hostable code store with signed, verified history.

mod config;
mod git;
mod verify_cmd;

use std::process::ExitCode;

use clap::{CommandFactory, Parser, Subcommand};

#[derive(Parser)]
#[command(
    name = "koshr",
    version,
    about = "koshr: a git-compatible, self-hostable code store with signed, verified history"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Verify that pushed commits and tags are signed by keys bound to identities in Sigillr.
    Verify {
        /// Run as git's pre-receive hook: read `<old> <new> <ref>` lines on stdin.
        #[arg(long)]
        pre_receive: bool,
        #[command(flatten)]
        sigillr: config::SigillrFlags,
    },
}

fn main() -> ExitCode {
    match Cli::parse().command {
        None => {
            // Bare `koshr` prints the usage and exits 0.
            let _ = Cli::command().print_help();
            ExitCode::SUCCESS
        }
        Some(Command::Verify {
            pre_receive,
            sigillr,
        }) => {
            if !pre_receive {
                let mut cmd = Cli::command();
                let usage = cmd
                    .find_subcommand_mut("verify")
                    .map(|c| c.render_usage().to_string())
                    .unwrap_or_default();
                eprintln!("{usage}");
                return ExitCode::from(2);
            }
            ExitCode::from(run_pre_receive(&sigillr) as u8)
        }
    }
}

/// A configuration fault refuses the push, so a misconfigured hook never lets objects through.
fn run_pre_receive(flags: &config::SigillrFlags) -> i32 {
    let git = git::Git::new(".");
    let verifier = match config::instance(flags, &git).and_then(|i| config::resolver(&i)) {
        Ok(resolver) => koshr_verify::Verifier::new(resolver),
        Err(e) => {
            eprintln!("koshr: {e}");
            return 1;
        }
    };
    let stdin = std::io::stdin();
    let mut input = stdin.lock();
    let mut err = std::io::stderr();
    verify_cmd::pre_receive(&git, &verifier, &mut input, &mut err)
}
