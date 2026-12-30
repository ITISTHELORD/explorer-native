# Explorer Native 0.8.2

A Windows file manager built in Rust with a compact ribbon, folder-specific views, tab recovery, file previews and indexed search. It uses Windows Shell file operations for copy, move, recycle and permanent deletion. The optional helper handles removable volumes, Win+E and opening file locations.

## Build and test

On 64-bit Windows, install a recent stable Rust MSVC toolchain with the Visual C++ build tools and Windows SDK. Run these commands from the repository root.

```powershell
cargo test --locked --workspace
cargo build --locked --release -p rust-explorer
cargo test --locked --manifest-path plugins/rust-explorer/drive-listener/Cargo.toml
cargo build --locked --release --manifest-path plugins/rust-explorer/drive-listener/Cargo.toml
```

The main executable is `target/release/rust-explorer.exe`. The optional helper has its own Cargo workspace and outputs `plugins/rust-explorer/drive-listener/target/release/native-drives.exe`. For the two to work together, name the files `Explorer Native.exe` and `Explorer Native Drives.exe` and put them side by side. The listener retains its own 0.8.1 version.

Building does not change Windows defaults or install startup entries. Run the main program first. Only run the helper if you want drive handling. Its optional `--integrate-folders` mode also handles Win+E and can redirect newly opened ordinary Explorer windows to Native.

## Integration and privacy

Everything Native and Windhawk are separate optional applications. Windhawk File Operation Styler requires a matching executable path in its inclusion list. Folder settings and saved window sessions can include local paths. Personal settings, shell registrations and caches are excluded from this source snapshot.

## Source and credits

This version derives from [HuhDept/WinRust](https://github.com/HuhDept/WinRust). It includes the file manager, picker, shared Rust code and drive listener. The root Cargo workspace is scoped to these components. The upstream desktop installer and unrelated plugins are omitted. See [LICENSE-MIT](LICENSE-MIT) and [LICENSE-APACHE](LICENSE-APACHE) for the applicable terms. Preserve attribution when redistributing.
