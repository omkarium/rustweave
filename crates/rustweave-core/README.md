# rustweave-core

`rustweave-core` is the expression engine behind [rustweave](https://github.com/omkarium/rustweave).
It parses and evaluates a DataWeave-compatible expression language and returns JSON. The evaluator
is eager and supports exact decimal arithmetic, arrays, objects, lambdas, `do` blocks, `match`
expressions, regex literals, ranges, and a JSON-oriented standard library.

## Installation

```bash
cargo add rustweave-core
```

Or add it directly:

```toml
[dependencies]
rustweave-core = "0.3"
```

## Quick start

```rust
fn main() -> Result<(), rustweave_core::DwError> {
    let output = rustweave_core::run(
        "feed.devices map { code: $.code, reading: $.reading }",
        &[(
            "feed",
            r#"{"devices":[{"code":"d1","reading":21.5},{"code":"d2","reading":18}]}"#,
        )],
    )?;
    println!("{output}");
    Ok(())
}
```

```json
[
  {
    "code": "d1",
    "reading": 21.5
  },
  {
    "code": "d2",
    "reading": 18
  }
]
```

Inputs are named JSON texts. Each name becomes a variable in the script. The default output is
pretty-printed JSON; the `output` header can select CSV, XML, or YAML.

Arithmetic is exact decimal arithmetic, and division keeps 34 significant digits:

```rust
let output = rustweave_core::run("[0.1 + 0.2, 1 / 3]", &[]).unwrap();
assert!(output.starts_with("[\n  0.3,\n  0.3333"));
```

## Collections and the standard library

The language supports `map`, `filter`, `reduce`, `groupBy`, `orderBy`, joins, object transforms,
string and regex helpers, numeric helpers, and the `dw::Core`, `dw::core::Arrays`,
`dw::core::Strings`, `dw::core::Objects`, and `dw::core::Numbers` modules.

```rust
let output = rustweave_core::run(
    r#"%dw 2.0
import * from dw::core::Arrays
output application/json
---
{
  total: feed.devices sumBy $.reading,
  active: feed.devices filter $.active map $.code,
  byZone: feed.devices groupBy $.zone
}"#,
    &[(
        "feed",
        r#"{"devices":[
            {"code":"d1","zone":"north","reading":21.5,"active":true},
            {"code":"d2","zone":"south","reading":18,"active":false},
            {"code":"d3","zone":"north","reading":9.75,"active":true}
        ]}"#,
    )],
)
.unwrap();
println!("{output}");
```

```json
{
  "total": 49.25,
  "active": [
    "d1",
    "d3"
  ],
  "byZone": {
    "north": [
      {
        "code": "d1",
        "zone": "north",
        "reading": 21.5,
        "active": true
      },
      {
        "code": "d3",
        "zone": "north",
        "reading": 9.75,
        "active": true
      }
    ],
    "south": [
      {
        "code": "d2",
        "zone": "south",
        "reading": 18,
        "active": false
      }
    ]
  }
}
```

## Expressions, `do`, and `match`

The engine supports `if`/`else`, `default`, `as`, `is`, lambdas, `$`/`$$`, safe selectors,
multi-value, descendant, descendant multi-value, key-value, attribute, and filter selectors,
postfix `!` assertions,
ranges, string interpolation, array cons, dynamic keys, trailing commas, `do` blocks, and
`match`/`case` with type, named-literal, guard, regex-capture, array, object, and `else` arms.
Reserved words cannot be unquoted object keys or variable names, so a key such as `type` must be
written as `"type"`.

```rust
let output = rustweave_core::run(
    r#"do {
         var state = "shipped"
         ---
         { label: state match { case "shipped" -> "Shipped" else -> "Unknown" } }
       }"#,
    &[],
)
.unwrap();
assert_eq!(output, "{\n  \"label\": \"Shipped\"\n}");
```

## Reusable interpreter and values

`Interp` keeps variables between evaluations, and `Value`, `Number`, and `json` are available for
embedding:

```rust
use rustweave_core::{Interp, Number, Value};

let interp = Interp::new().with_variable("x", Value::Number(Number::from_i64(41)));
assert_eq!(interp.run("x + 1", &[]).unwrap(), "42");
```

```rust
let value = rustweave_core::json::parse(r#"{"a":[1,2]}"#).unwrap();
assert_eq!(
    rustweave_core::json::write(&value),
    "{\n  \"a\": [\n    1,\n    2\n  ]\n}"
);
```

Errors are returned as `DwError`, not panics:

```rust
assert!(rustweave_core::run("notAFunction(1)", &[]).is_err());
```

## What is supported

- DataWeave expressions with `%dw 2.0` headers, imports, `var`, `fun`, overloads and defaults.
- User-defined `type` aliases over built-in, object, array, union, intersection, nested, and
  forward-referenced types, with generic parameters, `as` coercion, and structural `is` checks.
- `ns` prefix declarations in headers and `do` blocks, `prefix#name` keys, and XML namespace
  declarations, including element attributes written with `key @(...)` or a wholesale object.
- Recursive `mask` updates, `update { case ... }` rules, named-zone `DateTime >>` shifts, and
  canonical title-case month names for formatted dates. Named time-zone IDs use fixed standard
  offsets and do not apply daylight-saving rules.
- JSON, CSV, XML, YAML, text, and binary input and output, with reader and writer options.
- Output format IDs `json`, `csv`, `xml`, `dw`, and `text`, plus `output ... with writer`.
- Exact decimal numbers, arrays, objects, lambdas, `do`, `match`, `using`, object spread, value
  metadata, declared types, namespace prefixes, regex literals, selectors, prepend, coercing
  equality, and ranges.
- The `dw::Core`, `dw::core::Arrays`, `dw::core::Strings`, `dw::core::Objects`,
  `dw::core::Numbers`, `dw::core::Dates`, `dw::core::Periods`, `dw::core::Binaries`,
  `dw::core::URL`, and `dw::core::Types` function surface.
- The `dw::util::Tree`, `dw::util::Coercions`, `dw::util::Values`, `dw::util::Math`,
  `dw::util::Diff`, and `dw::util::Timer` utilities.
- The `dw::Crypto` digest and HMAC helpers.
- The `dw::Runtime` error helpers `fail`, `failIf`, `try`, `orElse`, and `orElseTry`.
- The `dw::extra::Common` extension module for general-purpose array, object, number, string,
  function, collection, null, and crypto helpers. It is outside the compatibility surface and is
  imported explicitly.
- Date, time, period, time-zone, type, and binary values.
- A reusable `Interp` and direct `Value`/`json` access.

The public `functions` module also provides a typed index of every supported function and its
namespace. See [`Function::ALL`](https://docs.rs/rustweave-core/latest/rustweave_core/functions/struct.Function.html#associatedconstant.ALL)
on docs.rs.

See the repository README for the full function list and CLI examples.

## What is not supported yet

- Multipart and data formats other than JSON, CSV, XML, YAML, URL-encoded forms, Java properties,
  NDJSON, text, and binary.
- The rest of `dw::Runtime` (`eval`, `run`, `wait`, `prop`, and related helpers).
- Typed `using` declarations and `xsiType`.
- Lazy or streaming evaluation. This engine evaluates eagerly.
- The exact text of error messages is not part of the public contract, and regex behaviour follows
  Rust's `regex` crate rather than `java.util.regex`.

## Command line

The [rustweave](https://crates.io/crates/rustweave) crate provides the `rustweave` binary:

```text
rustweave [run] [-i name=file.json]... (-f script.dwl | "<script>")
```

## Trademarks

DataWeave, MuleSoft, Anypoint, and Salesforce are trademarks or registered trademarks of
Salesforce, Inc. or its affiliates. `rustweave` is an independent project and is not affiliated
with, sponsored by, endorsed by, or approved by Salesforce or MuleSoft. The names are used only to
describe compatibility with the DataWeave expression language. See `TRADEMARKS.md`.

## License

Licensed under either the Apache License, Version 2.0 or the MIT license, at your option. See
`LICENSE-APACHE`, `LICENSE-MIT`, `NOTICE`, and `TRADEMARKS.md`.
