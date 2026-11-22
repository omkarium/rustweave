%dw 2.0
import * from dw::core::Strings
output application/json
---
{
  found: "code-42" find /[0-9]+/,
  matched: "code-42" match /([a-z]+)-([0-9]+)/,
  scanned: "a1 b22 c333" scan /[0-9]+/,
  replaced: "a1 b22" replace /[0-9]+/ with "N",
  pieces: "red, green ,blue" splitBy ",",
  normalized: "  Mixed Case Label  " trim lower replace / +/ with "-"
}
