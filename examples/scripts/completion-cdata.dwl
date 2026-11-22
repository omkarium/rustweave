%dw 2.0
@Metadata(key="cdata")
annotation CData(value: Boolean)
output application/xml writeDeclaration=false
---
{entry: {note: `price is \$5`, raw: @CData(value=true) "a < b"}}
