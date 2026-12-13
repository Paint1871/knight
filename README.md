<p align="center">
  <img src="docs/banner.png" alt="Knight — Native AI Command Center & Multi-Agent Orchestrator" width="100%" />
</p>

<div align="center">
  <img src="public/knight-icon.png" alt="Knight App Icon" width="88" />
  <h1>KNIGHT</h1>
  <p><strong>Native AI Command Center &amp; Multi-Agent Orchestrator</strong></p>
  <p>
    <img src="https://img.shields.io/badge/Tauri-v2-18181b?style=flat-square&logo=tauri&logoColor=white" alt="Tauri v2" />
    <img src="https://img.shields.io/badge/Rust-Backend-18181b?style=flat-square&logo=rust&logoColor=white" alt="Rust" />
    <img src="https://img.shields.io/badge/React-19-18181b?style=flat-square&logo=react&logoColor=white" alt="React 19" />
    <img src="https://img.shields.io/badge/TypeScript-5.7-18181b?style=flat-square&logo=typescript&logoColor=white" alt="TypeScript" />
    <img src="https://img.shields.io/badge/Platform-macOS%20%7C%20Windows-18181b?style=flat-square" alt="macOS & Windows" />
    <img src="https://img.shields.io/badge/License-MIT-18181b?style=flat-square" alt="MIT License" />
  </p>
</div>

---

## Overview

**Knight** is a native, cross-platform AI Command Center built with **Tauri v2 (Rust + React)** in a minimalist dark obsidian interface.

Rather than locking you into one provider or acting directly inside a single repository, **Knight acts as a pure orchestrator**: it stays projectless itself, decomposes complex tasks into structured delegation plans, dispatches parallel or staged sub-agents across all of your installed **local AI CLIs** and **REST APIs**, isolates generated work into dedicated subfolders under `~/Knight Projects/<project>`, and lets you preview finished builds immediately inside an integrated browser.

---

## Interface Preview

<p align="center">
  <img src="docs/showcase.png" alt="Knight Desktop Interface Preview" width="100%" />
</p>

---

## Features

### Unified CLI & API Hub
- **Auto-Discovery:** Automatically detects installed local AI CLIs on your machine (`claude`, `codex`, `agy`, `step`, `gemini`, `ollama`) alongside configured direct API providers (`StepFun`, `OpenAI`, `Anthropic`, `Google Gemini`, `OpenRouter`, `Groq`).
- **Model-Specific Reasoning Sliders:** Pick providers and models cleanly in one unified menu (`ModelPicker`) with dedicated **Thinking / Reasoning Effort** sliders per model family (including StepFun's 5-tier effort scale from `Low` to `Max`, AGY variants, Codex, and Claude tiers).

### Multi-Agent Orchestration & Pipelines
- **Structured Delegation Plans:** Knight plans work into isolated sub-agent tasks targeting `~/Knight Projects/<project>` and preserves active project continuity across follow-up prompts.
- **Sequential Stage Pipelines:** Sub-agents can be organized into dependent execution stages (`stage: 1 -> 2`), with optional **Auto-Dispatch** to launch plans immediately.
- **API File Materializer & Review Pass:** Sub-agents running over pure REST APIs emit file blocks automatically materialized into the target project folder, followed by an automated Knight review pass once agents finish.

### Live Usage, Speed & Cost Telemetry
- **Live From Second Zero:** Every CLI stream and API request opens a live `running` telemetry entry immediately, tracking **tokens/sec (`tok/s`)**, token breakdown, latency, and API-equivalent cost (`$`).
- **Filterable Dashboard & Live HTML View:** Filter usage by category or project, delete/clear entries, or open the self-refreshing 1-second `usage.html` dashboard in a browser.

### In-App Browser & Project Explorer
- **Resizable Split Preview:** Inspect local HTML/JS builds and dev servers inside Knight's built-in **In-App Browser** with **Auto-Reload** when sub-agents update files, or open the preview in **Safari**, **Chrome**, or a native window in one click.
- **Sidebar Project Tree:** Expandable `KNIGHT PROJECTS` folders show live/hideable sub-agents per project alongside project files with quick in-app file preview.

### Voice Input, Command Palette & Productivity
- **Groq Whisper Speech-to-Text:** Live audio recording transcribed via Groq Whisper (`whisper-large-v3-turbo`) with **`Option+Space`** Push-to-Talk right inside the prompt bar.
- **Command Palette & Sessions:** Jump anywhere with **`⌘K`**, start new persistent chat sessions with **`⌘N`**, and receive native OS notifications with sound when sub-agents finish.

---

## Supported Providers

| Category | Providers / Runtimes | Notes |
| --- | --- | --- |
| **Local CLIs** | `claude` (Claude Code), `codex` (OpenAI Codex CLI), `agy` (Antigravity CLI), `step` (StepFun CLI), `gemini`, `ollama` | JSON event stream parsing (`stream-json`, `--mode json`, `--json`) & sandboxed auto-approve controls |
| **Direct APIs** | `StepFun`, `OpenAI`, `Anthropic`, `Google Gemini`, `OpenRouter`, `Groq` | Per-model reasoning parameters & API file materialization |
| **Speech-to-Text** | `Groq Whisper` (`whisper-large-v3-turbo`) | Live push-to-talk transcription (`Option+Space`) |

---

## Architecture

```text
Knight/
├── public/                     # Brand icon & geometric Knight logo assets
├── docs/                       # GitHub banner & product showcase visuals
├── src/                        # React 19 + TypeScript + Tailwind CSS v4 frontend
│   ├── components/             # KnightChat, Sidebar, ModelPicker, AgentPanel,
│   │                           # BrowserPane, UsageDashboard, ProvidersView,
│   │                           # SettingsView, CommandPalette, FilePreviewModal
│   ├── store/                  # Zustand application state
│   └── types/                  # Shared IPC & orchestrator types
└── src-tauri/                  # Tauri v2 + Rust backend
    └── src/
        ├── lib.rs              # Tauri command bridge & app lifecycle
        ├── state.rs            # Persistent config, sessions & provider state
        ├── orchestrator/       # Task planning, stage pipelines & file materializer
        ├── providers/          # CLI runner (cli.rs) & REST API client (api.rs)
        ├── usage/              # Live tok/s, cost estimation & 1s usage.html generator
        ├── browser/            # Local preview server & external browser launcher
        └── stt/                # Audio capture & Groq Whisper STT pipeline
```

---

## Quickstart

### Prerequisites
- [Node.js](https://nodejs.org/) & [pnpm](https://pnpm.io/)
- [Rust toolchain](https://www.rust-lang.org/tools/install) & [Tauri v2 prerequisites](https://v2.tauri.app/start/prerequisites/)
- Optional: any supported local AI CLIs (`claude`, `codex`, `agy`, `step`, `gemini`, `ollama`) and/or API keys configured inside the app

### Run in Development

```bash
git clone https://github.com/Paint1871/knight.git
cd knight
pnpm install
pnpm tauri dev
```

### Build Production Bundle

```bash
pnpm tauri build
```

---

## Keyboard Shortcuts

| Shortcut | Action |
| --- | --- |
| `⌘K` | Open Command Palette |
| `⌘N` | Start a new Knight session |
| `Option + Space` | Push-to-Talk Speech-to-Text (Groq Whisper) |
| `Enter` | Send prompt |
| `Shift + Enter` | Insert newline in prompt |

---

## Local Privacy & Storage

API keys, provider configuration, and persistent chat sessions are stored strictly locally on your machine under `~/Knight Projects/_knight/` (such as `~/Knight Projects/_knight/config.json`) — never hardcoded in the repository or committed to source control.

---

## License

Licensed under the [MIT License](LICENSE).
