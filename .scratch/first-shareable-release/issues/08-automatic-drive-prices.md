# 08: Fetch and apply drive prices

**What to build:** See automatic storage estimates for known install folders using prices matched to their HDD or SSD.

**Blocked by:** 05 — Value manually assigned install folders; 07 — Fetch and cache CPU and RAM prices

**Status:** ready-for-human

- [x] Automatically match each relevant drive or built-in storage configuration and use the effective rate for only the bytes attributed to that drive.
- [x] Use same-model capacity upgrade pricing for integrated storage where applicable and label comparable matches. Show the source and date for each price and honor manual overrides.
- [x] Apply cache, refresh, and offline behavior to storage quotes. Clearly mark incomplete storage or combined estimates when a required drive quote is missing.
- [x] Verify a mixed-drive estimate through the app details using controlled scan and quote results.

## Verification

The selected app test prices 100 GB on an HDD and 25 GB on an SSD. With $10 live value, the combined estimate moves from $14 partial to $17 complete. Offline tests cover same-class drives, failed refresh and older responses. A live Apple silicon scan matched the startup volume to the 24 GB RAM comparable. Windows was cross-checked at compile time only.

The default Mac storage reference is historical. Refresh Prices can receive a newer reviewed pair through a configured static catalog. The weekly feed does not publish Mac configurations. See the [coverage notes](../price-catalog.md).
