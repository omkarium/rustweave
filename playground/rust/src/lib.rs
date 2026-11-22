// SPDX-License-Identifier: MIT OR Apache-2.0
//! WebAssembly bindings for the Rustweave Playground.
//!
//! The browser calls [`evaluate`] with the script text, the JSON input text,
//! and the variable name to bind the input to. The returned [`RunResult`]
//! always carries either the rendered output or an error description, so the
//! JavaScript side never needs to handle Rust exceptions.

use wasm_bindgen::prelude::*;

/// The outcome of one playground evaluation.
#[wasm_bindgen]
pub struct RunResult {
    ok: bool,
    output: String,
    error: String,
    kind: String,
}

#[wasm_bindgen]
impl RunResult {
    /// Whether the script evaluated successfully.
    #[wasm_bindgen(getter)]
    pub fn ok(&self) -> bool {
        self.ok
    }

    /// The rendered output text when [`RunResult::ok`] is `true`.
    #[wasm_bindgen(getter)]
    pub fn output(&self) -> String {
        self.output.clone()
    }

    /// The human-readable error message when [`RunResult::ok`] is `false`.
    #[wasm_bindgen(getter)]
    pub fn error(&self) -> String {
        self.error.clone()
    }

    /// A short error class such as `RuntimeException` or `DivisionByZeroException`.
    #[wasm_bindgen(getter)]
    pub fn kind(&self) -> String {
        self.kind.clone()
    }
}

impl RunResult {
    fn success(output: String) -> Self {
        RunResult {
            ok: true,
            output,
            error: String::new(),
            kind: String::new(),
        }
    }

    fn failure(kind: impl Into<String>, error: impl Into<String>) -> Self {
        RunResult {
            ok: false,
            output: String::new(),
            error: error.into(),
            kind: kind.into(),
        }
    }
}

/// Evaluates a script against an optional JSON input.
///
/// The input text is bound to `input_name` when both are non-empty. An empty
/// input means the script runs without any named input. When `input_name` is
/// empty but input text is present, the input is bound to `payload`.
#[wasm_bindgen]
pub fn evaluate(script: &str, input: &str, input_name: &str) -> RunResult {
    let input = input.trim();
    if input.is_empty() {
        return match rustweave_core::run(script, &[]) {
            Ok(output) => RunResult::success(output),
            Err(error) => RunResult::failure(error.kind, error.message),
        };
    }

    let name = match input_name.trim() {
        "" => "payload",
        name => name,
    };
    let inputs = [(name, input)];
    match rustweave_core::run(script, &inputs) {
        Ok(output) => RunResult::success(output),
        Err(error) => RunResult::failure(error.kind, error.message),
    }
}

/// The playground binding version.
#[wasm_bindgen]
pub fn version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluates_without_input() {
        let result = evaluate("1 + 1", "", "");
        assert!(result.ok());
        assert_eq!(result.output(), "2");
    }

    #[test]
    fn binds_input_to_payload_by_default() {
        let result = evaluate("payload.answer + 1", r#"{"answer": 41}"#, "");
        assert!(result.ok());
        assert_eq!(result.output(), "42");
    }

    #[test]
    fn binds_input_to_a_named_variable() {
        let result = evaluate("feed.items[0]", r#"{"items":["first"]}"#, "feed");
        assert!(result.ok());
        assert_eq!(result.output(), "\"first\"");
    }

    #[test]
    fn reports_script_errors() {
        let result = evaluate("notAFunction(1)", "", "");
        assert!(!result.ok());
        assert!(!result.error().is_empty());
        assert_eq!(result.kind(), "RuntimeException");
    }

    #[test]
    fn reports_invalid_input() {
        let result = evaluate("payload", "{", "payload");
        assert!(!result.ok());
        assert!(result.error().contains("input 'payload'"));
    }
}
