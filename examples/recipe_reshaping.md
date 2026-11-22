# Reshaping

`map`, `groupBy`, `pluck`, `filter`, `orderBy` with a negative slice, `flatMap`, `zip`, and `using` aliases.

```dataweave
%dw 2.0
output application/json
---
do {
  var orders = [
    { id: "o1", dept: "tools", lines: [{ qty: 2 }, { qty: 3 }] },
    { id: "o2", dept: "garden", lines: [{ qty: 1 }] },
    { id: "o3", dept: "tools", lines: [{ qty: 5 }] }
  ]
  ---
  using (
    totals = orders map { id: $.id, total: $.lines.qty reduce ((a, b) -> a + b) },
    byDept = totals groupBy ((item) -> orders[?($.id == item.id)][0].dept)
  )
  {
  totals: totals,
  byDept: byDept,
  names: byDept pluck $$,
  labels: totals map ((item) -> item.id ++ ":" ++ item.total),
  big: (totals filter ($.total > 3) orderBy ($.total))[-1],
  flattened: orders flatMap $.lines,
  paired: ["a", "b"] zip [1, 2]
  }
}
```

Run it from the repository root:

```bash
./target/debug/rustweave -f examples/scripts/recipe_reshaping.dwl
```

Expected output:

```json
{
  "totals": [
    {
      "id": "o1",
      "total": 5
    },
    {
      "id": "o2",
      "total": 1
    },
    {
      "id": "o3",
      "total": 5
    }
  ],
  "byDept": {
    "tools": [
      {
        "id": "o1",
        "total": 5
      },
      {
        "id": "o3",
        "total": 5
      }
    ],
    "garden": [
      {
        "id": "o2",
        "total": 1
      }
    ]
  },
  "names": [
    "tools",
    "garden"
  ],
  "labels": [
    "o1:5",
    "o2:1",
    "o3:5"
  ],
  "big": {
    "id": "o3",
    "total": 5
  },
  "flattened": [
    {
      "qty": 2
    },
    {
      "qty": 3
    },
    {
      "qty": 1
    },
    {
      "qty": 5
    }
  ],
  "paired": [
    [
      "a",
      1
    ],
    [
      "b",
      2
    ]
  ]
}
```
