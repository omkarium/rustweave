# Type-driven formatting

`is` branching inside `mapObject`, dynamic keys, string key helpers, and chained normalization.

```dataweave
%dw 2.0
import * from dw::core::Strings
output application/json
---
{
  typed: {count: 4, label: "Box", active: true} mapObject (
    (value, key) -> {
      (key): if (value is Number) value * 10
             else if (value is String) capitalize(value)
             else value
    }
  ),
  camel: camelize("field value"),
  dashed: dasherize("Field Value"),
  underscored: underscore("Field Value"),
  slug: "  Mixed Case Label  " trim lower splitBy " " joinBy "-"
}
```

Run it from the repository root:

```bash
./target/debug/rustweave -f examples/scripts/recipe_types.dwl
```

Expected output:

```json
{
  "typed": {
    "count": 40,
    "label": "Box",
    "active": true
  },
  "camel": "fieldValue",
  "dashed": "field-value",
  "underscored": "field_value",
  "slug": "Mixed-Case-Label"
}
```
