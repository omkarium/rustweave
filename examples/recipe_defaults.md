# Defaults and conditionals

`default` on absent and null values, `if`/`else`, dynamic conditional fields, and `match` with a default arm.

```dataweave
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
```

Run it from the repository root:

```bash
./target/debug/rustweave -f examples/scripts/recipe_defaults.dwl
```

Expected output:

```json
{
  "missing": "fallback",
  "nulled": "replacement",
  "branch": "express",
  "conditional": {
    "name": "crate",
    "express": true
  },
  "grade": "B",
  "described": "3 units"
}
```
