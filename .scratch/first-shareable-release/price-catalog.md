# CPU and RAM catalog

Issue 02 still blocks production prices. Leave `CTRL_ALT_DEBT_CATALOG_URL` unset at build time until a licensed source permits redistribution of the catalog, derived estimates and indefinite offline retention. Without a URL the app makes no requests. It can read existing quotes and accept manual prices.

An approved build can set this variable to a public HTTPS URL at compile time. The desktop downloads the same JSON for everyone with the system curl. Use a direct response under 8 MiB without credentials or redirects. Hardware matching runs locally.

The root object has one key, `US-USD`, containing an array of offers. Each offer has a `source` display name, `retrieved` (original Unix seconds UTC), `hardware` (the target machine or component) and `price`. The JSON types follow Serde's externally tagged enums in src/prices.rs. See tests/prices.rs for synthetic examples.

- For Windows, use trimmed CIM CPU manufacturer and name or a uniform kit of identical modules. Use SMBIOSMemoryType, Speed and FormFactor codes and rated whole GB per module. Replacement USD covers the entire kit.
- For Apple silicon, match the system profiler model identifier, part number (variant), chip, CPU and GPU counts, SSD model and installed RAM. An upgrade includes both configuration prices and capacities. The catalog publisher must verify adjacent configurations from the same seller and observation window, with identical condition, discounts and all other options including networking. Omit ambiguous variants.
- Publish only available new offers. Comparable CPU mappings require review for the specific target and must name the substitute. Never quote the full computer as the CPU.

The client stores only matched offers in CtrlAltDebt/us-prices.json under Application Support or LocalAppData. A catalog refresh never changes a quote's original timestamp.
