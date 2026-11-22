%dw 2.0
var options = { mode: "fast" }
fun describe(count, unit = "units") = "$(count) $(unit)"
output application/json
---
{
  missing: (options.missing default "fallback"),
  nulled: (null default "replacement"),
  branch: if (options.mode == "fast") "express" else "standard",
  conditional: { name: "crate", (if (options.mode == "fast") "express" else "standard"): true },
  grade: 88 match { case n if n >= 90 -> "A" else -> "B" },
  described: describe(3)
}
