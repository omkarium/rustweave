// SPDX-License-Identifier: MIT OR Apache-2.0
//! Behaviour tests for the final language and format additions.

fn run(header: &str, body: &str) -> String {
    let script = format!("%dw 2.0\n{header}\n---\n{body}");
    rustweave_core::run(&script, &[]).unwrap_or_else(|error| panic!("{error}"))
}

fn run_result(header: &str, body: &str) -> Result<String, rustweave_core::DwError> {
    let script = format!("%dw 2.0\n{header}\n---\n{body}");
    rustweave_core::run(&script, &[])
}

#[test]
fn leading_and_trailing_defaults_bind_in_order() {
    let header =
        "output application/json\nfun pair(a = 1, b) = [a, b]\nfun tags(a, b = 2) = [a, b]";
    assert_eq!(run(header, "pair(9)"), "[\n  1,\n  9\n]");
    assert_eq!(run(header, "tags(9)"), "[\n  9,\n  2\n]");
    assert!(run_result(
        "output application/json\nfun bad(a = 1, b, c = 3) = a",
        "bad(1)"
    )
    .is_err());
}

#[test]
fn do_blocks_accept_type_and_namespace_declarations() {
    let header = "output application/json";
    assert_eq!(
        run(header, "do { type T = {a: Number} --- {a: 1} as T }"),
        "{\n  \"a\": 1\n}"
    );
    assert_eq!(
        run(header, "do { ns p http://example.com --- {p#root: 1} }"),
        "{\n  \"root\": 1\n}"
    );
    assert!(run_result(header, "do { type T = String type T = Number --- 1 }").is_err());
}

#[test]
fn imports_can_rename_functions() {
    let header = "import upper as up from dw::Core\noutput application/json";
    assert_eq!(
        run(header, "[upper('a'), up('b')]"),
        "[\n  \"A\",\n  \"B\"\n]"
    );
}

#[test]
fn metadata_assignment_reads_and_replaces() {
    let header = "output application/json";
    assert_eq!(run(header, "('hi' <~ {tag: 't'}).^tag"), "\"t\"");
    assert_eq!(
        run(header, "(('x' <~ {a: 1}) <~ {b: 2}).^"),
        "{\n  \"b\": 2\n}"
    );
    assert!(run_result(header, "('x' <~ 'y').^").is_err());
}

#[test]
fn annotations_supply_metadata_and_cdata() {
    let json = "@Metadata(key='kind')\nannotation Kind(value: String)\noutput application/json";
    assert_eq!(run(json, "(@Kind(value='k') {name: 'Ada'}).^kind"), "\"k\"");
    let xml = "@Metadata(key='cdata')\nannotation CData(value: Boolean)\noutput application/xml writeDeclaration=false";
    assert_eq!(
        run(xml, "{root: @CData(value=true) 'a < b'}"),
        "<root><![CDATA[a < b]]></root>"
    );
}

#[test]
fn backtick_strings_interpolate_and_keep_escapes() {
    let header = "output application/json";
    assert_eq!(run(header, "`a$(1 + 1)b`"), "\"a2b\"");
    assert_eq!(run(header, "`cost \\$5`"), "\"cost $5\"");
    assert_eq!(run(header, "`a\\`b`"), "\"a`b\"");
}

#[test]
fn comments_are_allowed_before_the_separator() {
    let script = "%dw 2.0\n// leading\noutput application/json\n/* between */\n---\n1";
    assert_eq!(rustweave_core::run(script, &[]).unwrap(), "1");
}

#[test]
fn generic_aliases_and_bounds_work() {
    let header =
        "output application/json\ntype Box<T> = {value: T}\nfun unbox<T>(b: Box<T>) = b.value";
    assert_eq!(run(header, "unbox({value: 9})"), "9");
    assert_eq!(run(header, "{value: 1} is Box<Number>"), "true");
    assert!(run_result(
        "output application/json\nfun f<T <: Number>(x: T) = x",
        "f('s')"
    )
    .is_err());
    assert!(run_result(header, "unbox<Number>({value: 1})").is_err());
}

#[test]
fn urlencoded_properties_and_ndjson_round_trip() {
    let header = "output application/json";
    assert_eq!(
        run(
            header,
            "read('a=x+y&b=%40', 'application/x-www-form-urlencoded')"
        ),
        "{\n  \"a\": \"x y\",\n  \"b\": \"@\"\n}"
    );
    assert_eq!(
        run(header, "read('x=1\\ny=two', 'text/x-java-properties')"),
        "{\n  \"x\": \"1\",\n  \"y\": \"two\"\n}"
    );
    let ndjson = "output application/x-ndjson";
    assert_eq!(run(ndjson, "[{a: 1}, {b: 2}]"), "{\"a\":1}\n{\"b\":2}");
    assert_eq!(
        run(
            header,
            "read('{\"a\":1}\\n\\n{\"b\":2}', 'application/x-ldjson')"
        ),
        "[\n  {\n    \"a\": 1\n  },\n  {\n    \"b\": 2\n  }\n]"
    );
}

#[test]
fn compatibility_flags_are_checked() {
    let header = "output application/json";
    assert_eq!(
        run(
            header,
            "evaluateCompatibilityFlag('com.mulesoft.dw.stableOrderBy')"
        ),
        "false"
    );
    assert!(run_result(header, "evaluateCompatibilityFlag('no.such.flag')").is_err());
    assert!(run_result(header, "evaluateCompatibilityFlag(1)").is_err());
}
