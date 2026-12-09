English · [한국어](docs/README.ko.md)

![Spire Visor brass sighting visor, slate cards, and folded spire map on dark obsidian slate](docs/images/hero.webp)

# Spire Visor

Local reinforcement-learning run coach and read-only HUD overlay for Slay the Spire 2 on Windows and macOS.

[**Download latest release**](https://github.com/spire-visor/spire-visor/releases/latest) · [Build from source](#build-from-source) · `Windows x64 / macOS arm64` · `Rust + C# bridge` · `affects_gameplay: false`

## Product overview

Spire Visor runs local neural networks on your machine to evaluate combat lines, card rewards, map routes, shops, events, ancients, rest sites, upgrades, and multi-select screens without an API key. A read-only C# mod renders turn order, target markers, a persistent top-bar run win rate, pile trackers, enemy move patterns, and co-op teammate status inside Slay the Spire 2.

![Spire Visor desktop app showing an Ironclad combat turn plan, live run win rate, enemy intel, and deck state](docs/images/preview-desktop.svg)

## Core capabilities

| Area | Details |
| --- | --- |
| Local RL engines | Switch between embedded pure-Rust **Spire Mentor** (`Fast`, `Balanced`, `Deep` honest PIMC MCTS) and optional **SpireNet v2.2** checkpoints (critic value `V`, predicted post-combat HP, expected floors reached). No RNG seed or draw-pile order peeking. |
| In-game HUD overlay | Native 9-patch panels, sequenced combat plays, lethal detection, top-bar live win rate, unified Deck Inspector, enemy intent cycles, and full `maxSelect` picks on multi-select screens. |
| Co-op support | Tracks teammate decks, relics, potions, and live HP/block. Supports opt-in LLM recommendations on non-combat co-op screens where solo RL models do not apply. |
| Manual LLM explanations | Solo runs never call an LLM automatically. Press <kbd>Alt</kbd>+<kbd>Shift</kbd>+<kbd>R</kbd> (<kbd>Option</kbd>+<kbd>Shift</kbd>+<kbd>R</kbd> on macOS) or click **AI explain** to request a natural-language breakdown of the RL pick. |
| Auxiliary Spire Codex stats | Shows Spire Codex pick/buy rates, observed win rates, win-rate deltas, and user-imported custom tier packs alongside RL confidence without overriding RL choices. |
| Updates and diagnostics | Verifies SHA-256 checksums for `.e2ew` and `.pt` weights (atomic swaps with `.prev` rollback), checks `spire-visor/spire-visor` releases for in-app updates, and exposes live sidecar/coach logs in Settings. |

## Local RL engines

| Engine | Runtime | Strengths | Weight management |
| --- | --- | --- | --- |
| Spire Mentor (default) | In-process pure Rust (`0%` GPU, no Python or ONNX) | `3.69–6.76 ms` Fast decisions and `13.42 ms` 240-sim PIMC MCTS across all solo screens | Auto-synced `.e2ew` weights from `tfriedel/spire-mentor` with SHA-256 verification and `.prev` rollback |
| SpireNet v2.2 (optional) | Managed local Python sidecar (CPU, CUDA, or MPS) | High win-rate v2.2 character checkpoints with critic value `V`, post-combat HP estimate, and floors-reached projection | Per-character `.pt` downloads from `YuuLuo/spirenet` (SHA-256 verified) or read-only reuse of an existing local SpireAdvisor models folder |

## Benchmarks

Measured on **Apple M5 Pro** (18-core CPU, 24 GB RAM, macOS arm64, batch size 1). Spire Mentor was measured via `cargo test --release --locked -- --ignored benchmark_inference_resources --nocapture`. SpireNet v2.2 (`IRONCLAD-s49r4-h18-v97070-ema.pt`, 78.0 MB, 8-layer `d_model=384`, Python 3.12.15, PyTorch 2.15.0) was measured offline against `advisor_server.py` over localhost TCP (15 warm-up + 80 timed calls per workload on a 22-card, 8-relic, 60-map-node mid-run state).

![Inference latency and memory comparison between Spire Mentor pure Rust and SpireNet v2.2 CPU and MPS on Apple M5 Pro](docs/images/benchmarks.svg)

### Spire Mentor (pure Rust, CPU only)

| Workload / mode | Mean | p50 | p95 | Process RSS | Notes |
| --- | ---: | ---: | ---: | ---: | --- |
| Cold weight load (`allchar`, 20 MB `.e2ew`) | 21.70 ms | — | — | +49.3 MB (`8.9 → 58.2 MB`) | Startup load |
| Map routing (`Fast` · Instinct NN) | 3.69 ms | 3.54 ms | 4.87 ms | 60.9 MB | 1 CPU thread, 0% GPU |
| Card reward (`Fast` · Instinct NN) | 3.78 ms | 3.60 ms | 4.71 ms | 59.1 MB | 1 CPU thread, 0% GPU |
| Combat turn (`Fast` · Instinct + PV) | 6.76 ms | 6.72 ms | 6.98 ms | 62.7 MB | 1 CPU thread, 0% GPU |
| Combat turn (`Balanced` · 80-sim PIMC MCTS) | 3.32 ms | 3.13 ms | 5.28 ms | 70.4 MB | Honest `beliefdraw` search |
| Combat turn (`Deep` · 240-sim PIMC MCTS) | 13.42 ms | 13.07 ms | 14.98 ms | 84.2 MB | Deeper tactical search |

### SpireNet v2.2 (local TCP sidecar, CPU vs MPS)

| Device / workload | E2E mean | p50 | p95 | Server forward | Sidecar RSS | Notes |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| CPU · cold start + model load | 761.0 ms | — | — | — | 399.1 MB | Server boot + 78.0 MB `.pt` |
| CPU · combat turn (7 hand, 3 enemies, 12 actions) | 24.27 ms | 24.24 ms | 24.79 ms | 23.42 ms | 404.0 MB | `map_tokens=no_combat` |
| CPU · map routing (60 nodes, 3 actions) | 28.43 ms | 28.39 ms | 29.32 ms | 27.61 ms | 403.8 MB | TCP overhead ~0.82 ms |
| CPU · card reward (22-card deck, 4 actions) | 30.88 ms | 30.56 ms | 33.92 ms | 29.99 ms | 403.2 MB | TCP overhead ~0.89 ms |
| MPS · cold start + model load | 1,209.0 ms | — | — | — | 577.8 MB | Metal kernel init |
| MPS · combat turn | 48.41 ms | 48.83 ms | 50.29 ms | 47.50 ms | 600.7 MB | 2.0× slower vs CPU |
| MPS · map routing | 48.57 ms | 48.60 ms | 49.99 ms | 47.72 ms | 593.6 MB | 1.7× slower vs CPU |
| MPS · card reward | 48.79 ms | 48.82 ms | 50.24 ms | 47.93 ms | 586.3 MB | 1.6× slower vs CPU |

On Apple Silicon at batch size 1, **SpireNet CPU is 1.6–2.0× faster than MPS**, uses roughly **190 MB less RSS**, and leaves GPU resources untouched for Slay the Spire 2. End-to-end localhost TCP framing adds less than `1 ms`; C# `SpireNetObs` frame encoding inside the game process is not included in the offline benchmark.

## Quick start

1. **Download**: Get `SpireVisor-Windows-x64-Setup.exe` (Windows x64) or `SpireVisor-macOS-arm64.zip` containing `Spire Visor.app` (Apple Silicon macOS) from [Releases](https://github.com/spire-visor/spire-visor/releases/latest).
2. **Install the bridge**: Close Slay the Spire 2, open **Spire Visor**, and select **Settings → Install / Update Bridge in Steam Game**. Restart the game and accept the mod prompt.
3. **Optional setup**:
   - **SpireNet v2.2**: Select **SpireNet (High-WR v2.2)** in **Settings → RL Engine** and download character `.pt` checkpoints (or reuse an existing SpireAdvisor models folder).
   - **Manual LLM explanations**: Add an API key (`OpenAI`, `Anthropic`, `DeepSeek`, or `Z.AI`) in **Settings → AI** and enable **Manual AI Explanation**.

**Paths and migration**
- RL weights live in `~/Library/Application Support/spire-visor/models/` (macOS) or `%APPDATA%\spire-visor\models\` (Windows). Runtime bridge snapshots and IPC port files live in `~/.spire-visor/`.
- Upgrading from `Spirepilot` or `Spiresmith`: on first launch, Spire Visor imports previous settings and API keys automatically, and installing `SpireVisorBridge` removes owned legacy `SpirepilotBridge` / `SpiresmithBridge` folders.
- Custom Steam path: set `SPIRE_VISOR_GAME_DIR` to your Slay the Spire 2 install directory.

## In-game shortcuts

Hold <kbd>Alt</kbd>+<kbd>Shift</kbd> on Windows or <kbd>Option</kbd>+<kbd>Shift</kbd> on macOS while Slay the Spire 2 is focused:

| Key | Action |
| --- | --- |
| <kbd>R</kbd> | Request or cancel manual AI explanation |
| <kbd>T</kbd> | Toggle alternative combat line or cycle map routes |
| <kbd>D</kbd> | Toggle detailed breakdown drawer (cycles pages) |
| <kbd>V</kbd> | Toggle unified Deck Inspector (solo and co-op teammates) |
| <kbd>G</kbd> | Show or hide the in-game guide overlay |
| <kbd>M</kbd> | Preview multiplayer party bar in solo combat |

## Architecture

![Spire Visor architecture connecting Slay the Spire 2 C# bridge, Rust desktop app, local RL engines, Spire Codex, and manual LLM](docs/images/architecture.svg)

## Build from source

```sh
cargo run --release --locked
```

- **Toolchains**: MSVC Rust + Windows SDK on Windows x64; standard Rust toolchain + Xcode Command Line Tools on Apple Silicon macOS.
- **Bridge mod**: `python3 mods/SpireVisorBridge/build.py "/path/to/Slay the Spire 2"` (requires .NET SDK).
- **Packaging**: `python3 scripts/package-native.py` with Python 3.11+ (Windows installer requires NSIS 3).
- **Releases**: Pushing a bumped `Cargo.toml` version to `main` builds Windows and macOS packages via GitHub Actions and publishes a versioned release with `latest.json` and `SHA256SUMS.txt`.

<details>
<summary>Project directory structure</summary>

| Area | Location |
| --- | --- |
| Game type readers and IL inspection | `mods/SpireVisorBridge/src/Readers/` |
| Bridge entrypoint, TCP/file IPC, SpireNetObs host | `mods/SpireVisorBridge/src/Core/`, `src/SpireNetObs/` |
| In-game HUD views, top-bar win rate, combat dock, deck modal, 9-patch skins | `mods/SpireVisorBridge/src/{Views,Combat,Modal,Widgets,Theme}/` |
| Local RL engines (`Spire Mentor` and `SpireNet v2.2`), adapter, sidecar, weight sync | `src/rl/` |
| Game detection, PCK art loader, IPC server, auto-updater | `src/platform/` |
| Bridge ↔ HUD protocol and formatting | `src/protocol/` |
| Coach orchestration, map analysis, Codex stats, tier packs, manual LLM | `src/coach/` |
| Desktop UI (live view, rewards, metrics, settings, live logs) | `src/desktop/` |

</details>

## Documentation

- [한국어 README](docs/README.ko.md)
- [Usage, AI setup, and data migration (Korean)](docs/llm-guide-setup.md)
- [Game update and playtest procedure (Korean)](docs/playtest-overlay-plan.md)
- [Offline replay and package smoke verification (Korean)](docs/coach-evaluation.md)
