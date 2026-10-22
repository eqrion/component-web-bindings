use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use clap::Parser;

use webidl_wit::Options;
use webidl_wit::features::Features;
use webidl_wit::parse::Source;

/// Generate WIT for the web platform from WebIDL.
#[derive(Parser)]
struct Args {
    /// WebIDL files, or directories of `.idl`/`.webidl` files.
    #[arg(required = true)]
    inputs: Vec<PathBuf>,
    /// The `[Global]` interface to target.
    #[arg(long, default_value = "Window")]
    global: String,
    /// Where to write the WIT. Defaults to stdout.
    #[arg(short, long)]
    output: Option<PathBuf>,
    /// Print every diagnostic, not just the summary.
    #[arg(short, long)]
    verbose: bool,
    /// Extensions to use: `all`, `none` (valid WIT today), or a
    /// comma-separated list like `subtyping`.
    #[arg(long, default_value = "all")]
    features: Features,
    /// The most trailing arguments a variadic operation is unrolled to.
    #[arg(long, default_value_t = Options::default().max_variadic)]
    max_variadic: usize,
}

fn main() -> Result<()> {
    let args = Args::parse();
    let mut paths = Vec::new();
    for input in &args.inputs {
        if input.is_dir() {
            for entry in
                std::fs::read_dir(input).with_context(|| format!("reading {}", input.display()))?
            {
                let path = entry?.path();
                if path
                    .extension()
                    .is_some_and(|e| e == "idl" || e == "webidl")
                {
                    paths.push(path);
                }
            }
        } else {
            paths.push(input.clone());
        }
    }
    paths.sort();
    let sources = paths
        .iter()
        .map(|p| {
            let text =
                std::fs::read_to_string(p).with_context(|| format!("reading {}", p.display()))?;
            Ok(Source {
                name: p.display().to_string(),
                text,
            })
        })
        .collect::<Result<Vec<_>>>()?;

    let options = Options {
        features: args.features,
        max_variadic: args.max_variadic,
    };
    let output = webidl_wit::generate(&sources, &args.global, options);
    let diags = &output.diagnostics;
    for d in diags.iter() {
        if args.verbose || d.severity == webidl_wit::diag::Severity::Error {
            eprintln!("{d}");
        }
    }
    for ((severity, kind), count) in diags.summary() {
        eprintln!("{count:6} {severity:?} {kind}");
    }
    let Some(package) = output.package else {
        bail!("generation failed")
    };
    match &args.output {
        Some(path) => std::fs::write(path, package.to_string())
            .with_context(|| format!("writing {}", path.display()))?,
        None => print!("{package}"),
    }
    if diags.has_errors() {
        bail!("generation had errors");
    }
    Ok(())
}
