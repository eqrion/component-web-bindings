pub mod diag;
pub mod features;
pub mod idl;
pub mod lower;
pub mod names;
pub mod parse;
pub mod wit;

use diag::Diagnostics;
use features::Features;
use parse::Source;

#[derive(Clone, Copy, Debug)]
pub struct Options {
    pub features: Features,
    /// Variadic operations are unrolled to overloads with 0 to this many
    /// trailing arguments.
    pub max_variadic: usize,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            features: Features::ALL,
            max_variadic: 4,
        }
    }
}

pub struct Output {
    pub package: Option<wit::Package>,
    pub diagnostics: Diagnostics,
}

/// Generates the `wasm:js` package for the `[Global]` interface `global`.
pub fn generate(sources: &[Source], global: &str, options: Options) -> Output {
    let mut diagnostics = Diagnostics::default();
    let prelude = Source {
        name: "prelude.webidl".into(),
        text: include_str!("prelude.webidl").into(),
    };
    let all: Vec<&Source> = std::iter::once(&prelude).chain(sources).collect();
    let mut defs = parse::parse(&all, &mut diagnostics);
    // `DOMException.prototype` inherits from `Error.prototype`.
    if let Some(e) = defs.interfaces.get_mut("DOMException") {
        e.parent.get_or_insert_with(|| "Error".into());
    }
    let package = lower::lower(&defs, global, options, &mut diagnostics);
    Output {
        package,
        diagnostics,
    }
}
