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
