// SPDX-License-Identifier: MIT OR Apache-2.0
//! An independent Rust implementation of a DataWeave-compatible expression language.
//!
//! `rustweave_core` parses and evaluates DataWeave expressions and returns text in the requested
//! output format. It is the engine behind the `rustweave` command-line crate. The evaluator is
//! eager and supports exact decimal arithmetic, structured inputs and outputs, arrays, objects,
//! lambdas, `do` blocks, `match` expressions, regex literals, ranges, and a standard library.
//!
//! # Quick start
//!
//! [`run`] is the one-shot API. Inputs are named JSON texts and the default output is JSON:
//!
//! ```
//! let output = rustweave_core::run(
//!     "feed.devices map { code: $.code, reading: $.reading }",
//!     &[("feed", r#"{"devices":[{"code":"d1","reading":21.5},{"code":"d2","reading":18}]}"#)],
//! )?;
//! assert!(output.contains("\"reading\": 21.5"));
//! # Ok::<(), rustweave_core::DwError>(())
//! ```
//!
//! Arithmetic is exact decimal arithmetic, and division keeps 34 significant digits:
//!
//! ```
//! let output = rustweave_core::run("[0.1 + 0.2, 1 / 3]", &[])?;
//! assert!(output.starts_with("[\n  0.3,\n  0.3333"));
//! # Ok::<(), rustweave_core::DwError>(())
//! ```
//!
//! # Collections and the standard library
//!
//! The language supports `map`, `filter`, `reduce`, `groupBy`, `orderBy`, joins, object
//! transforms, string and regex helpers, numeric helpers, and the `dw::Core`, `dw::core::Arrays`,
//! `dw::core::Strings`, `dw::core::Objects`, and `dw::core::Numbers` modules.
//!
//! ```
//! let output = rustweave_core::run(
//!     r#"%dw 2.0
//! import * from dw::core::Arrays
//! output application/json
//! ---
//! {
//!   total: feed.devices sumBy $.reading,
//!   active: feed.devices filter $.active map $.code,
//!   byZone: feed.devices groupBy $.zone
//! }"#,
//!     &[("feed", r#"{"devices":[
//!         {"code":"d1","zone":"north","reading":21.5,"active":true},
//!         {"code":"d2","zone":"south","reading":18,"active":false},
//!         {"code":"d3","zone":"north","reading":9.75,"active":true}
//!     ]}"#)],
//! )?;
//! println!("{output}");
//! # Ok::<(), rustweave_core::DwError>(())
//! ```
//!
//! # Expressions, `do`, and `match`
//!
//! The engine supports `if`/`else`, `default`, `as`, `is`, lambdas, `$`/`$$`, safe selectors,
//! ranges, string interpolation, array cons, dynamic keys, trailing commas, `do` blocks, and
//! `match`/`case` with literal, empty-array, `[head ~ tail]`, and `else` arms.
//!
//! ```
//! let output = rustweave_core::run(
//!     r#"do {
//!          var state = "shipped"
//!          ---
//!          { label: state match { case "shipped" -> "Shipped" else -> "Unknown" } }
//!        }"#,
//!     &[],
//! )?;
//! assert_eq!(output, "{\n  \"label\": \"Shipped\"\n}");
//! # Ok::<(), rustweave_core::DwError>(())
//! ```
//!
//! # Reusable interpreter and values
//!
//! [`Interp`] keeps variables between evaluations, and [`Value`], [`Number`], and [`json`] are
//! available for embedding:
//!
//! ```
//! use rustweave_core::{Interp, Number, Value};
//!
//! let interp = Interp::new().with_variable("x", Value::Number(Number::from_i64(41)));
//! assert_eq!(interp.run("x + 1", &[])?, "42");
//! # Ok::<(), rustweave_core::DwError>(())
//! ```
//!
//! ```
//! let value = rustweave_core::json::parse(r#"{"a":[1,2]}"#)?;
//! assert_eq!(
//!     rustweave_core::json::write(&value),
//!     "{\n  \"a\": [\n    1,\n    2\n  ]\n}"
//! );
//! # Ok::<(), rustweave_core::DwError>(())
//! ```
//!
//! Errors are returned as [`DwError`], not panics:
//!
//! ```
//! assert!(rustweave_core::run("notAFunction(1)", &[]).is_err());
//! ```
//!
//! # Supported function index
//!
//! [`functions::Function`] describes one supported function with its exact DataWeave name,
//! namespace, and a short description. The complete list is [`functions::Function::ALL`].
//!
//! ```
//! use rustweave_core::functions::Function;
//!
//! let core_names: Vec<_> = Function::ALL
//!     .iter()
//!     .filter(|function| function.namespace == "dw::Core")
//!     .map(|function| function.name)
//!     .collect();
//! assert!(core_names.contains(&"map"));
//! assert_eq!(Function::CORE_MAP.namespace, "dw::Core");
//! ```
//!
//! # What is supported
//!
//! - DataWeave expressions with `%dw 2.0` headers, imports with aliases, `var`, `fun`, overloads,
//!   and leading or trailing parameter defaults.
//! - User-defined `type` aliases over built-in, object, array, union, intersection, nested, and
//!   forward-referenced types, with generic parameters, `as` coercion, and structural `is` checks.
//! - `ns` prefix declarations in headers and `do` blocks, `prefix#name` keys, and XML namespace
//!   declarations. `do` blocks may declare `var`, `fun`, `type`, and `ns` names. Object element
//!   keys may carry XML attributes with `key @(...)` or a wholesale object, ignored by JSON.
//! - Descendant multi-value `..*key`, recursive `mask`, `update { case ... }` rules, and named-zone
//!   `DateTime >>` shifts with canonical title-case month names for formatted dates. Named
//!   time-zone IDs use fixed standard offsets and do not apply daylight-saving rules.
//! - JSON, CSV, XML, YAML, URL-encoded forms, Java properties, NDJSON, text, and binary input and
//!   output, plus output format IDs and writers.
//! - Metadata assignment with `<~` and reusable `@Metadata` annotation definitions, including XML
//!   CDATA output.
//! - Backtick strings with interpolation, nested generics with `<:` bounds, and
//!   `evaluateCompatibilityFlag`.
//! - Exact decimal numbers, arrays, objects, lambdas, `do`, `match`, `using`, object spread, value
//!   metadata, declared types, namespaces, regex literals and ranges.
//! - The `dw::Core`, `dw::core::Arrays`, `dw::core::Strings`, `dw::core::Objects`,
//!   `dw::core::Numbers`, `dw::core::Dates`, `dw::core::Periods`, `dw::core::Binaries`,
//!   `dw::core::URL`, and `dw::core::Types` function surface.
//! - The `dw::util::Tree`, `dw::util::Coercions`, `dw::util::Values`, `dw::util::Math`,
//!   `dw::util::Diff`, and `dw::util::Timer` utilities.
//! - The `dw::Crypto` digest and HMAC helpers.
//! - The `dw::Runtime` error helpers `fail`, `failIf`, `try`, `orElse`, and `orElseTry`.
//! - Date, time, period, time-zone, type, and binary values.
//! - A reusable [`Interp`] and direct [`Value`]/[`json`] access.
//!
//! # What is not supported yet
//!
//! - Multipart and the large binary formats; supported data formats are JSON, CSV, XML, YAML,
//!   URL-encoded forms, Java properties, NDJSON, text, and binary.
//! - The rest of `dw::Runtime` (`eval`, `run`, `wait`, `prop`, and related helpers), plus typed
//!   `using` declarations.
//! - Lazy or streaming evaluation. This engine evaluates eagerly.
//! - The exact text of error messages is not part of the public contract, and regex behaviour
//!   follows Rust's `regex` crate rather than `java.util.regex`.
//!
//! # Command line
//!
//! The [`rustweave`](https://crates.io/crates/rustweave) crate provides the `rustweave` binary:
//!
//! ```text
//! rustweave [run] [-i name=file.json]... (-f script.dwl | "<script>")
//! ```
//!
//! # Trademarks
//!
//! DataWeave, MuleSoft, Anypoint, and Salesforce are trademarks or registered trademarks of
//! Salesforce, Inc. or its affiliates. `rustweave` is an independent project and is not
//! affiliated with, sponsored by, endorsed by, or approved by Salesforce or MuleSoft. The names
//! are used only to describe compatibility. See the repository `TRADEMARKS.md`.
//!
//! # License
//!
//! Licensed under either of the Apache License, Version 2.0 or the MIT license, at your option.

#![deny(dead_code)]

pub mod functions;
pub mod json;

mod ast;
mod crypto;
mod error;
mod eval;
mod formats;
mod lexer;
mod number;
mod parser;
mod runtime;
mod stdlib;
#[allow(dead_code)]
mod temporal;
#[allow(dead_code)]
mod types;
pub mod value;

use std::rc::Rc;

pub use error::DwError;
pub use number::Number;
pub use value::Value;

use parser::HeaderItem;
use runtime::{Closure, Env, RValue};

/// A value together with the script's output declaration.
type EvaluatedScript = (
    Value,
    Option<String>,
    Option<String>,
    Option<Value>,
    Vec<(String, String)>,
);

/// A reusable interpreter that keeps variables between evaluations.
///
/// Use [`Interp::with_variable`] to seed values, then call [`Interp::eval`]
/// for a [`Value`] or [`Interp::run`] for JSON text.
#[derive(Clone, Default)]
pub struct Interp {
    globals: Env,
}

impl Interp {
    /// Creates an interpreter with no predefined variables.
    pub fn new() -> Self {
        Interp::default()
    }

    /// Returns a new interpreter with `value` bound to `name`.
    pub fn with_variable(mut self, name: &str, value: Value) -> Self {
        self.globals = self.globals.extend(name, RValue::Val(value));
        self
    }

    /// Parses and evaluates `script`, returning the resulting [`Value`].
    ///
    /// Each input is a name and a JSON text; the name becomes a variable in
    /// the script.
    ///
    /// # Errors
    ///
    /// Returns [`DwError`] for invalid JSON, syntax errors, or evaluation
    /// errors such as unresolved names or bad operand types.
    pub fn eval(&self, script: &str, inputs: &[(&str, &str)]) -> Result<Value, DwError> {
        self.eval_parsed(script, inputs)
            .map(|(value, _, _, _, _)| value)
    }

    fn eval_parsed(
        &self,
        script: &str,
        inputs: &[(&str, &str)],
    ) -> Result<EvaluatedScript, DwError> {
        let parsed = parser::parse_script(script)?;
        let mut env = self.globals.clone();
        let mut modules: Vec<&str> = parsed.imports.iter().map(String::as_str).collect();
        modules.sort_by_key(|module| usize::from(*module != "dw::extra::Common"));
        for module in modules {
            for (local, builtin) in stdlib::module_aliases(module) {
                env = env.extend(*local, RValue::Builtin(builtin));
            }
        }
        for (alias, original) in &parsed.import_aliases {
            let builtin = stdlib::builtin_name(original)
                .ok_or_else(|| DwError::new(format!("unknown import '{original}'")))?;
            env = env.extend(alias.clone(), RValue::Builtin(builtin));
        }
        for (name, text) in inputs {
            let value = json::parse(text)
                .map_err(|error| DwError::new(format!("input '{name}': {error}")))?;
            env = env.extend(*name, RValue::Val(value));
        }
        let mut type_names = std::collections::HashSet::new();
        for item in &parsed.items {
            match item {
                HeaderItem::Var(name, expr) => {
                    let value = eval::eval(expr, &env)?;
                    env = env.extend(name.clone(), value);
                }
                HeaderItem::Type(name, params, text) => {
                    if !type_names.insert(name.clone()) {
                        return Err(DwError::new(format!("duplicate type '{name}'")));
                    }
                    let value = types::parse_declaration(name, params.clone(), text)?;
                    env = env.extend(name.clone(), RValue::Val(Value::Type(Box::new(value))));
                }
                HeaderItem::Annotation(name, key) => {
                    env = env.extend(name.clone(), RValue::Annotation(key.clone()));
                }
                HeaderItem::Fun(def) => {
                    let closure = Rc::new(Closure {
                        params: def.params.clone(),
                        type_params: def.type_params.clone(),
                        body: def.body.clone(),
                        env: env.clone(),
                    });
                    let value = match env.lookup(&def.name) {
                        Some(RValue::Func(existing)) => RValue::Overloads(vec![existing, closure]),
                        Some(RValue::Overloads(mut overloads)) => {
                            overloads.push(closure);
                            RValue::Overloads(overloads)
                        }
                        _ => RValue::Func(closure),
                    };
                    env = env.extend(def.name.clone(), value);
                }
            }
        }
        let value = eval::eval(&parsed.body, &env)?;
        let value = eval::as_value(value)?;
        Ok((
            value,
            parsed.output,
            parsed.output_writer,
            parsed.output_options,
            parsed.namespaces,
        ))
    }

    /// Evaluates `script` and returns text in the declared output format.
    ///
    /// The default output format is JSON.
    ///
    /// # Errors
    ///
    /// Returns [`DwError`] under the same conditions as [`Interp::eval`].
    pub fn run(&self, script: &str, inputs: &[(&str, &str)]) -> Result<String, DwError> {
        let (value, output, writer, options, namespaces) = self.eval_parsed(script, inputs)?;
        let content_type = match writer.as_deref() {
            Some(writer) => crate::formats::resolve_writer(writer)?,
            None => crate::formats::resolve_format(output.as_deref().unwrap_or("json")),
        };
        stdlib::write_output(&value, &content_type, options.as_ref(), &namespaces)
    }
}

/// Evaluates a script with optional JSON inputs and returns text in the declared output format.
///
/// This is a convenience wrapper around [`Interp::run`].
///
/// # Errors
///
/// Returns [`DwError`] for invalid JSON, syntax errors, or evaluation errors.
pub fn run(script: &str, inputs: &[(&str, &str)]) -> Result<String, DwError> {
    Interp::new().run(script, inputs)
}
