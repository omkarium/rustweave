%dw 2.0
output application/json
---
do {
  var depot = {
    name: "North",
    "special key": "kept",
    bins: [
      { code: "A1", lots: [{ qty: 4 }, { qty: 7 }] },
      { code: "B2", lots: [{ qty: 2 }] }
    ]
  }
  ---
  {
  firstCode: depot.bins[0].code,
  lastCode: depot.bins[-1].code,
  quantities: depot.bins[0].lots.*qty,
  multi: depot.bins.*code,
  descendants: depot..*qty,
  keyed: depot.bins.&code,
  selected: depot.bins[?($.code == "B2")],
  quoted: depot."special key",
  present: depot.bins[0].code?,
  asserted: depot.bins[0].code!
  }
}
