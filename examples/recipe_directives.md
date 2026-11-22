# Directives and constants

header `var` constants, `using`, dynamic links, and conditional object fields.

```dataweave
%dw 2.0
var base = "https://api.example.test"
var resource = "items"
var region = "eu"
output application/json
---
using (endpoint = base ++ "/" ++ resource)
{
  link: endpoint,
  conditional: {
    region: region,
    (if (region == "eu") "mirror" else "direct"): true
  },
  constants: {
    resource: resource,
    path: "/v1/" ++ resource
  }
}
```

Run it from the repository root:

```bash
./target/debug/rustweave -f examples/scripts/recipe_directives.dwl
```

Expected output:

```json
{
  "link": "https://api.example.test/items",
  "conditional": {
    "region": "eu",
    "mirror": true
  },
  "constants": {
    "resource": "items",
    "path": "/v1/items"
  }
}
```
