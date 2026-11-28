//! koshr: a git-compatible, self-hostable code store with signed, verified history.

mod config;
mod git;
mod merge_cmd;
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
        #[arg(long, conflicts_with_all = ["range", "refname", "policy_ref"])]
        pre_receive: bool,
        /// Verify each commit of this range (anything `git rev-list` takes, normally `A..B`).
        range: Option<String>,
        /// The branch the commits are going to, as a full ref name (`refs/heads/main`).
        #[arg(long = "ref", value_name = "full ref name")]
        refname: Option<String>,
        /// Where the signers policy is read from (default: `A` of an `A..B` range).
        #[arg(long, value_name = "rev")]
        policy_ref: Option<String>,
        #[command(flatten)]
        sigillr: config::SigillrFlags,
    },
    /// Merge a pull or merge request so every commit stays signed by a key bound in Sigillr.
    Merge {
        /// A branch on the remote, or a pull or merge request number.
        source: String,
        /// The target branch (default: the remote's default branch).
        #[arg(long, value_name = "branch")]
        into: Option<String>,
        /// The remote to merge on.
        #[arg(long, value_name = "name", default_value = "origin")]
        remote: String,
        /// The request's branch on the remote, when <source> is a number.
        #[arg(long, value_name = "branch")]
        head: Option<String>,
        /// Do everything except the pushes.
        #[arg(long)]
        dry_run: bool,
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
            range,
            refname,
            policy_ref,
            sigillr,
        }) => {
            if let Some(range) = range {
                let args = verify_cmd::RangeArgs {
                    range,
                    refname,
                    policy_ref,
                };
                return ExitCode::from(run_range(&sigillr, &args) as u8);
            }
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
        Some(Command::Merge {
            source,
            into,
            remote,
            head,
            dry_run,
            sigillr,
        }) => {
            let args = merge_cmd::MergeArgs {
                source,
                into,
                remote,
                head,
                dry_run,
            };
            ExitCode::from(run_merge(&sigillr, &args) as u8)
        }
    }
}

/// A missing or unreadable Sigillr configuration is a configuration fault (exit 2).
fn run_merge(flags: &config::SigillrFlags, args: &merge_cmd::MergeArgs) -> i32 {
    let git = git::Git::new(".");
    let verifier = match config::instance(flags, &git).and_then(|i| config::resolver(&i)) {
        Ok(resolver) => koshr_verify::Verifier::new(resolver),
        Err(e) => {
            eprintln!("koshr: {e}");
            return 2;
        }
    };
    merge_cmd::merge(&git, &verifier, args, &mut std::io::stderr())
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

/// A configuration fault exits 2, as a usage fault does.
fn run_range(flags: &config::SigillrFlags, args: &verify_cmd::RangeArgs) -> i32 {
    let git = git::Git::new(".");
    let verifier = match config::instance(flags, &git).and_then(|i| config::resolver(&i)) {
        Ok(resolver) => koshr_verify::Verifier::new(resolver),
        Err(e) => {
            eprintln!("koshr: {e}");
            return 2;
        }
    };
    let mut out = std::io::stdout();
    let mut err = std::io::stderr();
    verify_cmd::range(&git, &verifier, args, &mut out, &mut err)
}
