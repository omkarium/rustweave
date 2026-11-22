// SPDX-License-Identifier: MIT OR Apache-2.0
//! Recipe-style coverage for navigation, shaping, formatting, and I/O.

fn run(header: &str, body: &str) -> String {
    let script = format!("%dw 2.0\n{header}\n---\n{body}");
    rustweave_core::run(&script, &[]).unwrap_or_else(|error| panic!("{error}"))
}

#[test]
fn navigation_reaches_nested_and_repeated_values() {
    let header = "output application/json";
    let body = r#"do {
        var depot = {
          name: "North",
          "special key": "kept",
          bins: [{ code: "A1", lots: [{ qty: 4 }, { qty: 7 }] }, { code: "B2", lots: [{ qty: 2 }] }]
        }
        ---
        {
          first: depot.bins[0].code,
          last: depot.bins[-1].code,
          multi: depot.bins.*code,
          descendants: depot..*qty,
          selected: depot.bins[?($.code == "B2")][0].code,
          quoted: depot."special key",
          present: depot.bins[0].code?
        }
      }"#;
    assert_eq!(
        run(header, body),
        "{\n  \"first\": \"A1\",\n  \"last\": \"B2\",\n  \"multi\": [\n    \"A1\",\n    \"B2\"\n  ],\n  \"descendants\": [\n    4,\n    7,\n    2\n  ],\n  \"selected\": \"B2\",\n  \"quoted\": \"kept\",\n  \"present\": true\n}"
    );
}

#[test]
fn defaults_and_conditionals_pick_a_branch() {
    let header = "output application/json";
    let body = r#"{ missing: (null default "none"), branch: if (2 > 1) "yes" else "no", grade: 72 match { case n if n > 90 -> "A" else -> "B" } }"#;
    assert_eq!(
        run(header, body),
        "{\n  \"missing\": \"none\",\n  \"branch\": \"yes\",\n  \"grade\": \"B\"\n}"
    );
}

#[test]
fn reshaping_combines_collection_helpers() {
    let header = "output application/json";
    let body = r#"do {
        var rows = [{id: "r1", dept: "tools", qty: 2}, {id: "r2", dept: "garden", qty: 3}, {id: "r3", dept: "tools", qty: 5}]
        ---
        {
          totals: rows map { id: $.id, total: $.qty * 2 },
          grouped: (rows groupBy $.dept) pluck $$,
          large: (rows filter ($.qty > 2) orderBy ($.qty))[-1].id,
          pairs: ["x", "y"] zip [1, 2]
        }
      }"#;
    assert_eq!(
        run(header, body),
        "{\n  \"totals\": [\n    {\n      \"id\": \"r1\",\n      \"total\": 4\n    },\n    {\n      \"id\": \"r2\",\n      \"total\": 6\n    },\n    {\n      \"id\": \"r3\",\n      \"total\": 10\n    }\n  ],\n  \"grouped\": [\n    \"tools\",\n    \"garden\"\n  ],\n  \"large\": \"r3\",\n  \"pairs\": [\n    [\n      \"x\",\n      1\n    ],\n    [\n      \"y\",\n      2\n    ]\n  ]\n}"
    );
}

#[test]
fn dates_and_periods_keep_types_and_text() {
    let header = "import * from dw::core::Dates\noutput application/json";
    assert_eq!(
        run(header, "|2024-01-31T10:15:00Z| + |P1M|"),
        "\"2024-02-29T10:15:00Z\""
    );
    assert_eq!(
        run(header, "|2024-06-01T05:00:00Z| >> \"Asia/Tokyo\""),
        "\"2024-06-01T14:00:00+09:00\""
    );
    assert_eq!(
        run(
            header,
            "(\"31|12|2024\" as Date {format: \"dd|MM|uuuu\"}) is Date"
        ),
        "true"
    );
}

#[test]
fn type_driven_formatting_changes_values_by_type() {
    let header = "import * from dw::core::Strings\noutput application/json";
    let body = r#"{count: 4, label: "box"} mapObject ((value, key) -> {
        (key): if (value is Number) value * 10 else capitalize(value)
    })"#;
    assert_eq!(
        run(header, body),
        "{\n  \"count\": 40,\n  \"label\": \"Box\"\n}"
    );
}

#[test]
fn xml_shape_carries_attributes_and_empty_elements() {
    let header = "var src = read(\"<unit code=\\\"Q7\\\"/>\", \"application/xml\")\noutput application/xml writeDeclaration=false";
    let body = r#"{row @((src.unit.@)): {cell @(span: 2): "", seen: src.unit.@code?}}"#;
    assert_eq!(
        run(header, body),
        "<row code=\"Q7\"><cell span=\"2\"/><seen>true</seen></row>"
    );
}

#[test]
fn strings_and_regex_normalize_text() {
    let header = "output application/json";
    let body = r#"{
        hit: "part-77" find /[0-9]+/,
        swapped: "ab12" replace /[0-9]+/ with "N",
        chunks: "a1 b22" splitBy " "
    }"#;
    assert_eq!(
        run(header, body),
        "{\n  \"hit\": [\n    [\n      5\n    ]\n  ],\n  \"swapped\": \"abN\",\n  \"chunks\": [\n    \"a1\",\n    \"b22\"\n  ]\n}"
    );
}

#[test]
fn directives_feed_dynamic_links_and_fields() {
    let header =
        "var host = \"https://example.test\"\nvar item = \"parts\"\noutput application/json";
    let body = r#"using (link = host ++ "/" ++ item) { link: link, record: { (item): true } }"#;
    assert_eq!(
        run(header, body),
        "{\n  \"link\": \"https://example.test/parts\",\n  \"record\": {\n    \"parts\": true\n  }\n}"
    );
}

#[test]
fn formats_round_trip_text_and_binary() {
    let header = "import * from dw::core::Binaries\noutput application/json";
    let body = r#"{
        url: read("part=A+B&tag=%40home", "application/x-www-form-urlencoded").tag,
        props: read("tier=gold\nzone=east", "text/x-java-properties").zone,
        ndjson: read('{"id":1}
{"id":2}', "application/x-ndjson")[1].id,
        encoded: write({ part: "A B" }, "application/x-www-form-urlencoded"),
        binary: fromBase64("aGk=") as String
    }"#;
    assert_eq!(
        run(header, body),
        "{\n  \"url\": \"@home\",\n  \"props\": \"east\",\n  \"ndjson\": 2,\n  \"encoded\": \"part=A+B\",\n  \"binary\": \"hi\"\n}"
    );
}
