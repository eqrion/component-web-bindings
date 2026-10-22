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

pub struct Output {
    pub package: Option<wit::Package>,
    pub diagnostics: Diagnostics,
}

/// Generates the `wasm:js` package for the `[Global]` interface `global`.
pub fn generate(sources: &[Source], global: &str, features: Features) -> Output {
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
    let package = lower::lower(&defs, global, features, &mut diagnostics);
    Output {
        package,
        diagnostics,
    }
}
