# Dates and periods

period arithmetic, named-zone shifting, formatting patterns, custom parsing separators, type checks, and period components.

```dataweave
%dw 2.0
import * from dw::core::Dates
import * from dw::core::Periods
output application/json
---
{
  plusMonth: |2024-01-31T10:15:00Z| + |P1M|,
  minusDays: |2024-03-10T00:00:00Z| - |P3D|,
  shifted: |2024-06-01T05:00:00Z| >> "Asia/Tokyo",
  formatted: |2024-02-29T00:00:00Z| as DateTime {format: "yyyy/MM/dd"},
  parsed: ("31|12|2024" as Date {format: "dd|MM|uuuu"}),
  isDate: ("31|12|2024" as Date {format: "dd|MM|uuuu"}) is Date,
  months: between(|2024-01-15|, |2024-04-15|).months
}
```

Run it from the repository root:

```bash
./target/debug/rustweave -f examples/scripts/recipe_dates.dwl
```

Expected output:

```json
{
  "plusMonth": "2024-02-29T10:15:00Z",
  "minusDays": "2024-03-07T00:00:00Z",
  "shifted": "2024-06-01T14:00:00+09:00",
  "formatted": "2024/02/29",
  "parsed": "31|12|2024",
  "isDate": true,
  "months": -3
}
```
