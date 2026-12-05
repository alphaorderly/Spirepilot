<div align="center">

<p>
  <b>English</b> · <a href="docs/README.ko.md">한국어</a>
</p>

![Spirepilot — Real-Time Run Coach & In-Game Overlay for Slay the Spire 2](docs/images/banner.webp)

<br>

[![Latest Release](https://img.shields.io/github/v/release/alphaorderly/Spirepilot?style=flat-square&color=E5B769&labelColor=0D2729&label=Release)](https://github.com/alphaorderly/Spirepilot/releases/latest)
[![Build](https://img.shields.io/github/actions/workflow/status/alphaorderly/Spirepilot/build.yml?branch=main&style=flat-square&labelColor=0D2729&label=Build)](https://github.com/alphaorderly/Spirepilot/actions/workflows/build.yml)
![Platforms](https://img.shields.io/badge/Platform-Windows%20x64%20%7C%20macOS%20arm64-95D5B2?style=flat-square&labelColor=0D2729)
![Stack](https://img.shields.io/badge/Built%20with-Rust%20%2B%20egui%20%7C%20C%23%20Bridge-7FB7BE?style=flat-square&labelColor=0D2729)

<p>
  <strong>A native Rust + egui desktop run coach and C# in-game HUD overlay for Slay the Spire 2.</strong><br>
  Compare combat lines, card rewards, shops, maps, events, ancients, rest sites, and upgrades in real time with Spire Codex stats and optional LLM coaching.
</p>

<p>
  <a href="https://github.com/alphaorderly/Spirepilot/releases/latest"><b>Download Latest Release</b></a> ·
  <a href="#preview">Preview</a> ·
  <a href="#features">Features</a> ·
  <a href="#quick-start">Quick Start</a> ·
  <a href="#in-game-shortcuts">Shortcuts</a> ·
  <a href="#build-from-source">Build from Source</a>
</p>

</div>

---

## Preview

### Live Combat AI Briefing & Target Highlights

Request a **turn briefing** on your turn and Spirepilot evaluates your hand, energy, and enemy intents—highlighting the recommended play order, target reticle, and card roles directly inside the game.

<div align="center">
  <img src="docs/images/demo-combat-ai.webp" alt="Live in-game AI combat combo request and card play demo" width="920">
</div>

<br>

<table>
  <tr>
    <th width="50%">Card Reward Stats · Detail Breakdown → Map Routing</th>
    <th width="50%">Spirepilot Desktop App (Live View · Settings)</th>
  </tr>
  <tr>
    <td align="center">
      <img src="docs/images/demo-reward-map.webp" alt="Card reward AI recommendation, Spire Codex detail breakdown, and map route demo" width="100%">
      <sub>Non-combat screens automatically display Spire Codex stats and AI recommendations (<code>★</code>), while the map draws recommended routes.</sub>
    </td>
    <td align="center">
      <img src="docs/images/demo-desktop-app.webp" alt="Spirepilot desktop app combat briefing, card reward, map graph, and settings tour" width="100%">
      <sub>Loads card art and relic icons straight from your local game files for live briefings, reward comparisons, interactive map routing, and overlay settings.</sub>
    </td>
  </tr>
</table>

### In-Game Overlays by Screen

<table>
  <tr>
    <td width="50%" align="center">
      <img src="docs/images/ingame-combat-lethal.webp" alt="Automatic combat lethal detection overlay" width="100%">
      <br><sub><b>Combat · Auto Lethal Detection</b> — Exact kill line with numbered target highlights (<code>① → ②</code>)</sub>
    </td>
    <td width="50%" align="center">
      <img src="docs/images/ingame-reward.webp" alt="Card reward overlay with Spire Codex stats and AI pick" width="100%">
      <br><sub><b>Card Rewards</b> — Spire Codex tier, pick/win rates, and AI pick highlight (<code>✦</code>)</sub>
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <img src="docs/images/ingame-map.webp" alt="Map route recommendation overlay" width="100%">
      <br><sub><b>Map Routing</b> — Recommended path overlay with elite, rest, and shop counts</sub>
    </td>
    <td width="50%" align="center">
      <img src="docs/images/ingame-event.webp" alt="Event choice stats and AI recommendation overlay" width="100%">
      <br><sub><b>Events &amp; Ancients</b> — Per-option public stats and deck-aware AI reasoning</sub>
    </td>
  </tr>
</table>

---

## Features

| Area | What Spirepilot Does |
| --- | --- |
| **Combat Coach & HUD** | Click **Briefing / Request Line** (or press `R`) on your turn to receive step-by-step card play order and target highlights directly on screen. Includes live incoming damage, block, minimum damage taken, and automatic lethal detection. |
| **Non-Combat Decision Analysis** | Automatically evaluates card rewards, shops, events, ancients, rest sites, card selection, and upgrades as soon as choices appear—combining **Spire Codex** public stats (tier, pick/buy rate, observed win rate, win-rate delta) with deck-aware AI picks (`★`). |
| **Map Path Analysis** | Compares routes from every fork to the boss using your current HP, deck, relics, potions, and gold. Draws the recommended route directly on the in-game map and lets you preview alternate starting paths. |
| **Co-op & Offline Local HUD** | Even before opening or after closing the desktop app, the bridge mod continues showing remaining **draw pile counts**, **co-op teammates' hands, HP, block, and status effects**, shop prices, and upgrade previews. |
| **Bring Your Own AI Profile** | Configure **OpenAI**, **Anthropic**, **DeepSeek**, or **Z.AI** with your own model and API key in Settings. AI coaching is off by default; closing the app expires AI hints while keeping local mod info active. |

---

## Quick Start

### 1. Download

| Platform | Package |
| --- | --- |
| **Windows x64** | `Spirepilot-Windows-x64-Setup.exe` |
| **Apple Silicon Mac** | `Spirepilot.app` inside `Spirepilot-macOS-arm64.zip` |

> [!NOTE]
> The bridge DLL and manifest are embedded inside both Windows and macOS executables.  
> **Bridge 1.4.0 or newer** is required for in-game AI recommendations and shortcuts.

### 2. Install the Bridge Mod

1. **Close Slay the Spire 2** and launch Spirepilot.
2. Open **Settings → Install / Update Bridge in Steam Game**.
3. Restart the game and accept the in-game mod prompt. Connection status appears live in the **Live** tab.

> [!TIP]
> To specify a custom Steam installation folder, set the `SPIREPILOT_GAME_DIR` environment variable to your Slay the Spire 2 directory.

### 3. Configure an AI Profile (Optional)

Real-time AI recommendations require a model profile and API key. Go to **Settings → AI** to select a provider (`OpenAI`, `Anthropic`, `DeepSeek`, or `Z.AI`), choose a model, enter your key, and enable AI recommendations. See the [Setup & Migration Guide (Korean)](docs/llm-guide-setup.md) for detailed usage and migrating legacy Spiresmith settings.

---

## In-Game Shortcuts

While the Slay the Spire 2 window is focused, hold `Alt + Shift` on Windows or `Option + Shift` on macOS together with:

| Key | Action |
| :---: | --- |
| `R` | Request AI combat line / turn briefing on your turn |
| `G` | Toggle the current in-game guide overlay |
| `D` | Toggle detailed reasoning (cycles pages when multi-page) |

---

## Architecture

```mermaid
flowchart LR
    Game["Slay the Spire 2 (C# SpirepilotBridge Mod)"] <-->|"Local IPC (Game State / HUD Guide)"| App["Spirepilot Desktop App (Rust + egui)"]
    App -->|"Public Stats & Tiers"| Codex["Spire Codex API"]
    App -->|"Combat Lines & Choice Analysis"| LLM["User AI Profile (OpenAI / Anthropic / DeepSeek / Z.AI)"]
    Pck["SlayTheSpire2.pck"] -.->|"Card Art & Relic Icons"| App
```

- Public card, relic, and choice statistics are fetched from **Spire Codex**, and AI recommendations consider both the live game state and public statistics.
- Card artwork and relic icons are read directly from your local **Slay the Spire 2** game files.

---

## Build from Source

```sh
cargo run --release --locked
```

- **Toolchains**: MSVC Rust + Windows SDK on Windows x64; standard Rust toolchain + Xcode Command Line Tools on Apple Silicon macOS.
- **Native Packaging**: Run `python scripts/package-native.py` with Python 3.11+. Building the Windows installer requires NSIS 3.
- **Automated Releases**: When both Windows and macOS builds pass on `main`, GitHub Actions publishes a release tagged with the version in `Cargo.toml` (existing versions are kept intact).
- **Bundled Card Snapshot**: Update the bundled English card snapshot during development with `node scripts/update-card-snapshot.cjs` (pass `--release` for release-channel data only).

<details>
<summary><b>Project Directory Structure</b></summary>

<br>

| Area | Location |
| --- | --- |
| Game internal types, screen readers & IL inspection | `mods/SpirepilotBridge/src/Readers/` |
| Bridge entrypoint, IPC channel & scene index | `mods/SpirepilotBridge/src/Core/` |
| In-game HUD views, combat dock, deck modal & widgets | `mods/SpirepilotBridge/src/{Views,Combat,Modal,Widgets,Theme}/` |
| Game installation detection, PCK resources & bridge sync | `src/platform/` (`game.rs`, `art.rs`, `bridge.rs`) |
| Bridge ↔ HUD wire protocol & presentation formatting | `src/protocol/` (`hud.rs`, `hud_presentation.rs`, `format.rs`) |
| Coach engine, combat simulator, map analyzer, stats & AI | `src/coach/` (`combat/`, `map/`, `remote/`, `catalog.rs`, etc.) |
| Desktop app UI (live screen, rewards, metrics, settings) | `src/desktop/` (`live/`, `preferences/`, `reward.rs`, `metrics.rs`, etc.) |

</details>

---

## Documentation

- [한국어 README](docs/README.ko.md)
- [Usage, AI Setup & Data Migration (Korean)](docs/llm-guide-setup.md)
- [Game Update & Playtest Procedure (Korean)](docs/playtest-overlay-plan.md)
- [Offline Replay & Package Smoke Verification (Korean)](docs/coach-evaluation.md)
