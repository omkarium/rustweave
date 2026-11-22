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
