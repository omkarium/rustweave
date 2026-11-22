// SPDX-License-Identifier: MIT OR Apache-2.0

export type Example = {
  id: string;
  label: string;
  blurb: string;
  inputName: string;
  input: string;
  script: string;
};

export const examples: Example[] = [
  {
    id: "devices",
    label: "Device readings",
    blurb: "Filter, total, and group a small device feed.",
    inputName: "payload",
    input: `{
  "devices": [
    { "code": "north-01", "zone": "north", "reading": 21.5, "online": true },
    { "code": "south-01", "zone": "south", "reading": 18, "online": false },
    { "code": "north-02", "zone": "north", "reading": 9.75, "online": true },
    { "code": "east-01", "zone": "east", "reading": 14.25, "online": true }
  ]
}`,
    script: `%dw 2.0
import * from dw::core::Arrays
output application/json
---
{
  total: payload.devices sumBy $.reading,
  online: payload.devices filter $.online map $.code,
  byZone: payload.devices groupBy $.zone
}`,
  },
  {
    id: "orders",
    label: "Order summary",
    blurb: "Map nested line items and reduce each order to a total.",
    inputName: "payload",
    input: `{
  "orders": [
    {
      "id": "A-1042",
      "customer": "Aster Studio",
      "items": [
        { "sku": "P-1", "qty": 2, "price": 19.5 },
        { "sku": "P-7", "qty": 1, "price": 42 }
      ]
    },
    {
      "id": "A-1043",
      "customer": "Northwind Labs",
      "items": [
        { "sku": "P-2", "qty": 4, "price": 8.25 }
      ]
    }
  ]
}`,
    script: `%dw 2.0
output application/json
---
payload.orders map (order) -> {
  id: order.id,
  customer: order.customer,
  lines: order.items map (item) -> {
    sku: item.sku,
    total: item.qty * item.price
  },
  total: order.items reduce (item, acc = 0) -> acc + item.qty * item.price
}`,
  },
  {
    id: "roster",
    label: "CSV roster",
    blurb: "Render a JSON collection as a CSV table.",
    inputName: "payload",
    input: `{
  "people": [
    { "name": "Mira", "role": "engineer", "city": "Leipzig" },
    { "name": "Tomas", "role": "designer", "city": "Brno" },
    { "name": "Ada", "role": "analyst", "city": "Lisbon" }
  ]
}`,
    script: `%dw 2.0
output application/csv
---
payload.people map {
  name: $.name,
  role: $.role,
  city: $.city
}`,
  },
  {
    id: "shipment",
    label: "XML shipment",
    blurb: "Shape an object tree and emit XML.",
    inputName: "payload",
    input: `{
  "shipment": {
    "id": "SH-2201",
    "destination": "Hamburg",
    "parcels": [
      { "code": "P-1", "weight": 2.4 },
      { "code": "P-2", "weight": 1.1 }
    ]
  }
}`,
    script: `%dw 2.0
output application/xml
---
{
  shipment: {
    id: payload.shipment.id,
    destination: payload.shipment.destination,
    parcels: {
      parcel: payload.shipment.parcels map {
        code: $.code,
        weight: $.weight
      }
    }
  }
}`,
  },
  {
    id: "events",
    label: "Status match",
    blurb: "Use match, a guard, and a fallback arm.",
    inputName: "payload",
    input: `{
  "events": [
    { "id": "e-1", "status": "ready", "attempts": 1 },
    { "id": "e-2", "status": "held", "attempts": 3 },
    { "id": "e-3", "status": "held", "attempts": 1 },
    { "id": "e-4", "status": "lost", "attempts": 0 }
  ]
}`,
    script: `%dw 2.0
output application/json
---
payload.events map (event) -> {
  id: event.id,
  label: event.status match {
    case "ready" -> "Ready to ship"
    case status if status == "held" and event.attempts > 2 -> "Needs review"
    case "held" -> "Waiting"
    else -> "Unknown"
  }
}`,
  },
  {
    id: "quick",
    label: "Quick expression",
    blurb: "Run a script without any input.",
    inputName: "payload",
    input: "",
    script: `%dw 2.0
output application/json
---
{
  sorted: [3, 1, 4, 1, 5] orderBy $,
  doubled: [1, 2, 3] map ($ * 2)
}`,
  },
];

export const defaultExample = examples[0];
