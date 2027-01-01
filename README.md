<p align="center"><img src="docs/images/banner.svg" width="100%" alt="Rusty Zones: Plan meetings across time zones and clock changes"></p>
<h1 align="center"><img src="docs/images/icon.svg" width="40" height="40" align="middle" alt=""> Rusty Zones</h1>
<p align="center">
  <a href="https://github.com/rusty-win-tools/Zones/actions/workflows/windows.yml"><img src="https://github.com/rusty-win-tools/Zones/actions/workflows/windows.yml/badge.svg?branch=main" alt="Windows CI and release"></a>
  <a href="https://github.com/rusty-win-tools/Zones/actions/workflows/security.yml"><img src="https://github.com/rusty-win-tools/Zones/actions/workflows/security.yml/badge.svg?branch=main" alt="Repository security"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue" alt="MIT license"></a>
</p>
<p align="center"><a href="#windows-downloads">Install</a> &middot; <a href="#plan-a-meeting">Plan a meeting</a> &middot; <a href="#build-and-test">Build</a> &middot; <a href="https://github.com/rusty-win-tools/Zones/blob/main/docs/images/icon.ico?raw=true">Windows icon</a></p>

Zones compares future meeting times across up to 16 cities without an account or a network connection.

## Windows downloads

Choose the download that matches **Settings > System > About > System type**. No GitHub account is required.

| Your PC | Installer | Portable |
| --- | --- | --- |
| Intel or AMD (x64) | [Install x64](https://github.com/rusty-win-tools/Zones/releases/latest/download/Zones-windows-x64.msi) | [x64 ZIP](https://github.com/rusty-win-tools/Zones/releases/latest/download/Zones-windows-x64.zip) |
| Windows on Arm (ARM64) | [Install ARM64](https://github.com/rusty-win-tools/Zones/releases/latest/download/Zones-windows-arm64.msi) | [ARM64 ZIP](https://github.com/rusty-win-tools/Zones/releases/latest/download/Zones-windows-arm64.zip) |

- **Installer:** Close the app before updating. Run the MSI, then open **Rusty Zones** from Start. It installs for your account only. Uninstall in **Settings > Apps** without removing your data or portable copies.
- **Portable:** Extract the **entire ZIP** into a new folder and run `Zones.exe`. Keep `rusty-zones-engine.exe`, the runtime, resources and subfolders together.

Both formats contain the WinUI 3 app, its local Rust engine, .NET and the Windows App SDK.
`Zones.exe` alone is not a portable copy. To check the download in PowerShell, run
`Get-FileHash .\Zones-windows-x64.msi -Algorithm SHA256`, replacing the filename with your MSI or ZIP.
Compare the hash with the entry in [SHA256SUMS.txt](https://github.com/rusty-win-tools/Zones/releases/latest/download/SHA256SUMS.txt) from the same release.

## Plan a meeting

1. **Cities** starts with the Windows time zone when it can be mapped to IANA (UTC otherwise). Add cities by searching IANA names. For a place not listed, choose a zone with its time rules and change the display name. Set each city's local workdays and hours; an overnight shift belongs to its starting day. `00:00`–`24:00` is a full day.
2. In **Plan**, set the source city, date (`YYYY-MM-DD`), 24-hour time and duration (1–720 elapsed minutes). Changing the source preserves the entered **wall time**, not the instant. Choose one meeting or 2–52 daily, weekly, fortnightly or monthly occurrences. The source clock stays fixed; local dates, offsets and end times are calculated separately for every occurrence.
3. **Find overlap** checks starts on a 15-minute grid for seven days from the selected local time. It offers the first fit on each date where **every minute of every occurrence** fits every city's hours. Select a suggestion to apply it. This checks working hours, not calendars, holidays or attendance. The visual strips sample shifts every 15 minutes; fit checks use minute precision.
4. Use the occurrence picker and clock alerts to inspect offset changes. Nonexistent local times and missing monthly dates (such as February 31) are flagged, never silently shifted. For ambiguous source times, choose **Earlier** or **Later** to resolve repeated hours for the series. Converted times show their offsets and any clock change during a meeting.
5. **Share** previews the full series with city names, zones, local times, UTC starts and warnings. Copy it or save a new UTF-8 `.txt` file. Unresolved occurrences explicitly say **NOT SCHEDULED**. No invitations are sent.

**Shortcuts:** Ctrl+N add city · Ctrl+F focus zone search while choosing · Ctrl+R find overlap · Ctrl+E share · Ctrl+B toggle sidebar.

## Data and limits

Valid planner settings and city hours save locally in `%LOCALAPPDATA%\Rusty\Zones.WinUI\planner.json`. Appearance is stored alongside it. Exports and clipboard copies happen only on request. The bundled `chrono-tz` IANA database works offline; its version appears in Cities and exports. Dates are supported from 1970 through 2099. Governments may change future rules; update the app to refresh the database. The app does not sync calendars or look up locations online.

## App updates

**App updates > Check for updates** compares this copy with the latest stable release on GitHub.
Turn on **Check automatically** for daily checks while the app is open and an in-app notice for each new version.
Checks are optional and off by default. They request only this app's public release address, never upload
your files or install anything. Check preferences and results are saved locally.

## Worksets and offline guide

Open **Worksets** from the sidebar or press **Ctrl+Alt+J**. Search page names,
saved worksets and the built-in guide. Press Enter to open the first matching page.
Choose **Build**, add pages in the order you use them, rearrange the steps and
save a named workset. Reopen it under **Saved** and choose a step to go there.
Press **Ctrl+Alt+J** again to pick up at the next step. A step changes the view;
it never automatically runs a command. Up to 24 worksets are stored locally in
`worksets.txt` alongside appearance settings.

## WinUI 3 and local builds

The Windows downloads use WinUI 3 and a local Rust engine. Settings and
Worksets live in `%LOCALAPPDATA%\Rusty\Zones.WinUI`, separate from the classic app.

For a framework-dependent build, use the .NET 10 SDK, Windows App Runtime 2, stable Rust
for MSVC, Visual C++ tools and the Windows SDK:

```powershell
dotnet build .\winui\RustyZones.csproj -c Release -r win-x64 -p:Platform=x64
cargo test --locked --release --manifest-path .\winui\engine\Cargo.toml
```

Open `Zones.exe` in the build output. Keep `rusty-zones-engine.exe` and
the other output files beside it. Press **Ctrl+Alt+J** for Worksets and help.

For a self-contained build, run `.\release.ps1` from the repository root.
It checks the Rust engine, publishes the WinUI project and verifies the ZIP
under `dist`. The root Cargo project also contains the classic interface.
GitHub Actions builds x64 and ARM64, checks the installers against the ZIPs,
and publishes both formats and checksums only for the PR merge at the tip of `main`.

## Build and test

Use stable Rust (MSVC), Visual Studio C++ build tools and the Windows SDK on Windows. From the repository, run `cargo test --locked` and `cargo clippy --all-targets --locked -- -D warnings`. Tests use synthetic dates and city settings. `.\release.ps1` creates a native release under `dist`; pass `-Architecture arm64` or `-Architecture x64` with the matching toolchain installed.

### Build the Windows installer

From the repository root in PowerShell 7.3 or later, with the .NET 10 SDK:

```powershell
.\release.ps1 -Architecture x64
.\installer\build.ps1 -Architecture x64
```

Use `arm64` in both commands for Windows on Arm. The installer script restores WiX 5.0.2
in a temporary folder and checks every installed file against the ZIP before writing
the MSI to `dist`.
