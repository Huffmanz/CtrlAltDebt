# 01: Live CPU and RAM value on Mac

**What to build:** Open Ctrl Alt Debt on Apple silicon and rank running processes by live value using editable CPU and RAM prices.

**Blocked by:** None (can start immediately)

**Status:** resolved

- [x] The Rust desktop app lists real running processes with raw CPU and RAM readings and USD estimates. The default sort is live value.
- [x] CPU updates from one-second samples, normalized to total logical CPU capacity and averaged over a rolling five-second window. CPU is unavailable until a valid sample exists, and a reused PID does not inherit the previous process's readings.
- [x] RAM uses the latest reading and an effective price per unit of capacity. Calculations use consistent units and round only for display.
- [x] Editing a component price updates the visible estimates. A machine-wide missing price changes the ranking heading to the priced resource. An individually incomplete row is marked partial and sorts below complete rows.
- [x] Observable ranking, valuation, and missing data behavior are covered through the application state that feeds the UI.
