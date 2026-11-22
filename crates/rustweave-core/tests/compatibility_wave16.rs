// SPDX-License-Identifier: MIT OR Apache-2.0
//! Focused tests for the compatibility delta.

fn run(header: &str, body: &str) -> String {
    let script = format!("%dw 2.0\n{header}\n---\n{body}");
    rustweave_core::run(&script, &[]).unwrap_or_else(|error| panic!("{error}"))
}

fn run_result(header: &str, body: &str) -> Result<String, rustweave_core::DwError> {
    let script = format!("%dw 2.0\n{header}\n---\n{body}");
    rustweave_core::run(&script, &[])
}

#[test]
fn element_attributes_render_in_order_and_ignore_json() {
    let xml = "output application/xml writeDeclaration=false";
    assert_eq!(
        run(xml, "{port @(code: 'E4', open: true, load: 12): 'ready'}"),
        "<port code=\"E4\" open=\"true\" load=\"12\">ready</port>"
    );
    let json = "output application/json";
    assert_eq!(
        run(json, "{port @(code: 'E4'): 'ready'}"),
        "{\n  \"port\": \"ready\"\n}"
    );
}

#[test]
fn whole_attribute_objects_copy_onto_elements() {
    let header = "var node = read(\"<unit code=\\\"Q7\\\" side=\\\"left\\\"/>\", \"application/xml\")\noutput application/xml writeDeclaration=false";
    assert_eq!(
        run(header, "{Row @((node.unit.@)): 'x'}"),
        "<Row code=\"Q7\" side=\"left\">x</Row>"
    );
}

#[test]
fn descendant_multi_collects_direct_keys_first() {
    let header = "output application/json";
    assert_eq!(
        run(header, "{alpha: {beta: [{mark: 1}]}, mark: 2}..*mark"),
        "[\n  2,\n  1\n]"
    );
}

#[test]
fn mask_replaces_at_every_depth() {
    let header = "import * from dw::util::Values\noutput application/json";
    assert_eq!(
        run(header, "({id: 1, row: {id: 2}, rows: [{id: 3}]} mask \"id\" with 0)"),
        "{\n  \"id\": 0,\n  \"row\": {\n    \"id\": 0\n  },\n  \"rows\": [\n    {\n      \"id\": 0\n    }\n  ]\n}"
    );
}

#[test]
fn date_time_shifts_to_a_named_zone() {
    let header = "output application/json";
    assert_eq!(
        run(header, "|2024-07-01T06:30:00Z| >> \"Asia/Tokyo\""),
        "\"2024-07-01T15:30:00+09:00\""
    );
    assert!(run_result(header, "|2024-07-01T06:30:00Z| >> \"Mars/Olympus\"").is_err());
}

#[test]
fn update_case_rules_apply_in_order() {
    let header = "output application/json";
    assert_eq!(
        run(
            header,
            "{a: 2, b: {c: 5}} update { case .a -> $ * 3, case old at .b.c -> old + 1 }"
        ),
        "{\n  \"a\": 6,\n  \"b\": {\n    \"c\": 6\n  }\n}"
    );
}

#[test]
fn update_case_leaves_absent_paths_unchanged() {
    let header = "output application/json";
    assert_eq!(
        run(header, "{a: 1} update { case .b -> 9 }"),
        "{\n  \"a\": 1\n}"
    );
    assert_eq!(
        run(header, "{a: 1, b: 2} update { case .a -> 9\ncase .b -> 8 }"),
        "{\n  \"a\": 9,\n  \"b\": 8\n}"
    );
}

#[test]
fn formatted_dates_use_title_case_month_names() {
    let header = "output application/json";
    assert_eq!(
        run(header, "(\"05-APR-24\" as Date {format: \"dd-MMM-yy\"})"),
        "\"05-Apr-24\""
    );
}
