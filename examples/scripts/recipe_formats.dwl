%dw 2.0
import * from dw::core::Binaries
output application/json
---
{
  csv: read("name,qty\nbolt,4\nnut,9", "application/csv")[1].name,
  url: read("part=A+B&tag=%40home", "application/x-www-form-urlencoded"),
  props: read("tier=gold\nzone=east", "text/x-java-properties").tier,
  ndjson: read('{"id":1}
{"id":2}', "application/x-ndjson")[1].id,
  encoded: write({ part: "A B", tag: "@home" }, "application/x-www-form-urlencoded"),
  binary: toBase64(fromHex("6869")),
  decoded: fromBase64("aGk=") as String
}
