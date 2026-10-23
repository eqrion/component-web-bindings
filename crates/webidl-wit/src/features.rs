//! Gates for the component-model extensions the output may use. With all of
//! them off, the output is valid WIT today.

use std::str::FromStr;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Features {
    /// Resource subtyping (unposted). Without it, inherited members are copied
    /// into each resource and there are no upcasts.
    pub subtyping: bool,
    /// `union` (component-model #724). Without it, only unions that collapse
    /// to a single case are emitted.
    pub unions: bool,
    /// `[overload]` names (component-model #742). Without them, overloads get
    /// distinct labels with the operation as their external-id, and only the
    /// first constructor is kept.
    pub overloads: bool,
    /// The `wasm:js/callback` builtin (revised component-model #743). Without
    /// it, members that use callback types are dropped.
    pub callbacks: bool,
    /// Promises emulated with a `promise` resource whose `then` takes
    /// callbacks, until `future<T>` lands in the JS-API. Needs `callbacks`
    /// and `unions` (rejection reasons are `any`). Without it, members that
    /// use promises are dropped.
    pub promises: bool,
}

impl Features {
    pub const ALL: Features = Features {
        subtyping: true,
        unions: true,
        overloads: true,
        callbacks: true,
        promises: true,
    };
    pub const NONE: Features = Features {
        subtyping: false,
        unions: false,
        overloads: false,
        callbacks: false,
        promises: false,
    };
}

impl Default for Features {
    fn default() -> Self {
        Features::ALL
    }
}

impl FromStr for Features {
    type Err = String;

    /// Parses `all`, `none`, or a comma-separated list of feature names.
    fn from_str(s: &str) -> Result<Self, String> {
        match s {
            "all" => return Ok(Features::ALL),
            "none" => return Ok(Features::NONE),
            _ => {}
        }
        let mut features = Features::NONE;
        for name in s.split(',').map(str::trim) {
            match name {
                "subtyping" => features.subtyping = true,
                "unions" => features.unions = true,
                "overloads" => features.overloads = true,
                "callbacks" => features.callbacks = true,
                "promises" => features.promises = true,
                _ => return Err(format!("unknown feature `{name}`")),
            }
        }
        if features.promises && !(features.callbacks && features.unions) {
            return Err("`promises` needs `callbacks` and `unions`".into());
        }
        Ok(features)
    }
}
