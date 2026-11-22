%dw 2.0
var source = read("<shipment code=\"S9\" side=\"left\"><box count=\"2\"/></shipment>", "application/xml")
output application/xml writeDeclaration=false
---
{
  dispatch @((source.shipment.@)): {
    box @(count: 2 + 1): "",
    note: source.shipment.box.@count?
  }
}
