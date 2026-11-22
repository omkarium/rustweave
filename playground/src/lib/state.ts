// SPDX-License-Identifier: MIT OR Apache-2.0

import { defaultExample, type Example } from "../examples";

export type PlaygroundState = {
  inputName: string;
  input: string;
  script: string;
};

export type InitialState = {
  state: PlaygroundState;
  source: "link" | "saved" | "example";
};

const STORAGE_KEY = "rustweave-playground:state";
const THEME_KEY = "rustweave-playground:theme";
const HASH_PREFIX = "#s=";

export function stateFromExample(example: Example): PlaygroundState {
  return {
    inputName: example.inputName,
    input: example.input,
    script: example.script,
  };
}

function normalizeState(value: unknown): PlaygroundState | null {
  if (!value || typeof value !== "object") {
    return null;
  }
  const record = value as Record<string, unknown>;
  if (typeof record.input !== "string" || typeof record.script !== "string") {
    return null;
  }
  return {
    inputName:
      typeof record.inputName === "string" ? record.inputName : "payload",
    input: record.input,
    script: record.script,
  };
}

function encodeState(state: PlaygroundState): string {
  const bytes = new TextEncoder().encode(JSON.stringify(state));
  let binary = "";
  for (const byte of bytes) {
    binary += String.fromCharCode(byte);
  }
  return btoa(binary)
    .replaceAll("+", "-")
    .replaceAll("/", "_")
    .replace(/=+$/, "");
}

function decodeState(value: string): PlaygroundState | null {
  try {
    const normalized = value.replaceAll("-", "+").replaceAll("_", "/");
    const padded = normalized + "=".repeat((4 - (normalized.length % 4)) % 4);
    const binary = atob(padded);
    const bytes = Uint8Array.from(binary, (character) =>
      character.charCodeAt(0),
    );
    const text = new TextDecoder().decode(bytes);
    return normalizeState(JSON.parse(text));
  } catch {
    return null;
  }
}

function readHashState(): PlaygroundState | null {
  if (!window.location.hash.startsWith(HASH_PREFIX)) {
    return null;
  }
  return decodeState(window.location.hash.slice(HASH_PREFIX.length));
}

function readSavedState(): PlaygroundState | null {
  try {
    const raw = window.localStorage.getItem(STORAGE_KEY);
    if (!raw) {
      return null;
    }
    return normalizeState(JSON.parse(raw));
  } catch {
    return null;
  }
}

export function readInitialState(): InitialState {
  const linked = readHashState();
  if (linked) {
    return { state: linked, source: "link" };
  }

  const saved = readSavedState();
  if (saved) {
    return { state: saved, source: "saved" };
  }

  return { state: stateFromExample(defaultExample), source: "example" };
}

export function saveState(state: PlaygroundState): void {
  try {
    window.localStorage.setItem(STORAGE_KEY, JSON.stringify(state));
  } catch {
    // Storage can be unavailable in private or restricted browser contexts.
  }
}

export function buildShareUrl(state: PlaygroundState): string {
  const url = new URL(window.location.href);
  url.hash = `s=${encodeState(state)}`;
  return url.toString();
}

export function clearHash(): void {
  if (!window.location.hash) {
    return;
  }
  const url = new URL(window.location.href);
  url.hash = "";
  window.history.replaceState(null, "", url);
}

export function readTheme(): "light" | "dark" {
  try {
    const saved = window.localStorage.getItem(THEME_KEY);
    if (saved === "light" || saved === "dark") {
      return saved;
    }
  } catch {
    // Fall through to the system preference.
  }
  return window.matchMedia("(prefers-color-scheme: dark)").matches
    ? "dark"
    : "light";
}

export function saveTheme(theme: "light" | "dark"): void {
  try {
    window.localStorage.setItem(THEME_KEY, theme);
  } catch {
    // Theme persistence is optional.
  }
}
