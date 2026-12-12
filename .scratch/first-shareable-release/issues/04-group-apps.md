# 04: Group running apps and inspect their usage

**What to build:** See a ranked app table on both platforms and inspect the processes and readings behind each row.

**Blocked by:** 03 — Live CPU and RAM value on Windows

**Status:** ready-for-human

- [x] Identifiable helper processes contribute once to their owner's row. Expand a row to see its processes, and open a separate view for system and unmatched processes.
- [x] Filter running apps by name. A selected row and its details remain readable while other apps reorder.
- [x] Show the CPU and RAM calculations, inputs, and effective prices. Prefer attributable physical memory and label summed resident memory as approximate.
- [x] Cover grouping, unmatched processes, approximate memory, and stable selection through observable application state.

## Verification

All 12 application-state tests passed on Apple silicon. A live Mac snapshot accounted for every process across the two views. The Windows x64 MSVC target passed static checks and the LLVM build linked the desktop app and tests. Native Windows execution remains unverified.

Mac groups use the outer app bundle. Windows groups use visible window owners, matching executable paths and identifiable same-directory helpers with a verified parent chain. Background apps without a recognized owner appear in System & unmatched.

On Windows, expand a browser, check its PIDs and calculations, then filter by name and watch the selection during changes in rank. Check System & unmatched for restricted processes and verify that resident-memory fallback is marked approximate when present.
