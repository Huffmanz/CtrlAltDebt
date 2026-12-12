Ctrl Alt Debt @VERSION@ (@COMMIT@)

A read-only task manager that estimates the U.S. replacement value of the
CPU, RAM and storage each running app occupies. No account or API key is
needed. Process names, app names and usage stay on this computer. Only
public price lists are downloaded.

macOS (Apple silicon)
  Move "Ctrl Alt Debt.app" to Applications and open it. The build is not
  notarized. If macOS blocks it, open System Settings > Privacy & Security
  and choose Open Anyway, then open the app again.

Windows (x64, Windows 10 version 1803 or later)
  Extract the folder and run Ctrl Alt Debt.exe. The build is not signed. If
  SmartScreen appears, choose More info > Run anyway. A graphics driver with
  OpenGL 2.0 or later is required.

Prices
  Quotes are cached in CtrlAltDebt/us-prices.json under
  ~/Library/Application Support (macOS) or %LOCALAPPDATA% (Windows). The last
  successful prices stay available offline.

Attribution
  Hardware prices adapt Pricify weekly releases (https://pricify.ai/,
  https://github.com/pricify-ai/pc-hardware-prices), licensed under CC BY 4.0
  (https://creativecommons.org/licenses/by/4.0/). Prices are converted to
  per-unit rates and matched to local hardware. Mac storage and memory upgrade
  rates use a dated Insight US price list.
