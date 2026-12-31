# Setup and integration

[Explorer Native](../README.md) · [Timing procedure](benchmarks.md)

## Try a separate window

Start the release build on a sample folder. If the Windows Documents folder is redirected, choose a path you know exists.

~~~powershell
$folder = [Environment]::GetFolderPath('MyDocuments')
if (!$folder -or !(Test-Path -LiteralPath $folder -PathType Container)) { throw 'Choose an existing folder first.' }
.\target\release\rust-explorer.exe --new-window $folder
~~~

Type a file name or press Ctrl+F. Use **Clear** to return to the folder. The result count may appear before thumbnails and folder sizes have settled. Check a copied path in a sample folder before relying on file selection in another application.

## Optional helper

The listener is a separate 0.8.1 package. Build it only if you want to test integration. The following commands assume the default Cargo output directories and a new destination folder.

~~~powershell
$helper = 'plugins/rust-explorer/drive-listener'
cargo build --locked --release --manifest-path "$helper/Cargo.toml"
New-Item -ItemType Directory -Path .\portable -ErrorAction Stop | Out-Null
Copy-Item -LiteralPath .\target\release\rust-explorer.exe -Destination '.\portable\Explorer Native.exe'
Copy-Item -LiteralPath "$helper/target/release/native-drives.exe" -Destination '.\portable\Explorer Native Drives.exe'
~~~

The two files need those names in the same folder. Launch one mode at a time. Building the helper does not enable it or create a login entry.

| Argument to Explorer Native Drives.exe | Behaviour |
| --- | --- |
| No argument | Listens for new removable volumes. Windows AutoPlay may independently open another window. |
| `--shortcuts` | Also handles Win+E. |
| `--integrate` | Adds handling for compatible file-location requests. |
| `--integrate-folders` | Also considers newly opened ordinary Windows Explorer folder windows. |

The opt-in integration checks newly opened windows and can close a matching new Windows Explorer window after Native confirms the destination. A window may flash. Some programs use their own dialogs or explicitly require Windows Explorer. The helper is an optional process. To stop it, exit that helper in Task Manager. Remove a Startup shortcut if you created one. No registry edit is part of these build steps.

## Search, styling and local state

- Everything Native can supply indexed results and folder sizes. Check its indexing status if sizes are missing. It is a separate download.
- Windhawk File Operation Styler can style supported Windows file-operation dialogs if its inclusion list matches the exact executable path. The mod, its settings and its compatibility with future Windows updates are separate from Explorer Native. A Rust-only operation has no Windows progress dialog for the mod to style.
- Quick access pins, remembered folders and session recovery can contain personal paths. Check the `ExplorerNative` folders in your Windows app data before sharing a diagnostic archive. Keep a backup before experimenting with another build.

## Test

~~~powershell
cargo test --locked --release --workspace -- --test-threads=1
cargo test --locked --release --manifest-path plugins/rust-explorer/drive-listener/Cargo.toml -- --test-threads=1
~~~

Run the main tests and the listener tests separately. The repository has an isolated catalogue fixture for the inherited mod parser. The fixture is never installed. Some ignored tests start live Windows features or operate on a supplied fixture directory. Inspect each before opting in. Use generated files for operation tests.
