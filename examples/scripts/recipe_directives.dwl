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
