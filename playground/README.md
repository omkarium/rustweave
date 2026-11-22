# Rustweave Playground

A browser playground for [Rustweave](https://github.com/omkarium/rustweave), a
DataWeave-compatible expression engine written in Rust. The engine is compiled to
WebAssembly and wrapped in a small React single-page app with three panels:

- **Input** on the left: JSON bound to a variable, `payload` by default.
- **Script** in the middle: the expression or full `%dw 2.0` script.
- **Output** on the right: rendered JSON, CSV, XML, YAML, text, and so on.

Everything runs in the browser. Input and scripts are not uploaded anywhere.

## Requirements

- Rust with the `wasm32-unknown-unknown` target
- [`wasm-pack`](https://rustwasm.github.io/wasm-pack/)
- Node.js 20.19+ (22 LTS recommended)
- npm

```bash
rustup target add wasm32-unknown-unknown
cargo install wasm-pack
```

## Development

From `playground/`:

```bash
npm install
npm run dev
```

`npm run dev` builds the WebAssembly package first, then starts Vite. The first
build can take a minute while Cargo compiles the engine.

## Production build

```bash
npm run build
```

The static site is written to `dist/`. `vite.config.ts` uses a relative base, so
the build works from a GitHub Pages project path as well as from a custom domain.

```bash
npm run preview
```

## Deploying to GitHub Pages

The repository workflow in `.github/workflows/pages.yml` builds this folder and
deploys `playground/dist/` on every push to `main` and on every `v*` tag. It
also supports manual dispatch. In **Settings → Pages**, set **Source** to
**GitHub Actions** if the workflow has not enabled Pages already.

The workflow installs the Rust target and `wasm-pack` itself, so no generated
files need to be committed. It also runs on manual dispatch.

## How it works

```text
playground/
├── rust/                 Rust crate compiled with wasm-pack
│   └── src/lib.rs        evaluate(script, input, inputName) -> RunResult
├── src/
│   ├── components/       CodeArea editor with line numbers
│   ├── lib/engine.ts     Lazy WASM loader
│   ├── lib/state.ts      Local storage, share links, and theme
│   ├── examples.ts       Built-in example scripts and inputs
│   ├── App.tsx           Three-panel playground
│   └── styles.css
├── scripts/build-wasm.mjs
└── vite.config.ts
```

The Rust crate is a separate workspace rooted at `playground/rust/`. It depends
on this repository's `crates/rustweave-core` through a relative path, so the
playground always builds against the current core source, including when a new
tag is pushed. It does not use the crates.io release. Keeping it as a separate
workspace leaves the published crate workspace and its packaging unchanged.

The generated `src/wasm/` package is a build artifact and is ignored by git.

### Input binding

The JSON in the left panel is bound to the variable named in **Bind as**. Leave
the input empty to run a script with no named input. If the name is empty but
input is present, the engine binds it to `payload`.

```text
Input:  { "answer": 41 }
Bind as: payload
Script: payload.answer + 1
Output: 42
```

The script panel supports Tab and Shift+Tab indentation. Press
**Ctrl/⌘ + Enter** anywhere in the page to run.

### Sharing

**Share link** stores the current input, script, and binding name in the URL hash
and copies the link. The playground restores the same state when that link is
opened. Without a share link, the last state is kept in `localStorage`.

## Browser notes

`now()`, `today()`, and the other date helpers use the browser clock. The
`currentMilliseconds` helper and `dw::util::Timer` read host system time directly;
the browser build reports an error if a script uses them.

## Credits

Created by Venkatesh Omkaram. Powered by Rustweave.

## Trademarks

DataWeave, MuleSoft, Anypoint, and Salesforce are trademarks or registered
trademarks of Salesforce, Inc. or its affiliates in the United States and other
countries.

`rustweave` is an independent open-source project. It is not affiliated with,
sponsored by, endorsed by, or approved by Salesforce, Inc., MuleSoft, LLC, or
their affiliates. The names are used only in a descriptive sense, to identify
the language and behaviour with which this project aims to be compatible. No
MuleSoft or Salesforce logos, icons, or other branding are used.

See the repository [TRADEMARKS.md](../TRADEMARKS.md) and [NOTICE](../NOTICE).

## License

MIT OR Apache-2.0
