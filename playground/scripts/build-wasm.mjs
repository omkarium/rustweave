// SPDX-License-Identifier: MIT OR Apache-2.0

import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import path from "node:path";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const args = [
  "build",
  "rust",
  "--target",
  "web",
  "--release",
  "--out-dir",
  "../src/wasm",
  "--out-name",
  "rustweave_playground",
];

const result = spawnSync("wasm-pack", args, {
  cwd: root,
  stdio: "inherit",
  env: process.env,
});

if (result.error) {
  if (result.error.code === "ENOENT") {
    console.error(
      "\nwasm-pack was not found. Install it with:\n  cargo install wasm-pack\n",
    );
  } else {
    console.error(result.error);
  }
  process.exit(1);
}

process.exit(result.status ?? 1);
