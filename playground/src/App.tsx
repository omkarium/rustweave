// SPDX-License-Identifier: MIT OR Apache-2.0

import { useCallback, useEffect, useRef, useState, type ChangeEvent } from "react";
import { CodeArea } from "./components/CodeArea";
import { defaultExample, examples, type Example } from "./examples";
import { engineVersion, evaluateScript, loadEngine } from "./lib/engine";
import {
  buildShareUrl,
  clearHash,
  readInitialState,
  readTheme,
  saveState,
  saveTheme,
  stateFromExample,
  type PlaygroundState,
} from "./lib/state";

type RunState = {
  status: "idle" | "running" | "ok" | "error";
  output: string;
  error: string;
  kind: string;
  elapsedMs: number;
};

const idleRun: RunState = {
  status: "idle",
  output: "",
  error: "",
  kind: "",
  elapsedMs: 0,
};

async function copyText(text: string): Promise<boolean> {
  try {
    if (navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(text);
      return true;
    }
  } catch {
    // Fall back to the selection-based copy path below.
  }

  const area = document.createElement("textarea");
  area.value = text;
  area.setAttribute("readonly", "");
  area.style.position = "fixed";
  area.style.opacity = "0";
  document.body.appendChild(area);
  area.select();
  try {
    return document.execCommand("copy");
  } catch {
    return false;
  } finally {
    area.remove();
  }
}

export default function App() {
  const [initial] = useState(readInitialState);
  const [inputName, setInputName] = useState(initial.state.inputName);
  const [input, setInput] = useState(initial.state.input);
  const [script, setScript] = useState(initial.state.script);
  const [selectedExampleId, setSelectedExampleId] = useState(
    initial.source === "example" ? defaultExample.id : "",
  );
  const [result, setResult] = useState<RunState>(idleRun);
  const [engineReady, setEngineReady] = useState(false);
  const [engineError, setEngineError] = useState<string | null>(null);
  const [version, setVersion] = useState("");
  const [theme, setTheme] = useState<"light" | "dark">(readTheme);
  const [copied, setCopied] = useState<"output" | "link" | null>(null);
  const didAutoRun = useRef(false);

  const activeExample = examples.find(
    (example) => example.id === selectedExampleId,
  );

  useEffect(() => {
    let active = true;
    loadEngine()
      .then(() => {
        if (!active) {
          return;
        }
        setVersion(engineVersion());
        setEngineReady(true);
      })
      .catch((error: unknown) => {
        if (!active) {
          return;
        }
        setEngineError(error instanceof Error ? error.message : String(error));
      });
    return () => {
      active = false;
    };
  }, []);

  useEffect(() => {
    document.documentElement.dataset.theme = theme;
    saveTheme(theme);
  }, [theme]);

  useEffect(() => {
    const timeout = window.setTimeout(
      () => saveState({ inputName, input, script }),
      250,
    );
    return () => window.clearTimeout(timeout);
  }, [input, inputName, script]);

  useEffect(() => {
    if (!copied) {
      return;
    }
    const timeout = window.setTimeout(() => setCopied(null), 1800);
    return () => window.clearTimeout(timeout);
  }, [copied]);

  const runWith = useCallback(
    (state: PlaygroundState) => {
      if (!engineReady) {
        return;
      }

      setResult({ ...idleRun, status: "running" });
      const started = performance.now();
      try {
        const evaluation = evaluateScript(
          state.script,
          state.input,
          state.inputName,
        );
        const elapsedMs = performance.now() - started;
        if (evaluation.ok) {
          setResult({
            status: "ok",
            output: evaluation.output,
            error: "",
            kind: "",
            elapsedMs,
          });
        } else {
          setResult({
            status: "error",
            output: "",
            error: evaluation.error,
            kind: evaluation.kind,
            elapsedMs,
          });
        }
      } catch (error) {
        const message = error instanceof Error ? error.message : String(error);
        setResult({
          status: "error",
          output: "",
          error:
            message === "unreachable"
              ? "This script used a host clock or timer that the browser build does not provide. Try again without currentMilliseconds or the timer helpers."
              : message,
          kind: "WebAssemblyError",
          elapsedMs: performance.now() - started,
        });
      }
    },
    [engineReady],
  );

  const run = useCallback(
    () => runWith({ inputName, input, script }),
    [input, inputName, runWith, script],
  );

  useEffect(() => {
    if (!engineReady || didAutoRun.current) {
      return;
    }
    didAutoRun.current = true;
    runWith({ inputName, input, script });
  }, [engineReady, input, inputName, runWith, script]);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if ((event.metaKey || event.ctrlKey) && event.key === "Enter") {
        event.preventDefault();
        run();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [run]);

  const markCustom = () => {
    setSelectedExampleId("");
    clearHash();
  };

  const handleInputChange = (value: string) => {
    setInput(value);
    markCustom();
  };

  const handleScriptChange = (value: string) => {
    setScript(value);
    markCustom();
  };

  const handleInputNameChange = (value: string) => {
    setInputName(value);
    markCustom();
  };

  const applyExample = (example: Example) => {
    const next = stateFromExample(example);
    setSelectedExampleId(example.id);
    setInputName(next.inputName);
    setInput(next.input);
    setScript(next.script);
    clearHash();
    runWith(next);
  };

  const handleExampleChange = (event: ChangeEvent<HTMLSelectElement>) => {
    const example = examples.find((item) => item.id === event.target.value);
    if (example) {
      applyExample(example);
    }
  };

  const handleReset = () => {
    applyExample(activeExample ?? defaultExample);
  };

  const handleCopyOutput = async () => {
    if (result.status === "ok" && (await copyText(result.output))) {
      setCopied("output");
    }
  };

  const handleShare = async () => {
    const url = buildShareUrl({ inputName, input, script });
    window.history.replaceState(null, "", url);
    if (await copyText(url)) {
      setCopied("link");
    }
  };

  const statusTone =
    engineError || result.status === "error"
      ? "error"
      : result.status === "ok"
        ? "ok"
        : "idle";
  const statusLabel = engineError
    ? "Engine error"
    : !engineReady
      ? "Loading"
      : result.status === "ok"
        ? "OK"
        : result.status === "error"
          ? "Error"
          : result.status === "running"
            ? "Running"
            : "Ready";

  return (
    <div className="app-shell">
      <header className="topbar">
        <div className="brand">
          <div className="brand-mark" aria-hidden="true">
            rw
          </div>
          <div className="brand-copy">
            <h1>Rustweave Playground</h1>
            <p>DataWeave-compatible expressions in the browser</p>
          </div>
        </div>
        <div className="topbar-actions">
          <button
            className="button ghost"
            type="button"
            onClick={() =>
              setTheme((current) => (current === "dark" ? "light" : "dark"))
            }
          >
            {theme === "dark" ? "Light theme" : "Dark theme"}
          </button>
          <a
            className="button ghost"
            href="https://github.com/omkarium/rustweave"
            target="_blank"
            rel="noreferrer"
          >
            Source
          </a>
        </div>
      </header>

      <div className="controlbar">
        <div className="example-control">
          <label htmlFor="example-select">Example</label>
          <select
            id="example-select"
            value={selectedExampleId}
            onChange={handleExampleChange}
          >
            <option value="">Custom</option>
            {examples.map((example) => (
              <option key={example.id} value={example.id}>
                {example.label}
              </option>
            ))}
          </select>
          <span className="example-blurb">
            {activeExample?.blurb ?? "Your own script and input."}
          </span>
        </div>
        <div className="control-actions">
          <button className="button ghost" type="button" onClick={handleReset}>
            Reset
          </button>
          <button className="button ghost" type="button" onClick={handleShare}>
            {copied === "link" ? "Link copied" : "Share link"}
          </button>
          <button
            className="button primary"
            type="button"
            onClick={run}
            disabled={!engineReady || Boolean(engineError)}
          >
            {engineError
              ? "Engine unavailable"
              : engineReady
                ? "Run"
                : "Loading engine"}
            <span className="shortcut">Ctrl/⌘ + Enter</span>
          </button>
        </div>
      </div>

      <main className="workspace">
        <section className="pane" aria-labelledby="input-heading">
          <div className="pane-head">
            <div className="pane-title">
              <span className="pane-index">01</span>
              <h2 id="input-heading">Input</h2>
            </div>
            <span className="pane-tag">JSON</span>
          </div>
          <div className="binding-row">
            <label htmlFor="input-name">Bind as</label>
            <input
              id="input-name"
              className="binding-input"
              value={inputName}
              onChange={(event) =>
                handleInputNameChange(event.target.value)
              }
              placeholder="payload"
              spellCheck={false}
              autoComplete="off"
            />
            <span className="binding-hint">empty input skips binding</span>
          </div>
          <CodeArea
            value={input}
            onChange={handleInputChange}
            label="JSON input"
            placeholder={`{\n  "hello": "world"\n}`}
            wrap
          />
          <div className="pane-foot">
            <span>{input.trim() ? "JSON input" : "No input"}</span>
            <span>{input.split("\n").length} lines</span>
          </div>
        </section>

        <section className="pane pane-script" aria-labelledby="script-heading">
          <div className="pane-head">
            <div className="pane-title">
              <span className="pane-index">02</span>
              <h2 id="script-heading">Script</h2>
            </div>
            <span className="pane-tag">DataWeave</span>
          </div>
          <CodeArea
            value={script}
            onChange={handleScriptChange}
            label="DataWeave script"
            placeholder={"%dw 2.0\noutput application/json\n---\npayload"}
          />
          <div className="pane-foot">
            <span>Tab inserts two spaces</span>
            <span>{script.split("\n").length} lines</span>
          </div>
        </section>

        <section className="pane" aria-labelledby="output-heading">
          <div className="pane-head">
            <div className="pane-title">
              <span className="pane-index">03</span>
              <h2 id="output-heading">Output</h2>
            </div>
            <div className="output-head-actions">
              <span className={`status status-${statusTone}`}>
                <span className="status-dot" aria-hidden="true" />
                {statusLabel}
              </span>
              <button
                className="button tiny"
                type="button"
                onClick={handleCopyOutput}
                disabled={result.status !== "ok"}
              >
                {copied === "output" ? "Copied" : "Copy"}
              </button>
            </div>
          </div>
          <div className="output-body" aria-live="polite">
            {engineError ? (
              <div className="output-message output-message-error">
                <strong>Could not load the WebAssembly engine.</strong>
                <p>{engineError}</p>
              </div>
            ) : result.status === "running" ? (
              <div className="output-message">
                <span className="spinner" aria-hidden="true" />
                <p>Evaluating the script…</p>
              </div>
            ) : result.status === "ok" ? (
              <pre className="output-text">{result.output}</pre>
            ) : result.status === "error" ? (
              <div className="output-error">
                <div className="error-kind">{result.kind || "Error"}</div>
                <pre className="output-text">{result.error}</pre>
              </div>
            ) : (
              <div className="output-message">
                <div className="empty-mark" aria-hidden="true">
                  →
                </div>
                <p>
                  Press <strong>Run</strong> to evaluate the script.
                </p>
              </div>
            )}
          </div>
          <div className="pane-foot">
            <span>
              {result.status === "ok" || result.status === "error"
                ? `${result.elapsedMs.toFixed(1)} ms`
                : "—"}
            </span>
            <span>
              {result.status === "ok"
                ? `${result.output.length} characters`
                : result.status === "error"
                  ? "check the script"
                  : "waiting"}
            </span>
          </div>
        </section>
      </main>

      <footer className="footer">
        <span>Runs locally in your browser. Nothing is uploaded.</span>
        <span className="footer-note">Created by Venkatesh Omkaram</span>
        <span>
          {version
            ? `Powered by Rustweave · Playground ${version}`
            : "Powered by Rustweave"}
        </span>
      </footer>
    </div>
  );
}
