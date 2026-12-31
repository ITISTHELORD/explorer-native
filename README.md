# Explorer Native

A tabbed Windows file manager built in Rust. Browse a folder in Details view, preview a picture, jump to a copied path or search inside the current folder. A compact ribbon keeps file operations close at hand.

**0.8.2 for Windows x64** · [Build and optional integrations](docs/setup.md) · [Benchmarks and CSV](docs/benchmarks.md) · [Credits](THIRD-PARTY-NOTICES.md)

![Explorer Native in Details view with a compact ribbon and a generated editorial folder](docs/images/editorial.png)

## Everyday controls

| To do this | Use |
| --- | --- |
| Browse a folder or drive | Enter its path in the address bar. Open **This PC** to see available drives. |
| Find an item | Press **Ctrl+F**, use the search control, or enter search text in the path bar. Check the search scope before expanding it. |
| Revisit a project | Pin it in Quick access. The app remembers folder views and keeps local recovery information for tabs. |
| Reveal a path from another app | Copy a file or folder path, then choose **Reveal copied path**. The command highlights a file instead of launching it. |
| Run a command here | Open **Terminal** from Home. |
| Copy, move or remove files | Use the ribbon or Windows Shell menu. Check the destination and the difference between recycling and permanent deletion before confirming. |

![Search results for notes inside the sample editorial folder](docs/images/search.png)

Both captures use a generated sample tree. File names, sizes and dates are examples.

## Build the main window

Install stable Rust with the x64 MSVC target, Visual Studio C++ Build Tools and a Windows SDK. From the repository root run these commands in PowerShell.

~~~powershell
cargo build --release --locked -p rust-explorer
$sample = Join-Path $env:TEMP ('explorer-native-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $sample -ErrorAction Stop | Out-Null
Set-Content -LiteralPath (Join-Path $sample 'notes.txt') -Value 'Sample notes'
.\target\release\rust-explorer.exe --new-window $sample
~~~

The example creates a temporary folder with one text file. Press **Ctrl+F**, search for `notes` and choose **Clear** to return. You can delete the sample folder after closing the window. Opening a folder can add it to local session recovery. No helper, start-up entry, folder association or Windhawk mod is needed to try it. To add removable-drive handling, Win+E or forwarding of selected locations, see the [helper guide](docs/setup.md#optional-helper).

## Measured behaviour

On the [test system](docs/benchmarks.md), launching a new process and reaching 5,000 listed files took a median **427.9 ms**. Its median working set one second later was **51.54 MiB**. The test used pre-generated files, a fresh profile for each process and a warm filesystem. It excludes any separate indexer or listener.

## Scope and licence

Explorer Native adapts [HuhDept/WinRust](https://github.com/HuhDept/WinRust). Windows still owns the system shell, special locations and system dialogs. The repository includes the file manager, shared code, picker and optional listener. It omits the upstream desktop installer and unrelated plugins.

Distributed under [MIT](LICENSE-MIT) or [Apache 2.0](LICENSE-APACHE). Preserve the original attribution. See [third-party notices](THIRD-PARTY-NOTICES.md) and [contributing](CONTRIBUTING.md).

[Report a security issue](SECURITY.md)
