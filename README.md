![Rusty Zones](docs/images/banner.svg)

# Zones

[Download the latest Windows build](https://github.com/rusty-win-tools/Zones/releases/latest)

Zones compares future meeting times across up to 16 cities without an account or a network connection.

## Plan a meeting

1. **Cities** starts with the Windows time zone when it can be mapped to IANA (UTC otherwise). Add cities by searching IANA names. For a place not listed, choose a zone with its time rules and change the display name. Set each city's local workdays and hours; an overnight shift belongs to its starting day. `00:00`–`24:00` is a full day.
2. In **Plan**, set the source city, date (`YYYY-MM-DD`), 24-hour time and duration (1–720 elapsed minutes). Changing the source preserves the entered **wall time**, not the instant. Choose one meeting or 2–52 daily, weekly, fortnightly or monthly occurrences. The source clock stays fixed; local dates, offsets and end times are calculated separately for every occurrence.
3. **Find overlap** checks starts on a 15-minute grid for seven days from the selected local time. It offers the first fit on each date where **every minute of every occurrence** fits every city's hours. Select a suggestion to apply it. This checks working hours, not calendars, holidays or attendance. The visual strips sample shifts every 15 minutes; fit checks use minute precision.
4. Use the occurrence picker and clock alerts to inspect offset changes. Nonexistent local times and missing monthly dates (such as February 31) are flagged, never silently shifted. For ambiguous source times, choose **Earlier** or **Later** to resolve repeated hours for the series. Converted times show their offsets and any clock change during a meeting.
5. **Share** previews the full series with city names, zones, local times, UTC starts and warnings. Copy it or save a new UTF-8 `.txt` file. Unresolved occurrences explicitly say **NOT SCHEDULED**. No invitations are sent.

**Shortcuts:** Ctrl+N add city · Ctrl+F focus zone search while choosing · Ctrl+R find overlap · Ctrl+E share · Ctrl+B toggle sidebar.

## Data and limits

Valid planner settings and city hours save locally in `%LOCALAPPDATA%\Zones\planner.json`. Appearance is stored alongside it. Exports and clipboard copies happen only on request. The bundled `chrono-tz` IANA database works offline; its version appears in Cities and exports. Dates are supported from 1970 through 2099. Governments may change future rules; update the app to refresh the database. The app does not sync calendars or look up locations online.

## Build and test

Use stable Rust (MSVC), Visual Studio C++ build tools and the Windows SDK on Windows. From the repository, run `cargo test --locked` and `cargo clippy --all-targets --locked -- -D warnings`. Tests use synthetic dates and city settings. `.\release.ps1` creates a native release under `dist`; pass `-Architecture arm64` or `-Architecture x64` with the matching toolchain installed.
