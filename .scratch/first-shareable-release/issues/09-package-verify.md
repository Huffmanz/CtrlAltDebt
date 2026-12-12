# 09: Package and verify the first shareable builds

**What to build:** Deliver shareable Apple silicon macOS and x64 Windows builds and verify the first-run experience outside the development machines.

**Blocked by:** 06 — Discover install folders automatically; 08 — Fetch and apply drive prices

**Status:** ready-for-human

- [x] Produce installable or portable builds for the two target architectures.
- [ ] On one Apple silicon Mac and one x64 Windows PC beyond the development machines, a user can open the build and get a useful ranking without creating an account or entering component prices.
- [ ] On both machines, inspect an app's calculation and quote provenance, then reopen offline and confirm the last successful prices remain available.
- [ ] Record the builds, machines, and results. Resolve issues that prevent the agreed first-run checks from passing before marking release verification complete.

## Verification

Run `LLVM_MINGW=<llvm-mingw dir> ./packaging/package.sh` on an Apple silicon Mac. It writes these archives to target/dist with SHA256SUMS. The builds below are from commit ca139f2.

- **CtrlAltDebt-0.1.0-macos-arm64.zip**: an arm64 app bundle with an ad-hoc signature. It links only OS libraries and is not notarized, so Gatekeeper rejects it until the user chooses Open Anyway.
- **CtrlAltDebt-0.1.0-windows-x64.zip**: a release exe cross-built with llvm-mingw for x86_64-pc-windows-gnullvm, with a static runtime. The earlier LLVM build imported libunwind.dll, which a clean PC lacks. The script now fails if the exe imports anything other than Windows system DLLs.
- Both archives include a README with first-launch steps, the cache location and the Pricify CC BY 4.0 attribution.

**Development Mac (Mac16,7, M4 Pro, 24 GB):** We unpacked the Mac archive and launched it with an empty HOME. It detected the hardware and wrote a quote cache. It then ranked 75 apps with CPU, RAM and storage values, with no prices entered. We relaunched it with HTTPS sent to a closed proxy port. The cache was unchanged, and the inspector showed the CPU and RAM calculations and the dated Insight storage-upgrade quote. This does not count toward the checklist because it is a development machine.

**Not yet verified:** the first-run and offline checks on a second Apple silicon Mac and an x64 Windows PC. The Windows exe has not been run anywhere.

**Blocker for the second Mac:** catalog/mac.json covers only the 16-inch M4 Pro (Mac16,7) variants. Any other Apple silicon Mac gets no automatic CPU or RAM price, so it cannot show a useful ranking without manual prices. Add reviewed upgrade pairs and a comparable CPU for the test Mac's model before that check.

**Windows check steps:** use Windows 10 version 1803 or later, because price downloads use the system curl.exe, with an OpenGL 2.0 driver. Run the exe as a standard user and dismiss SmartScreen. Confirm prices appear without input. Open an app's inspector and check the quote source and date. Then disconnect the network, reopen the app and confirm the same dated prices remain.
