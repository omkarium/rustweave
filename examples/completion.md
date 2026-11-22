# Completion features

This guide combines the language and format additions: function defaults, generic aliases,
metadata annotations, named imports, and the URL-encoded, Java properties, and NDJSON formats.

```dataweave
%dw 2.0
import upper as up from dw::Core

type Box<T> = {value: T}

fun pair(a = 1, b) = [a, b]
fun tags(a, b = 2) = [a, b]
fun unbox<T>(b: Box<T>) = b.value

@Metadata(key="kind")
annotation Kind(value: String)

output application/json
---
{
  leading: pair(9),
  trailing: [tags(1), tags(1, 9)],
  alias: up("ok"),
  generic: unbox({value: 7} as Box<Number>),
  metadata: (@Kind(value="sample") {name: "Ada"}).^kind,
  url: read("x=a+b&y=%40", "application/x-www-form-urlencoded"),
  properties: read("z=1\na=two", "text/x-java-properties"),
  ndjson: read('{"a":1}
{"b":2}', "application/x-ndjson"),
  compact: write([{a: 1}, {b: 2}], "application/x-ndjson"),
  flag: evaluateCompatibilityFlag("com.mulesoft.dw.stableOrderBy")
}
```

Run it from the repository root:

```bash
./target/debug/rustweave -f examples/scripts/completion.dwl
```

Expected output:

```json
{
  "leading": [
    1,
    9
  ],
  "trailing": [
    [
      1,
      2
    ],
    [
      1,
      9
    ]
  ],
  "alias": "OK",
  "generic": 7,
  "metadata": "sample",
  "url": {
    "x": "a b",
    "y": "@"
  },
  "properties": {
    "z": "1",
    "a": "two"
  },
  "ndjson": [
    {
      "a": 1
    },
    {
      "b": 2
    }
  ],
  "compact": "{\"a\":1}\n{\"b\":2}",
  "flag": false
}
```

The leading default in `pair` binds right-to-left, so `pair(9)` sets `b` and leaves `a` at its
default. The trailing default in `tags` binds left-to-right. The generic `Box<T>` alias is used
in `as Box<Number>` and in the annotated parameter of `unbox`. A metadata annotation supplies the
`kind` key, and `.^kind` reads it back.

The URL-encoded reader turns `+` into a space and decodes percent escapes. The Java properties
reader returns string values. NDJSON writes one compact JSON value per line; `compact` shows the
returned text. `evaluateCompatibilityFlag` is available without an import and reports the frozen
flag value.

## Backtick strings and CDATA

Backtick strings keep their text, support `$(...)` interpolation, and accept `` \` `` and `\$`
escapes. Metadata annotations can mark XML text as CDATA:

```dataweave
%dw 2.0
@Metadata(key="cdata")
annotation CData(value: Boolean)
output application/xml writeDeclaration=false
---
{entry: {note: `price is \$5`, raw: @CData(value=true) "a < b"}}
```

The XML writer emits the annotated text inside `<![CDATA[...]]>` while the other text is escaped
normally. Run it with:

```bash
./target/debug/rustweave -f examples/scripts/completion-cdata.dwl
```

Expected output:

```xml
<entry><note>price is $5</note><raw><![CDATA[a < b]]></raw></entry>
```
