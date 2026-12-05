//! `acdc-spec-site stage --repo <DIR> --mrs <FILE> --out <DIR> [--today <YYYY-MM-DD>]`
//!
//! `build.sh` runs these around the `acdc convert` call of each page.
use std::{path::PathBuf, process::ExitCode};

use acdc_spec_site::{
    Annotation, GitClone, PageKind, annotation_line, collect, panic_line, single_line, stage,
};
use chrono::{NaiveDate, Utc};
use clap::{Parser, Subcommand};

/// Stages the decision-record site for the upstream spec; `build.sh` renders it with `acdc`.
#[derive(Parser)]
#[command(version, about)]
struct Args {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Writes the page sources and `pages.json` for `acdc convert`.
    Stage(StageArgs),
    /// Prints the attribute names a page kind carries, one per line; `build.sh` validates against it.
    #[command(hide = true)]
    AttributeNames(AttributeNamesArgs),
}

#[derive(clap::Args)]
struct AttributeNamesArgs {
    /// `in-review`, `accepted`, `outline`, `document` or `index`.
    #[arg(value_parser = parse_kind)]
    kind: PageKind,
}

#[derive(clap::Args)]
struct StageArgs {
    /// A local clone of the upstream repository.
    #[arg(long)]
    repo: PathBuf,
    /// The saved GitLab merge request list (JSON).
    #[arg(long)]
    mrs: PathBuf,
    /// Directory to stage the sources into.
    #[arg(long)]
    out: PathBuf,
    /// The date to compute review windows against (default: today, UTC).
    #[arg(long)]
    today: Option<NaiveDate>,
}

fn parse_kind(text: &str) -> Result<PageKind, String> {
    serde_json::from_value(serde_json::Value::String(text.to_string()))
        .map_err(|_| format!("unknown page kind `{text}`"))
}

fn print_annotations(annotations: &[Annotation], github: bool) {
    for annotation in annotations {
        println!("{}", annotation_line(annotation, github));
    }
}

/// Stages the sources; `Ok` even when some SDRs were skipped.
fn run_stage(args: &StageArgs, github: bool) -> Result<(), acdc_spec_site::Error> {
    let today = args.today.unwrap_or_else(|| Utc::now().date_naive());
    let clone = GitClone::open(&args.repo, &args.mrs)?;
    let collected = collect(&clone, today)?;
    stage(&collected, &args.out, today)?;
    print_annotations(&collected.annotations, github);
    eprintln!(
        "acdc-spec-site: staged {} SDRs with {} annotations",
        collected.sdrs.len(),
        collected.annotations.len()
    );
    Ok(())
}

fn main() -> ExitCode {
    // A panic message can quote merge request text: print it on one escaped line of our own,
    // never as the multi-line default that could start a workflow command.
    std::panic::set_hook(Box::new(|info| {
        eprintln!("{}", panic_line(info.payload(), info.location()));
    }));
    let args = Args::parse();
    let github = std::env::var("GITHUB_ACTIONS").is_ok_and(|v| v == "true");
    let result = match &args.command {
        Command::Stage(stage_args) => run_stage(stage_args, github),
        Command::AttributeNames(names_args) => {
            for name in names_args.kind.attribute_names() {
                println!("{name}");
            }
            Ok(())
        }
    };
    // Every line starts with our own prefix; an error can quote merge request text, so it goes
    // through `single_line` and can't start a workflow command of its own.
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("acdc-spec-site: error: {}", single_line(&err.to_string()));
            ExitCode::FAILURE
        }
    }
}
