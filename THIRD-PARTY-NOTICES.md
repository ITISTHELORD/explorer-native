# Source credits and notices

Explorer Native 0.8.2 is derived from [WinRust](https://github.com/HuhDept/WinRust) by Lemxy and the [WinRust contributors](https://github.com/HuhDept/WinRust/blob/main/CONTRIBUTORS.md).

Copyright (c) 2026 Lemxy. The original [MIT](LICENSE-MIT) and [Apache 2.0](LICENSE-APACHE) texts accompany this source. Explorer Native changes are offered under the same choice of licences.

## Changes in this distribution

The workspace is scoped to the file manager, picker and common code. This distribution includes local modifications for the ribbon, tabs and recovery, navigation, folder views, search, caching, previews, folder sizes and Shell file operations. A separate companion handles drive and optional shortcut events. The file-based mod parser test uses a local example catalogue. Upstream launcher components and a system-wide installer are outside the scope of this distribution.

The 25 icon resources and both licence texts were checked against this [WinRust reference revision](https://github.com/HuhDept/WinRust/tree/adf32f898f7d269e6633189e2aa55e084e3cdb23). Windows supplies Shell imagery at runtime. The sample screenshots show the running app with generated files. Windows, Everything Native and Windhawk are separate projects. Their executables and configuration are not part of this source distribution.

[Cargo dependency inventory](docs/dependencies.md) lists the locked Windows build graph. Review the applicable attribution and redistribution requirements again when preparing binaries.
