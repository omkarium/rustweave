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
