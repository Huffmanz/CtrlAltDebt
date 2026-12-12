# 06: Discover install folders automatically

**What to build:** Show storage value for recognized app installations without requiring users to select folders.

**Blocked by:** 05 — Value manually assigned install folders

**Status:** ready-for-human

- [x] On both platforms, a recognized app gains a footprint through the existing background scan and valuation flow when ownership is clear.
- [x] Unknown or ambiguous install locations remain unavailable and can be assigned manually. Discovered and manually assigned paths do not double-count the same files.
- [x] An app with known install folders across multiple drives shows the contribution of each drive. Demonstrate recognized and unmatched installs on both platforms.

## Verification

Controlled Mac and Windows snapshots cover recognized installs, ambiguous or excluded locations, and manual assignments. A real directory walk checks overlapping roots. A simulated Windows install spans two drives priced separately. A live Apple silicon run measured five app footprints and produced a storage value with a manual drive price.

Windows discovery requires a product folder matching the executable stem under Program Files, Program Files (x86), or a user's AppData/Local/Programs. The executable can be directly inside that folder or its bin subfolder. Another window owner observed in the same tree prevents automatic attribution for the rest of the session. Mac discovery uses the outer app bundle and skips excluded locations and translocated apps.

Windows x64 has been type-checked. Native Windows verification remains open. Check a dedicated install and an app in a shared folder, then add a manual folder on another drive and confirm the individual contributions in the inspector.
