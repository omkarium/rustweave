// SPDX-License-Identifier: MIT OR Apache-2.0

import init, {
  evaluate as wasmEvaluate,
  version as wasmVersion,
} from "../wasm/rustweave_playground";

export type Evaluation = ReturnType<typeof wasmEvaluate>;

let ready: Promise<void> | null = null;

export function loadEngine(): Promise<void> {
  if (ready) {
    return ready;
  }
  const pending = init().then(() => undefined);
  ready = pending;
  return pending;
}

export function evaluateScript(
  script: string,
  input: string,
  inputName: string,
): Evaluation {
  return wasmEvaluate(script, input, inputName);
}

export function engineVersion(): string {
  return wasmVersion();
}
