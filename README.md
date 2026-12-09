<div align="center">

<p>
  <b>English</b> · <a href="docs/README.ko.md">한국어</a>
</p>

![Spire Visor — Real-Time Run Coach & In-Game Overlay for Slay the Spire 2](docs/images/banner.webp)

<br>

[![Latest Release](https://img.shields.io/github/v/release/spire-visor/spire-visor?style=flat-square&color=E5B769&labelColor=0D2729&label=Release)](https://github.com/spire-visor/spire-visor/releases/latest)
[![Build](https://img.shields.io/github/actions/workflow/status/spire-visor/spire-visor/build.yml?branch=main&style=flat-square&labelColor=0D2729&label=Build)](https://github.com/spire-visor/spire-visor/actions/workflows/build.yml)
![Platforms](https://img.shields.io/badge/Platform-Windows%20x64%20%7C%20macOS%20arm64-95D5B2?style=flat-square&labelColor=0D2729)
![Stack](https://img.shields.io/badge/Built%20with-Rust%20%2B%20Spire%20Mentor%20RL%20%7C%20C%23%20Bridge-7FB7BE?style=flat-square&labelColor=0D2729)

<p>
  <strong>A native Rust + egui desktop run coach and C# in-game HUD overlay for Slay the Spire 2.</strong><br>
  Powered by an embedded pure-Rust <strong>Spire Mentor RL</strong> engine for instant (~4–7 ms, zero API cost) offline recommendations across combat, card rewards, shops, maps, events, ancients, rest sites, and upgrades—paired with auxiliary Spire Codex stats and on-demand manual LLM explanations.
</p>

<p>
  <a href="https://github.com/spire-visor/spire-visor/releases/latest"><b>Download Latest Release</b></a> ·
  <a href="#preview">Preview</a> ·
  <a href="#features">Features</a> ·
  <a href="#inference-resource-benchmarks">Benchmarks</a> ·
  <a href="#quick-start">Quick Start</a> ·
  <a href="#in-game-shortcuts">Shortcuts</a> ·
  <a href="#build-from-source">Build from Source</a>
</p>

</div>

---

## Preview

### Instant Local RL Turn Plans & On-Demand AI Explanations

As soon as your turn or decision screen opens, the embedded **Spire Mentor RL** engine evaluates your hand, energy, relics, deck, and enemy intents in milliseconds—highlighting play order, target reticles, and pick confidence (`RL %`) directly inside the game. Whenever you want to know *why*, click **AI Explain** (or press `R`) to request a manual natural-language explanation from your configured LLM.

<div align="center">
  <img src="docs/images/demo-combat-ai.webp" alt="Live in-game RL combat plan and card play overlay demo" width="920">
</div>

<br>

<table>
  <tr>
    <th width="50%">Card Reward RL &amp; Codex Stats → Map Routing</th>
    <th width="50%">Spire Visor Desktop App (Live View · Settings)</th>
  </tr>
  <tr>
    <td align="center">
      <img src="docs/images/demo-reward-map.webp" alt="Card reward RL recommendation, Spire Codex detail breakdown, and map route demo" width="100%">
      <sub>Non-combat screens instantly show local RL picks (<code>RL %</code>) alongside auxiliary Spire Codex stats, while the map highlights recommended paths.</sub>
    </td>
    <td align="center">
      <img src="docs/images/demo-desktop-app.webp" alt="Spire Visor desktop app combat plan, card reward, map graph, and settings tour" width="100%">
      <sub>Loads card art and relic icons straight from your local game files for live RL recommendations, manual AI explanations, interactive map routing, and weight update management.</sub>
    </td>
  </tr>
</table>

### In-Game Overlays by Screen

<table>
  <tr>
    <td width="50%" align="center">
      <img src="docs/images/ingame-combat-lethal.webp" alt="Combat RL turn plan and lethal line overlay" width="100%">
      <br><sub><b>Combat · Instant RL Turn Plan</b> — Sequenced plays, lethal lines, and target highlights (<code>① → ②</code>)</sub>
    </td>
    <td width="50%" align="center">
      <img src="docs/images/ingame-reward.webp" alt="Card reward overlay with RL confidence and Spire Codex stats" width="100%">
      <br><sub><b>Card Rewards</b> — RL confidence/win-rate delta with auxiliary Spire Codex tiers &amp; pick/win rates</sub>
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <img src="docs/images/ingame-map.webp" alt="Map route recommendation overlay" width="100%">
      <br><sub><b>Map Routing</b> — RL-guided path overlay with elite, rest, and shop counts plus in-game route drawing</sub>
    </td>
    <td width="50%" align="center">
      <img src="docs/images/ingame-event.webp" alt="Event and Ancient choice overlay with RL pick and stats" width="100%">
      <br><sub><b>Events &amp; Ancients</b> — Instant RL choice evaluation with per-option public stats and on-demand AI explanations</sub>
    </td>
  </tr>
</table>

---

## Features

| Area | What Spire Visor Does |
| --- | --- |
| **Embedded Local RL Engine (`Spire Mentor`)** | Runs pure-Rust neural network inference (**Instinct**) and optional honest **PIMC MCTS** (`Fast` / `Balanced` / `Deep`) directly in-process with **zero Python/ONNX runtime and zero API cost**. Respects strict no-peek fairness (no RNG seed or draw-pile order peeking). |
| **Manual-Only AI Explanations** | LLMs are **never called automatically**. Press **AI Explain** (or `Alt/Option + Shift + R`) on any combat or non-combat screen to get a natural-language breakdown of *why* the RL engine picked its line (without overriding the RL choice). On RL-unsupported screens (e.g. co-op multiplayer), the same manual button falls back to direct LLM advice. |
| **One-Click AI Recommendations Toggle** | Toggle **AI On / AI Off** directly from the in-game HUD (combat & non-combat) or the desktop Live bar to hide recommendations immediately while keeping deck/pile trackers, relics, enemy intel, and party overlays active. |
| **Auto Weight Updates** | Automatically checks `tfriedel/spire-mentor` releases on startup, verifies **SHA-256** checksums and binary schema compatibility, atomically swaps `.e2ew` weights, and preserves `.prev` backups for safe rollback. |
| **Auxiliary Spire Codex Stats & Custom Tiers** | Displays **Spire Codex** public stats (tier, pick/buy rate, observed win rate, win-rate delta) and user-imported custom tier packs alongside RL confidence as secondary reference data. |
| **Low-Latency IPC & Offline Local HUD** | Uses a localhost NDJSON TCP stream with automatic file-polling fallback for near-instant HUD updates. Even without the desktop app running, the read-only C# bridge mod shows draw/discard/exhaust trackers, co-op teammate HUDs, enemy intent patterns, and deck inspection. |

---

## Inference Resource Benchmarks

Measured on **Apple M5 Pro** (18-core CPU, 24 GB RAM, macOS arm64, `cargo test --release --locked -- --ignored benchmark_inference_resources --nocapture`, pure CPU, 0% GPU / 0 MB VRAM):

| Workload / Mode | Mean Latency | p50 | p95 | Process RSS | Notes |
| --- | ---: | ---: | ---: | ---: | --- |
| **Cold Weight Load** (`allchar`, 20 MB `.e2ew`) | **21.7 ms** | — | — | **+49.3 MB** (`8.9 → 58.2 MB`) | One-time load at startup |
| **Card Reward** (`Fast` · Instinct NN) | **3.78 ms** | 3.60 ms | 4.71 ms | 59.1 MB | Single-threaded CPU |
| **Map Routing** (`Fast` · Instinct NN) | **3.69 ms** | 3.54 ms | 4.87 ms | 60.9 MB | Single-threaded CPU |
| **Combat Turn Plan** (`Fast` · Instinct + PV) | **6.76 ms** | 6.72 ms | 6.98 ms | 62.7 MB | Single-threaded CPU |
| **Combat Turn Plan** (`Balanced` · 80-sim PIMC MCTS) | **3.32 ms** | 3.13 ms | 5.28 ms | 70.4 MB | Honest `beliefdraw` search |
| **Combat Turn Plan** (`Deep` · 240-sim PIMC MCTS) | **13.42 ms** | 13.07 ms | 14.98 ms | 84.2 MB | Deeper tactical search |

- **CPU Footprint**: Uses **1 CPU thread** only during a decision (~4–13 ms burst), leaving all remaining cores idle (**0% idle CPU**) so Slay the Spire 2 frame pacing is unaffected.
- **GPU / VRAM**: **0% GPU, 0 MB VRAM** (100% pure-Rust CPU inference).
- **Memory**: **~59–63 MB RSS** in default `Fast` mode (~70–84 MB peak RSS with `Balanced`/`Deep` MCTS enabled; OS peak memory footprint **70.6 MB** across all modes).
- **Disk**: **~40 MB** for pretrained `.e2ew` weights (`allchar` 20 MB + `fool-v0114` 20 MB); no Python, CUDA, or ONNX dependencies.

---

## Quick Start

### 1. Download

| Platform | Package |
| --- | --- |
| **Windows x64** | `SpireVisor-Windows-x64-Setup.exe` |
| **Apple Silicon Mac** | `Spire Visor.app` inside `SpireVisor-macOS-arm64.zip` |

> [!NOTE]
> The read-only bridge DLL and manifest are embedded inside both Windows and macOS executables.  
> Pretrained RL weights are either bundled or automatically downloaded into `~/.spire-visor/models/` on first launch.

### 2. Install the Bridge Mod

1. **Close Slay the Spire 2** and launch Spire Visor.
2. Open **Settings → Install / Update Bridge in Steam Game**.
3. Restart the game and accept the in-game mod prompt. Connection status appears live in the **Live** tab.

> [!TIP]
> To specify a custom Steam installation folder, set the `SPIRE_VISOR_GAME_DIR` environment variable to your Slay the Spire 2 directory.

### 3. Configure Optional Manual AI Explanations

Local RL recommendations work **out of the box with no API key**.  
If you also want on-demand natural-language explanations (or manual fallback advice on RL-unsupported screens like co-op), go to **Settings → AI**, register an API key (`OpenAI`, `Anthropic`, `DeepSeek`, or `Z.AI`), pick a single AI profile, and enable **Manual AI Explanation**. See the [Setup & Migration Guide (Korean)](docs/llm-guide-setup.md) for details.

---

## In-Game Shortcuts

While the Slay the Spire 2 window is focused, hold `Alt + Shift` on Windows or `Option + Shift` on macOS together with:

| Key | Action |
| :---: | --- |
| `R` | Request / cancel manual **AI Explanation** (all combat & non-combat screens) |
| `T` | Toggle alternative combat line / cycle map routes |
| `D` | Toggle detailed breakdown drawer (cycles pages when multi-page) |
| `V` | Toggle unified Deck Inspector (my deck & co-op teammates) |
| `G` | Toggle the current in-game guide overlay |
| `M` | Preview multiplayer party bar in solo combat |

---

## Architecture

```mermaid
flowchart LR
    Game["Slay the Spire 2 (Read-Only C# SpireVisorBridge)"] <-->|"Low-Latency TCP NDJSON IPC (File Fallback)"| App["Spire Visor Desktop App (Rust + egui)"]
    App <-->|"~4–13 ms Local Inference (0% GPU)"| RL["Embedded Spire Mentor RL (sts2-advisor + sts2-e2e)"]
    App -.->|"Auto Weight Sync (SHA-256 Verified)"| Weights["spire-mentor Releases (.e2ew)"]
    App -->|"Auxiliary Stats & Tiers"| Codex["Spire Codex API"]
    App -.->|"Manual Button / Hotkey Only"| LLM["User AI Profile (Explain RL / Fallback)"]
    Pck["SlayTheSpire2.pck"] -.->|"Card Art & Relic Icons"| App
```

- **Local RL first**: `src/rl/` runs `sts2-advisor` + `sts2-e2e` locally in pure Rust with `"seedless": true` and unordered draw-pile summaries (`affects_gameplay: false`).
- **Spire Codex secondary**: Public pick/win statistics and custom tier packs enrich non-combat screens without overriding RL choices.
- **Manual AI**: LLM calls happen strictly when the user clicks **AI Explain** or presses `Alt/Option + Shift + R`.

---

## Build from Source

```sh
cargo run --release --locked
```

- **Toolchains**: MSVC Rust + Windows SDK on Windows x64; standard Rust toolchain + Xcode Command Line Tools on Apple Silicon macOS.
- **Reproduce Resource Benchmark**: `cargo test --release --locked -- --ignored benchmark_inference_resources --nocapture`
- **Native Packaging**: Run `python3 scripts/package-native.py` with Python 3.11+. Building the Windows installer requires NSIS 3.
- **Automated Releases**: When both Windows and macOS builds pass on `main`, GitHub Actions publishes a release tagged with the version in `Cargo.toml` (existing versions are kept intact).

<details>
<summary><b>Project Directory Structure</b></summary>

<br>

| Area | Location |
| --- | --- |
| Game internal types, screen readers & IL inspection | `mods/SpireVisorBridge/src/Readers/` |
| Bridge entrypoint, TCP/file IPC channel & scene index | `mods/SpireVisorBridge/src/Core/` |
| In-game HUD views, combat dock, deck modal & widgets | `mods/SpireVisorBridge/src/{Views,Combat,Modal,Widgets,Theme}/` |
| Embedded Spire Mentor RL engine, adapter & weight updater | `src/rl/` (`mod.rs`, `adapter.rs`, `weights.rs`, `types.rs`) |
| Game installation detection, PCK resources & TCP/file IPC | `src/platform/` (`game.rs`, `art.rs`, `bridge.rs`) |
| Bridge ↔ HUD wire protocol & presentation formatting | `src/protocol/` (`hud.rs`, `hud_presentation.rs`, `format.rs`) |
| Coach orchestration, map analyzer, Codex stats & manual AI | `src/coach/` (`combat/`, `map/`, `remote/`, `workers.rs`, etc.) |
| Desktop app UI (live screen, rewards, metrics, settings) | `src/desktop/` (`live/`, `preferences/`, `reward.rs`, `metrics.rs`, etc.) |

</details>

---

## Documentation

- [한국어 README](docs/README.ko.md)
- [Usage, AI Setup & Data Migration (Korean)](docs/llm-guide-setup.md)
- [Game Update & Playtest Procedure (Korean)](docs/playtest-overlay-plan.md)
- [Offline Replay & Package Smoke Verification (Korean)](docs/coach-evaluation.md)
