# Explorer Native 0.8.2 file list

[Overview](../README.md) · [Raw CSV](benchmarks/windows.csv) · [Run script](../tools/benchmark.py)

## Results

| Files | Launch to full count | Fastest to slowest | Working set | Private commit |
| ---: | ---: | ---: | ---: | ---: |
| 100 | 372.9 ms | 308.8–501.0 ms | 50.51 MiB | 10.00 MiB |
| 1,000 | 420.3 ms | 312.6–668.8 ms | 50.67 MiB | 10.14 MiB |
| 5,000 | 427.9 ms | 321.1–524.4 ms | 51.54 MiB | 11.26 MiB |

## Method

Each sample started a new release process in a private Windows desktop with fresh profile folders. The script pre-created text files, warmed each size once and rotated the order for seven recorded rounds. It polled the visible Windows list control every 5 ms until it reported the full item count. The window owner had to match the child process.

Memory was sampled one second later, after checking the row count again. Working set includes resident shared pages. Private commit is the process's committed private memory. These measures overlap and should never be added together. The table shows medians except for the launch range.

The 31 December 2026 run used one Windows 11 Home Insider Preview PC, build 26320, with an AMD Ryzen 9 7900 and 31.1 GiB of usable RAM. Rust 1.100.1, the Windows x64 MSVC target and Python 3.14.7 were used. The system was in normal use. These local results reflect a warm filesystem. Performance varies with background load and hardware.

List readiness can precede icon, thumbnail and size completion. The script excludes separate indexer and helper processes. It measures opening a new window, so it does not characterise tab switching or a cold disk. On a normal desktop the generated windows will appear briefly.

## Reproduce

Run from the root of a fresh checkout. The script creates temporary fixtures and refuses to overwrite an existing CSV. Choose a fresh output name for another run.

~~~powershell
cargo build --locked --release -p rust-explorer
py -3.14 -I -B tools/benchmark.py target/release/rust-explorer.exe --output explorer-samples.csv
~~~

## Other verification

The workspace release tests passed 462 distinct top-level tests, including the shared code and picker. An isolated child reports its own nested result and is counted only in the parent suite. Twelve opt-in cases were skipped by Cargo. The helper passed 13 tests. This run made no changes to Windows defaults or Windhawk settings.
