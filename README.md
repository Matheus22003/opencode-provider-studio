<div align="center">

<img src="docs/screenshot.png" alt="OpenCode Provider Studio — screenshot showing providers, models and the default model picker" width="860">

# OpenCode Provider Studio

**Manage OpenCode providers and models with buttons instead of hand-edited JSON.**

[![CI](https://github.com/Matheus22003/opencode-provider-studio/actions/workflows/ci.yml/badge.svg)](https://github.com/Matheus22003/opencode-provider-studio/actions/workflows/ci.yml)
[![CI (Rust)](https://github.com/Matheus22003/opencode-provider-studio/actions/workflows/ci-rust.yml/badge.svg?branch=rust)](https://github.com/Matheus22003/opencode-provider-studio/actions/workflows/ci-rust.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Node](https://img.shields.io/badge/node-%E2%89%A520-3c873a.svg)](package.json)
[![Rust](https://img.shields.io/badge/rust-%E2%89%A51.92-orange.svg)](Cargo.toml)

**English** · [Português (Brasil)](README.pt-BR.md)

[How to use](#how-to-use-web-version) · [What it can do](#what-it-can-do) · [Native Rust app](#native-rust-app) · [How it works](#how-it-works) · [Contributing](#contributing)

</div>

---

Two flavors of the same tool, with the same guarantees:

- **Web version (Node.js):** a local page at `http://127.0.0.1:4730`, no build step. Run it with `npx`.
- **Native app (Rust, egui/eframe):** a single ~3.5 MB executable for Windows, Linux and macOS — no browser, no server, no Node at runtime. Download it from [Releases](../../releases).

## Why it exists

OpenCode already has `/connect` to connect accounts and API keys and `/models` to pick the session model — but creating and editing providers, adding or removing models, hiding models and enabling/disabling providers still happens in `opencode.jsonc`. **OpenCode Provider Studio** turns that into a local page with search, switches, forms, confirmations and automatic backups.

- Runs 100% on your machine. Nothing leaves it.
- Preserves comments, indentation and line endings of your `opencode.jsonc`.
- Makes a backup before every write and reloads OpenCode afterwards.
- **Never stores or edits API keys** — that stays with `/connect` and environment variables.

## What it can do

| Action | In `opencode.jsonc` |
| --- | --- |
| Add provider | new block in `providers` (name, package, `baseURL`, `env`, headers, body) |
| Edit provider | name, package, URL, `env`, headers and body, keeping existing models |
| Delete provider | removes the block and its specific policy rules |
| Enable / disable provider | `provider.use` policy with `deny` / `allow` (works even under a broad policy such as `"*"`) |
| Add model | new key in `providers.<id>.models` |
| Edit model | name, type, `modelID`, context, output, tools and variants |
| Hide / show model | `"disabled": true` (disappears from the picker without losing its config) |
| Batch actions | tick several models in a provider to hide, show or delete them all at once (one write, one backup, one reload) |
| Model list paging | providers with many models show 12 per page with Previous/Next, a page picker and a "Show all" toggle |
| Delete model | removes the key from `models` |
| Pick default model | `model` field at the top of the file |
| Backups | automatic copy before every write, restorable from the UI |

The app also shows the accounts already connected in `/connect` and each provider's `env` variables, for reference only.

### What it deliberately does not do

- **Does not touch API keys.** Credentials keep coming from `/connect` or server environment variables; the Studio only writes variable names (`env`) and `{env:...}` references.
- **Does not change the rest of the file** — sessions, agents, MCP and other fields stay exactly as they were.
- **Does not remove comments** — every edit is surgical on the JSONC (using `jsonc-parser`).

## Requirements

- Web version: Node.js 20 or newer.
- Native version: none (download the binary), or Rust ≥ 1.92 with edition 2024 support to build from source.
- OpenCode installed for the **Reload OpenCode** button and the `/connect` account indicator to work. Without it, save and run `/reload` inside OpenCode.

## How to use (web version)

```bash
npm start
```

This opens the page at `http://127.0.0.1:4730`. The terminal also prints the full link with the access token; keep it open while you use it. `Ctrl+C` stops it.

### First time from source

```bash
git clone https://github.com/Matheus22003/opencode-provider-studio.git
cd opencode-provider-studio
npm install
npm start
```

Or straight from GitHub without cloning:

```bash
npx --yes github:Matheus22003/opencode-provider-studio
```

Not published on npm yet; once the first release is published, `npx opencode-provider-studio` will work.

### Command-line options

```bash
node bin/cli.mjs [options]
```

| Option | What it does |
| --- | --- |
| `-c, --config <path>` | edit another `opencode.jsonc` (default: the global one, `~/.config/opencode/opencode.jsonc` or `opencode.json`) |
| `-p, --port <number>` | port on `127.0.0.1` (default `4730`; `0` picks a free one) |
| `--host <address>` | only `127.0.0.1`, `localhost` or `::1` |
| `--no-open` | don't open the browser automatically |
| `--no-backup` | don't create the `.bak` file before writing |
| `--no-reload` | don't call `opencode reload` after writing |
| `--dry-run` | simulate: validate and show the result without writing anything |

### Security

On startup the server only listens on a local address and requires a **token** (the `?t=...` in the link) on every API route. It also rejects requests from other origins (`Origin`/`Host`) and limits request bodies to 2 MB.

### Typical flow

1. Expand a provider to see models, package, URL, `env` and connected accounts.
2. Use the switch to enable/disable a provider.
3. Under **Adicionar modelo**, enter the ID (what appears after `provider/`), optionally context, output and reasoning variants.
4. Use the eye icon to hide a model without deleting its config.
5. Under **Modelo padrão**, pick what new sessions use.
6. Changed your mind? **Backups** lists the copies and lets you restore them.

## Native Rust app

The native version has the same feature parity as the web version:

- No browser, no HTTP server and **no Node at runtime** — a single executable.
- Dark UI built with egui/eframe 0.33 (glow/OpenGL), with provider cards, switches, forms, confirmation dialogs, backups and toasts.
- Same guarantees: surgical JSONC edits (comments, indentation and line endings preserved), automatic backup, atomic write, SHA-256 conflict detection and reload via `opencode reload`.
- Never stores or edits API keys: only variable names (`env`) and `{env:...}` references.
- Interface text is in Brazilian Portuguese for now.

![Screenshot of the native Rust app](docs/screenshot-rust.png)

### Download

Grab the archive for your platform from [Releases](../../releases):

| Platform | Asset |
| --- | --- |
| Windows x86_64 | `opencode-provider-studio-<version>-windows-x86_64.zip` |
| Linux x86_64 | `opencode-provider-studio-<version>-linux-x86_64.tar.gz` |
| macOS Apple Silicon (arm64) | `opencode-provider-studio-<version>-macos-arm64.tar.gz` |
| macOS Intel (x86_64) | `opencode-provider-studio-<version>-macos-x86_64.tar.gz` |

Extract it and run `opencode-provider-studio` (`opencode-provider-studio.exe` on Windows). The binaries are not code-signed yet, so Windows SmartScreen may ask for confirmation and macOS Gatekeeper may require right-click → **Open** (or `xattr -d com.apple.quarantine opencode-provider-studio`).

### Build and run from source

```bash
git clone -b rust https://github.com/Matheus22003/opencode-provider-studio.git
cd opencode-provider-studio
cargo build --release -p studio-app
./target/release/opencode-provider-studio
```

On Windows the binary is at `target\release\opencode-provider-studio.exe`.

### Options

| Option | What it does |
| --- | --- |
| `-c, --config <path>` | edit another `opencode.jsonc` (default: the global one, `~/.config/opencode/opencode.jsonc` or `opencode.json`) |
| `--no-backup` | don't create the `.bak` file before writing |
| `--no-reload` | don't call `opencode reload` after writing |
| `--dry-run` | simulate: validate and show the result without writing anything |
| `-h, --help` | print the help |

Writes and `opencode reload` run in the background, so the window never freezes while OpenCode reloads. In-app shortcuts: `F5` re-reads the file from disk; `Esc` closes the open dialog (or clears the batch selection).

### Rust structure

```
Cargo.toml                 workspace
crates/
  studio-core/             pure logic (testable, no UI)
    src/config_file.rs     JSONC via CST, backup, atomic write
    src/domain.rs          validation, provider.use policies, summary, JSON blocks
    src/store.rs           high-level operations, hash conflict check, opencode reload/auth
    src/text.rs            token/date/path formatting and SHA-256
  studio-app/              native egui/eframe app
    src/main.rs            screens, dialogs, toasts and state flow
    src/theme.rs           palette and styles
    src/icons.rs           vector icons drawn on the painter
test/fixtures/             fixture shared with the web version
```

```bash
cargo test -p studio-core   # 36 tests: domain, JSONC, store, backups, conflicts
cargo build -p studio-app   # dev build
cargo build --release -p studio-app
```

## How it works

```
bin/cli.mjs        entry point (options, port, browser launch)
public/            index.html, styles.css, app.js (UI, no build)
src/
  config-file.mjs  JSONC read/write, backup and atomic write
  domain.mjs       form validation, policy rules and models
  store.mjs        high-level operations + `opencode reload` and `opencode auth list`
  server.mjs       local HTTP server, token, CORS and body limit
test/              domain, server/HTTP and UI tests (JSDOM)
crates/            Rust workspace (native app, see above)
```

- **Surgical JSONC editing:** uses `jsonc-parser` (CST in Rust) to modify only the changed field; comments, indentation (spaces or tabs) and EOL (LF/CRLF) of everything else are preserved.
- **Atomic write + backup:** the new file is written to a temp file and renamed into place; before that, the current state becomes `opencode.jsonc.before-provider-studio-<date>.bak`.
- **Conflicts:** every mutation sends the SHA-256 of the file the page read. If the file changed externally in the meantime, the write is refused (`409` in the web API), the list is reloaded and you review before trying again.
- **Provider policies:** disabling appends `{ "action": "provider.use", "resource": "<id>", "effect": "deny" }` to the end of `policies`. Enabling removes the provider's explicit rules; if a broad policy still blocks it (e.g. `resource: "*"`), the Studio appends an explicit `allow` exception.
- **Catalog providers:** blocks without `package` and without `settings.baseURL` are treated as OpenCode built-in catalog providers; the form does not require a URL/package for them.

## Development

```bash
npm install
npm test            # 68 tests: domain, file/config, HTTP server and UI (JSDOM)
npm run test:ui     # UI tests only
npm start           # serves at 127.0.0.1:4730

cargo test -p studio-core
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --check
```

Tests never touch your real `opencode.jsonc`: they always work on temporary copies of the fixture in `test/fixtures/`.

## Releasing

1. Bump the version in `Cargo.toml` (`[workspace.package]`), `package.json` and `package-lock.json` (keep them in sync — the workflow checks the tag against both).
2. Tag and push:

   ```bash
   git tag v0.1.1
   git push origin v0.1.1
   ```

3. The **Release** workflow builds the native app for Windows, Linux and both macOS architectures, packages each archive with the READMEs and LICENSE, and publishes a GitHub Release with generated notes.
4. **Optional npm publish:** set the repository variable `PUBLISH_NPM` to `true` and add an `NPM_TOKEN` secret (an npm automation token) under repository settings. After that, every `v*` tag also runs the web tests and publishes the Node package.

`workflow_dispatch` on the Release workflow builds the four archives as workflow artifacts without creating a release, useful for testing packaging.

## Known limitations

- Reload depends on the `opencode` command being in `PATH`. Without it, save and run `/reload` inside OpenCode.
- The `/connect` account indicator can lag up to 15 s.
- Advanced fields without a form yet (such as `compatibility`, `cost`, `realtime`, `discovery`) remain untouched in the file but are not editable in the UI.
- Focus is on the user's global config file. For a project file, pass `--config`; there is no project picker in the UI.
- The interface is currently in Brazilian Portuguese; an English translation is welcome.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) (in Portuguese). Welcome ideas: advanced field editor, English UI translation, light theme, more tests and packaging as a native OpenCode Desktop plugin.

## License

[MIT](LICENSE)
