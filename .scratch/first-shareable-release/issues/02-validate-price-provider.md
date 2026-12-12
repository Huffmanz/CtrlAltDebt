# 02: Validate a U.S. hardware price provider

**What to build:** Produce a provider decision backed by representative U.S. quotes that the app can use for automatic prices.

**Blocked by:** None (can start immediately)

**Status:** resolved

- [x] Record sources, retrieval dates, and example matches for standalone CPUs, RAM kits, HDDs, SSDs, and integrated Mac hardware. Check same-model upgrade differences for RAM and storage and a comparable CPU quote.
- [x] Document where exact matches, capacity-only upgrade quotes, comparable quotes, or unavailable values are expected.
- [x] Verify the chosen source permits the intended price display and caching and document practical limits for refresh and hardware matching.
- [x] Decide whether direct lookup or a shared price cache is needed. Specify the hardware inputs required and whether any private credentials are involved.
- [x] Record a supported fallback or mark the release dependency unresolved if no provider satisfies the requirements.

## Updated decision — weekly open prices

Use the [Pricify weekly dataset](https://github.com/pricify-ai/pc-hardware-prices) under CC BY 4.0 with attribution and disclosure of changes. See the [catalog notes](../price-catalog.md) for matching, source dates, Mac reference prices, offline use and remaining gaps. The provider restrictions below still apply to the original candidates.

## Original decision — automatic pricing remained blocked

Reject the standard Best Buy Products API terms for this release. The catalog has useful matches, but we cannot rely on permission to display derived values or keep the last quote offline. Apple Store scraping is also out. **No approved fallback.** Issue 07 and, through it, 08 still need a licensed source. Manual prices remain available for development and overrides only.

To unblock, obtain written permission from Best Buy or qualify another feed for non-shopping desktop display, derived estimates, server delivery and offline retention through an indefinite outage. Then reproduce the matches below against authenticated feed responses, including seller, condition, availability and paired Mac options. Public listings alone cannot establish API coverage.

## U.S. quote checks

Retrieved **2026-12-11** (Chicago) from Best Buy U.S. product pages. All amounts are observed one-time USD asking prices. Web snapshots can differ in age and promotions. These examples document matching feasibility only. Do not seed the app with them.

| Exact replacement candidate | Manufacturer part | USD |
| --- | --- | ---: |
| [AMD Ryzen 7 9700X](https://www.bestbuy.com/product/amd-ryzen-7-9700x-8-core-16-thread-3-8-ghz-5-5-ghz-max-boost-socket-am5-unlocked-desktop-processor-silver/JXKQHH5XFW?sb_share_source=PDP) | 100-100001404WOF | $341.00 |
| [Corsair Vengeance DDR5-6000, 2 × 16 GB](https://www.bestbuy.com/product/corsair-vengeance-32gb-2x16gb-ddr5-6000mhz-desktop-memory/6621674) | CMK32GX5M2Y6000Z30 | $643.99 |
| [Seagate IronWolf 8 TB SATA HDD, SKU 10141434](https://www.bestbuy.com/product/hp-14-laptop-intel-n150-processor-4gb-memory-128gb-ufs-pale-rose-gold/J37C5HK7CK) | ST8000VN004 | $329.99 |
| [Samsung 990 PRO 2 TB NVMe SSD](https://www.bestbuy.com/product/samsung-990-pro-2tb-internal-ssd-pcie-gen-4-x4-nvme/6523595) | MZ-V9P2T0B/AM | $409.99 |

Verify the returned model even when a URL looks plausible. The IronWolf page has an unrelated laptop slug. Reject unavailable offers even on exact matches, e.g. the [WD Blue WD40EZAX](https://www.bestbuy.com/product/wd-blue-4tb-pc-internal-hard-drive-for-desktops/9026007) displayed $125.99 but was sold out.

### Capacity-only upgrades

[Apple U.S.](https://www.apple.com/shop/buy-mac/mac-mini) lists these silver Mac mini M6 configurations with the same 12-core CPU and 12-core GPU. Each Best Buy listing showed $100 off.

| Model | Unified RAM | SSD | USD |
| --- | ---: | ---: | ---: |
| [MHQK4LL/A](https://www.bestbuy.com/product/apple-mac-mini-desktop-m6-chip-16gb-memory-256gb-ssd-silver/6566933) | 16 GB | 256 GB | $799 |
| [MHQL4LL/A](https://www.bestbuy.com/product/x/JJGCQYQYY2) | 16 GB | 512 GB | $999 |
| [MHQM4LL/A](https://www.bestbuy.com/product/mac-mini-desktop-apple-m6-chip-with-24gb-memory-and-512gb-ssd-silver/6566936) | 24 GB | 512 GB | $1,199 |

- RAM at 512 GB storage costs ($1,199 − $999) / (24 − 16) = **$25 per GB**.
- Storage at 16 GB RAM costs ($999 − $799) / (512 − 256) = **$0.78125 per GB**.

Use the adjacent pair that includes the installed configuration. Require the same seller, observation window, condition, promotion and all other options including networking. Reject the first-to-last comparison because both capacities change. Retain both inputs and normalize capacity units before applying rates to bytes.

### Comparable CPU

For the [10-core M4 Mac mini](https://browser.geekbench.com/macs/mac-mini-2024-10c-cpu), consider **$341.00, comparable — Ryzen 7 9700X**. The linked Mac and [Ryzen](https://browser.geekbench.com/processors/amd-ryzen-7-9700x) desktop charts reported single/multi-core scores of 3,280/15,286 and 3,007/17,628 respectively. The Ryzen is about 8% lower on one core and 15% higher across cores. This is a rough CPU performance proxy only. The charts reference both Geekbench 6 and 7, so confirm a common benchmark version before approving the mapping. Leave CPU unavailable meanwhile. Do not apply that mapping to the M6 or infer a CPU price from the whole Mac.

## Lookup and refresh constraints

- [Best Buy Products API](https://developer.bestbuy.com/apis) includes historical products and near-real-time pricing. Under the [API terms](https://developer.bestbuy.com/legal) (License Grant, Display of Content, Prohibited Uses), use is tied to sales or offers, attribution is required, and modification and derivative use are restricted. Temporary caching for display performance is capped at **72 hours**. Even a daily check fails the offline requirement on day four. A shared cache cannot extend these rights.
- [Apple website terms](https://www.apple.com/legal/internet-services/terms/site.html) (Your Use of the Site) restrict automated collection. The configurator provides no verified grant for automated price display and persistence.
- If separately licensed, use a **shared price cache** for Best Buy. Registration requires a private developer key that cannot be disclosed to clients. Keep it server-side, batch SKUs and coalesce concurrent requests. The same terms cap Products at 5 calls/second and 50,000/day per key. Back off on quota errors (403). Users need no account or key.
- Send only the relevant hardware fields listed below for U.S. USD lookup. Keep serial numbers, paths, process and app names, and usage local.
  - CPU vendor and full model including suffix, or Mac model identifier and chip/core variant for a reviewed comparable.
  - RAM kit part number, module count and capacity, DDR generation, speed and form factor. A total capacity alone cannot identify a kit.
  - Drive model, HDD/SSD, interface and rated capacity. Never substitute across media types.
  - Integrated hardware requires Mac model, chip, CPU/GPU bins, RAM, SSD and variant options needed to isolate the change.
- Prefer exact new replacements or isolated upgrades. Label reviewed substitutes comparable. If identity, stock or a positive price difference cannot be established and no defensible substitute exists, keep raw readings visible with the price unavailable.
- With retention rights secured, show saved quotes immediately, fetch missing quotes and refresh those older than 24 hours on launch. Refresh Prices requests an immediate check. Preserve the last success on failure with source, USD price, U.S. market, match type and original retrieval time. Serving a cached result must not reset its age. Manual overrides win.
