<div align="center">

<p>
  <b>English</b> · <a href="docs/README.ko.md">한국어</a>
</p>

![Spire Visor — Real-Time RL Coach & In-Game HUD for Slay the Spire 2](docs/images/banner.webp)

<br>

[![Latest Release](https://img.shields.io/github/v/release/spire-visor/spire-visor?style=flat-square&color=E5B769&labelColor=0D2729&label=Release)](https://github.com/spire-visor/spire-visor/releases/latest)
[![Build](https://img.shields.io/github/actions/workflow/status/spire-visor/spire-visor/build.yml?branch=main&style=flat-square&labelColor=0D2729&label=Build)](https://github.com/spire-visor/spire-visor/actions/workflows/build.yml)
![Platforms](https://img.shields.io/badge/Platform-Windows%20x64%20%7C%20macOS%20arm64-95D5B2?style=flat-square&labelColor=0D2729)
![Stack](https://img.shields.io/badge/Built%20with-Rust%20%2B%20Local%20RL%20%7C%20C%23%20Bridge-7FB7BE?style=flat-square&labelColor=0D2729)

<p>
  <strong>A native Rust + egui desktop run coach and C# in-game HUD overlay for Slay the Spire 2.</strong><br>
  Powered by selectable local RL engines — embedded pure-Rust <strong>Spire Mentor</strong> (~4–7 ms, zero runtime/API cost) and optional <strong>SpireNet v2.2</strong> — for instant recommendations across combat, card rewards, shops, maps, events, ancients, rest sites, upgrades, and multi-select screens, paired with live top-bar win rate, Spire Codex stats, and on-demand manual LLM explanations.
</p>

<p>
  <a href="https://github.com/spire-visor/spire-visor/releases/latest"><b>Download Latest Release</b></a> ·
  <a href="#preview">Preview</a> ·
  <a href="#features">Features</a> ·
  <a href="#local-rl-engines">RL Engines</a> ·
  <a href="#inference-resource-benchmarks">Benchmarks</a> ·
  <a href="#quick-start">Quick Start</a> ·
  <a href="#in-game-shortcuts">Shortcuts</a> ·
  <a href="#build-from-source">Build from Source</a>
</p>

</div>

---

## Preview

### Instant Local RL Turn Plans & On-Demand AI Explanations

As soon as your turn or decision screen opens, your active local RL engine (**Spire Mentor** or **SpireNet v2.2**) evaluates your hand, energy, relics, deck, and enemy intents—highlighting play order, target reticles, live run win-rate estimates, and pick confidence (`RL %`) directly inside the game. Whenever you want to know *why*, click **AI Explain** (or press `Alt/Option + Shift + R`) to request a manual natural-language explanation from your configured LLM.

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
      <sub>Loads card art and relic icons straight from your local game files for live RL recommendations, manual AI explanations, interactive map routing, weight sync, and live logs.</sub>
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
| **Selectable Local RL Engines** | Switch between **Spire Mentor** (embedded pure-Rust **Instinct** neural net + honest **PIMC MCTS** in `Fast` / `Balanced` / `Deep` modes, zero external runtime) and **SpireNet v2.2** (managed local sidecar for high-WR checkpoints, critic value `V`, predicted post-combat HP, and expected floors reached). Strictly read-only with no RNG seed or draw-pile order peeking (`affects_gameplay: false`). |
| **Live Top-Bar Win Rate & Detailed RL Metrics** | Displays a persistent live run win-rate indicator right on the game's top bar, alongside per-option RL confidence, win-rate delta (`ΔWR`), logit gap, and combat projections. |
| **STS2-Native 9-Patch HUD & Multi-Select Picks** | Styled with hand-painted 9-patch panels, compact top-bar integration, unified Deck Inspector (`V`), enemy move-pattern intel, and full `maxSelect` recommendations on non-combat multi-card selection screens. |
| **Co-op Party HUD & Opt-In Non-Combat AI** | Tracks teammate decks, relics, potions, and live HP/block in multiplayer runs. Supports opt-in automatic LLM advice on non-combat co-op screens where solo RL models do not apply. |
| **Manual-Only AI Explanations & One-Click AI Toggle** | LLMs are **never called automatically** in solo play. Press **AI Explain** (`Alt/Option + Shift + R`) for a natural-language breakdown of *why* the RL engine picked its line. Toggle **AI On / AI Off** anytime to hide recommendations while keeping deck/pile trackers, relics, enemy intel, and party overlays active. |
| **Auxiliary Spire Codex Stats & Custom Tiers** | Displays **Spire Codex** public stats (tier, pick/buy rate, observed win rate, win-rate delta) and user-imported custom tier packs alongside RL confidence as secondary reference data. |
| **Auto Weight Sync & In-App Auto-Updater** | Automatically verifies **SHA-256** checksums for `.e2ew` / `.pt` RL weights (with atomic swaps and `.prev` rollback) and checks `spire-visor/spire-visor` releases for one-click in-app app updates. |
| **Low-Latency IPC & Offline Local HUD** | Uses a localhost NDJSON TCP stream with automatic file-polling fallback for near-instant HUD updates, plus a built-in live log viewer in desktop Settings. Even without the desktop app running, the read-only C# bridge keeps pile trackers, co-op HUDs, enemy patterns, and deck inspection active. |

---

## Local RL Engines

| Engine | Runtime & Footprint | Strengths | Weights & Sync |
| --- | --- | --- | --- |
| **Spire Mentor** *(Default · Pure Rust)* | In-process pure Rust (`0% GPU`, `~59–84 MB RSS`, zero Python/ONNX) | Instant ~4–13 ms decisions across combat (`Fast` / `Balanced` / `Deep` PIMC MCTS), rewards, maps, shops, events, rest sites, and upgrades | Auto-synced `.e2ew` weights from `tfriedel/spire-mentor` with SHA-256 verification and `.prev` rollback |
| **SpireNet v2.2** *(Optional · High-WR)* | Managed local Python sidecar (CPU / CUDA / MPS selectable) | High win-rate v2.2 checkpoints with critic value `V`, predicted post-combat HP, expected floors reached, and blended live win rate | Per-character `.pt` downloads from `YuuLuo/spirenet` (SHA-256 verified) or read-only reuse of an existing local SpireAdvisor models folder |

---

## Inference Resource Benchmarks

Measured on **Apple M5 Pro** (18-core CPU, 24 GB RAM, macOS arm64, **Spire Mentor** pure-Rust engine via `cargo test --release --locked -- --ignored benchmark_inference_resources --nocapture`, pure CPU, 0% GPU / 0 MB VRAM):

| Workload / Mode | Mean Latency | p50 | p95 | Process RSS | Notes |
| --- | ---: | ---: | ---: | ---: | --- |
| **Cold Weight Load** (`allchar`, 20 MB `.e2ew`) | **21.7 ms** | — | — | **+49.3 MB** (`8.9 → 58.2 MB`) | One-time load at startup |
| **Card Reward** (`Fast` · Instinct NN) | **3.78 ms** | 3.60 ms | 4.71 ms | 59.1 MB | Single-threaded CPU |
| **Map Routing** (`Fast` · Instinct NN) | **3.69 ms** | 3.54 ms | 4.87 ms | 60.9 MB | Single-threaded CPU |
| **Combat Turn Plan** (`Fast` · Instinct + PV) | **6.76 ms** | 6.72 ms | 6.98 ms | 62.7 MB | Single-threaded CPU |
| **Combat Turn Plan** (`Balanced` · 80-sim PIMC MCTS) | **3.32 ms** | 3.13 ms | 5.28 ms | 70.4 MB | Honest `beliefdraw` search |
| **Combat Turn Plan** (`Deep` · 240-sim PIMC MCTS) | **13.42 ms** | 13.07 ms | 14.98 ms | 84.2 MB | Deeper tactical search |

- **CPU Footprint**: Uses **1 CPU thread** only during a decision (~4–13 ms burst), leaving all remaining cores idle (**0% idle CPU**) so Slay the Spire 2 frame pacing is unaffected.
- **GPU / VRAM**: **0% GPU, 0 MB VRAM** in default Spire Mentor mode (100% pure-Rust CPU inference).
- **Memory**: **~59–63 MB RSS** in default `Fast` mode (~70–84 MB peak RSS with `Balanced`/`Deep` MCTS enabled; OS peak memory footprint **70.6 MB** across all modes).
- **Disk**: **~40 MB** for pretrained `.e2ew` weights (`allchar` 20 MB + `fool-v0114` 20 MB); no Python, CUDA, or ONNX dependencies required for default mode.

---

## Quick Start

### 1. Download

| Platform | Package |
| --- | --- |
| **Windows x64** | `SpireVisor-Windows-x64-Setup.exe` |
| **Apple Silicon Mac** | `Spire Visor.app` inside `SpireVisor-macOS-arm64.zip` |

> [!NOTE]
> The read-only `SpireVisorBridge` DLL and manifest are embedded inside both Windows and macOS executables.  
> RL weights are stored in your app data folder (`~/Library/Application Support/spire-visor/models/` on macOS, `%APPDATA%\spire-visor\models\` on Windows), while runtime bridge snapshots and IPC port files live in `~/.spire-visor/`.

### 2. Install the Bridge Mod

1. **Close Slay the Spire 2** and launch **Spire Visor**.
2. Open **Settings → Install / Update Bridge in Steam Game**.
3. Restart the game and accept the in-game mod prompt. Connection status appears live in the **Live** tab.

> [!TIP]
> **Upgrading from Spirepilot / Spiresmith?**  
> On first launch, Spire Visor automatically imports your previous `spirepilot` (or `spiresmith`) settings and API keys, and installing `SpireVisorBridge` safely cleans up legacy `SpirepilotBridge` / `SpiresmithBridge` folders.  
> To specify a custom Steam installation folder, set `SPIRE_VISOR_GAME_DIR` to your Slay the Spire 2 directory.

### 3. Configure Optional Manual AI Explanations or SpireNet v2.2

Default **Spire Mentor** local RL recommendations work **out of the box with no API key**.

- **SpireNet v2.2 (Optional)**: Open **Settings → RL Engine**, select **SpireNet (High-WR v2.2)**, download per-character `.pt` checkpoints (or point to an existing SpireAdvisor models directory), and choose CPU/CUDA/MPS.
- **Manual AI Explanations (Optional)**: Open **Settings → AI**, register an API key (`OpenAI`, `Anthropic`, `DeepSeek`, or `Z.AI`), pick an AI profile, and enable **Manual AI Explanation**. See the [Setup & Migration Guide (Korean)](docs/llm-guide-setup.md) for details.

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
    Game["Slay the Spire 2 (Read-Only C# SpireVisorBridge + SpireNetObs)"] <-->|"Low-Latency TCP NDJSON IPC (File Fallback)"| App["Spire Visor Desktop App (Rust + egui)"]
    App <-->|"~4–13 ms Pure-Rust CPU Inference"| Mentor["Embedded Spire Mentor RL (sts2-advisor + sts2-e2e)"]
    App <-->|"Optional Binary TCP Sidecar"| SpireNet["Managed SpireNet v2.2 Server (.pt)"]
    App -.->|"SHA-256 Verified Sync & App Updates"| Releases["GitHub Releases (Weights & Spire Visor)"]
    App -->|"Auxiliary Stats & Tiers"| Codex["Spire Codex API"]
    App -.->|"Manual Button / Hotkey Only (or Opt-In Co-op)"| LLM["User AI Profile (Explain RL / Fallback)"]
    Pck["SlayTheSpire2.pck"] -.->|"Card Art & Relic Icons"| App
```

- **Local RL first**: `src/rl/` runs `sts2-advisor` + `sts2-e2e` locally in pure Rust with `"seedless": true` and unordered draw-pile summaries (`affects_gameplay: false`), or routes read-only `SpireNetObs` packets to the managed local `SpireNet v2.2` sidecar.
- **Spire Codex secondary**: Public pick/win statistics and custom tier packs enrich non-combat screens without overriding RL choices.
- **Manual AI & Auto-Updates**: Solo LLM calls happen strictly when the user clicks **AI Explain** or presses `Alt/Option + Shift + R`. In-app updates verify `latest.json` + SHA-256 checksums before swapping binaries.

---

## Build from Source

```sh
cargo run --release --locked
```

- **Toolchains**: MSVC Rust + Windows SDK on Windows x64; standard Rust toolchain + Xcode Command Line Tools on Apple Silicon macOS.
- **Rebuild Bridge Mod**: `python3 mods/SpireVisorBridge/build.py "/path/to/Slay the Spire 2"` (requires .NET SDK).
- **Reproduce Resource Benchmark**: `cargo test --release --locked -- --ignored benchmark_inference_resources --nocapture`
- **Native Packaging**: Run `python3 scripts/package-native.py` with Python 3.11+. Building the Windows installer requires NSIS 3.
- **Automated Releases**: When both Windows and macOS builds pass on `main`, GitHub Actions publishes a release tagged with the version in `Cargo.toml` alongside `latest.json` and `SHA256SUMS.txt` (existing version tags are preserved).

<details>
<summary><b>Project Directory Structure</b></summary>

<br>

| Area | Location |
| --- | --- |
| Game internal types, screen readers & IL inspection | `mods/SpireVisorBridge/src/Readers/` |
| Bridge entrypoint, TCP/file IPC channel, SpireNetObs host & scene index | `mods/SpireVisorBridge/src/Core/`, `src/SpireNetObs/` |
| In-game HUD views, top-bar win rate, combat dock, deck modal, 9-patch skins & widgets | `mods/SpireVisorBridge/src/{Views,Combat,Modal,Widgets,Theme}/` |
| Local RL engines (`Spire Mentor` & `SpireNet v2.2`), adapter, sidecar & weight sync | `src/rl/` (`mod.rs`, `adapter.rs`, `weights.rs`, `spirenet.rs`, `sidecar.rs`, `spirenet_weights.rs`, `types.rs`) |
| Game installation detection, PCK resources, TCP/file IPC & in-app auto-updater | `src/platform/` (`game.rs`, `art.rs`, `bridge.rs`, `updater.rs`) |
| Bridge ↔ HUD wire protocol & presentation formatting | `src/protocol/` (`hud.rs`, `hud_presentation.rs`, `format.rs`) |
| Coach orchestration, map analyzer, Codex stats, custom tier packs & manual AI | `src/coach/` (`combat/`, `map/`, `remote/`, `workers.rs`, `tier_pack.rs`, etc.) |
| Desktop app UI (live screen, rewards, metrics, settings, live log viewer) | `src/desktop/` (`live/`, `preferences/`, `reward.rs`, `metrics.rs`, `icons.rs`, etc.) |

</details>

---

## Documentation

- [한국어 README](docs/README.ko.md)
- [Usage, AI Setup & Data Migration (Korean)](docs/llm-guide-setup.md)
- [Game Update & Playtest Procedure (Korean)](docs/playtest-overlay-plan.md)
- [Offline Replay & Package Smoke Verification (Korean)](docs/coach-evaluation.md)
