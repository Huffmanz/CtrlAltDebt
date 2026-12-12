# 03: Live CPU and RAM value on Windows

**What to build:** Open the same desktop monitor on x64 Windows and get the same live-value experience with Windows process data.

**Blocked by:** 01 — Live CPU and RAM value on Mac

**Status:** ready-for-human

- [ ] The x64 Windows build lists real processes, shows raw CPU and RAM alongside USD values, and accepts manual prices.
- [x] CPU is normalized and smoothed the same way as on Mac. Unavailable readings and partial values display consistently, including when process access is limited.
- [ ] The Mac and Windows collection paths feed shared valuation and ranking behavior. Verify the feature with a real x64 Windows run and controlled application-state inputs.

## Verification

The Windows collector and macOS collector feed the same monitor and desktop UI. Windows uses the process creation time and cumulative kernel and user times, normalized across all active processor groups. RAM uses the private working set when available. The ≈ marker identifies a working set that may include shared pages. A denied query leaves the affected readings unavailable.

Controlled monitor tests passed on Apple silicon, including access loss and recovery. The x64 Windows MSVC target passed type checking. The x64 Windows LLVM build linked the GUI and test executables. A native Windows session was unavailable, so the runtime checks remain open.

On x64 Windows, run `cargo test --all-targets` to include `live_monitor_prices_the_current_windows_process`. Open the desktop build as a standard user. Check that a known running process has a name, PID and RAM, then a CPU reading after the second sample. Change each manual price and clear each in turn. Verify the corresponding USD column and ranking heading update while raw readings remain visible. Check that inaccessible processes retain their rows with dashes and partial estimates where applicable.
