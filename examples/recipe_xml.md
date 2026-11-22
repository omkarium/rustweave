# XML shape

wholesale attribute copy, computed attributes, attribute-presence checks, and self-closing empty elements.

```dataweave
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
```

Run it from the repository root:

```bash
./target/debug/rustweave -f examples/scripts/recipe_xml.dwl
```

Expected output:

```xml
<dispatch code="S9" side="left"><box count="3"/><note>true</note></dispatch>
```
