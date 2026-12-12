<p align="center">
  <img src="src/wallet.svg" width="180" alt="A little wallet running away with a dollar bill">
</p>

<h1 align="center">Ctrl Alt Debt</h1>

<p align="center">
  A task manager that tells you what your apps are costing you in hardware.<br>
  Nobody's billing you. But if they were…
</p>

![Ctrl Alt Debt ranking running apps by the dollar value of the CPU and RAM they occupy](docs/screenshot.png)

Ctrl Alt Debt is a read-only desktop task manager for Apple silicon Macs and x64 Windows PCs. It ranks running apps by the dollar value of the hardware they occupy right now: a share of your CPU's replacement price, plus the RAM they hold at the going rate per gigabyte. Prices are current U.S. prices in USD.

The figure is a snapshot, not a bill. It answers "how much of my computer is this app using, in dollars?"

## What you get

- **A running tab.** The live value of everything you have open, rolling like an odometer as it changes every second.
- **Apps, not processes.** Helpers are grouped under the app they belong to. Click a row to see the processes, the CPU and RAM math behind each number, and a one-minute trend.
- **Storage value.** Install folders are found automatically where ownership is clear, measured, and priced using the drive they live on. You can assign folders yourself for anything it can't match. Rank by live value, storage value, or both combined.
- **Badges.** BIG SPENDER, SURGE, HOARDER, REGULAR and FREELOADER go to whichever apps currently deserve them.
- **A wallet with feelings.** It sweats when the tab climbs and relaxes when it drops.
- **Prices you can check and change.** Every quote shows its source and date. Override CPU, RAM or drive prices whenever you like.

## How the numbers work

| Resource | Measured as | Valued as |
| --- | --- | --- |
| CPU | The app's share of all logical cores, averaged over 5 seconds | CPU replacement price × share |
| RAM | Physical footprint on macOS, private working set on Windows | GB in use × RAM price per GB |
| Storage | Bytes in the app's install folders (no saves, caches or personal files) | Bytes on each drive × that drive's price per GB |

Live value is CPU + RAM. Combined value adds storage.

On Macs, memory and storage are soldered in, so the price per GB comes from the difference between two configurations of the same model. For example, if an extra 16 GB costs $160, RAM is worth $10/GB. When there's no exact match, the app uses a clearly labeled comparable part. If a measurement or price is missing, the estimate is marked partial and the raw usage stays visible.

## Privacy

There's no account and no API key. App names, process names and usage never leave your computer. The only network traffic is downloading public price lists. The last good prices are cached, so the app works offline:

- macOS: `~/Library/Application Support/CtrlAltDebt/us-prices.json`
- Windows: `%LOCALAPPDATA%\CtrlAltDebt\us-prices.json`

## Running it

You need [Rust](https://rustup.rs) 1.88 or later.

```sh
git clone https://github.com/Huffmanz/CtrlAltDebt.git
cd CtrlAltDebt
cargo run --release
```

Run the tests with `cargo test`.

### Packaged builds

`packaging/package.sh` builds an ad-hoc signed Apple silicon `.app` and a self-contained x64 Windows folder into `target/dist`. Run it on an Apple silicon Mac with `LLVM_MINGW` pointing at an extracted [llvm-mingw](https://github.com/mstorsjo/llvm-mingw) release:

```sh
LLVM_MINGW=~/llvm-mingw ./packaging/package.sh
```

The builds aren't notarized or signed. On macOS, allow the app under System Settings › Privacy & Security › Open Anyway. On Windows, choose More info › Run anyway when SmartScreen appears. Windows needs Windows 10 version 1803 or later and an OpenGL 2.0 driver.

## Project layout

| Path | What's there |
| --- | --- |
| `src/lib.rs` | Sampling, app grouping, pricing and ranking |
| `src/macos.rs`, `src/windows.rs` | Per-platform process and memory readings |
| `src/storage.rs` | Install folder discovery and footprint scans |
| `src/prices.rs`, `src/pricify.rs`, `src/catalog.rs` | Price quotes, matching and background refresh |
| `src/main.rs`, `src/theme.rs` | The egui interface |
| `src/badges.rs`, `src/history.rs` | Badges and the rolling minute of history behind them |
| `catalog/` | Static price catalog published by the weekly workflow |

## Price sources

CPU, RAM and drive prices adapt [Pricify](https://pricify.ai/) weekly releases ([pricify-ai/pc-hardware-prices](https://github.com/pricify-ai/pc-hardware-prices)), licensed under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). They're converted to per-unit rates and matched to your hardware. Mac memory and storage upgrade rates use a dated Insight U.S. price list.
