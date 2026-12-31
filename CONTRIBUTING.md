# Contributing to Explorer Native

Start with [setup and tests](docs/setup.md). Describe the Windows version, expected behaviour, actual behaviour and a short reproduction. Small, independent changes are easiest to review.

Use a disposable folder for file operations. Never include a real user profile, shell settings or actual drive contents in a fixture. Leave startup and default handlers unchanged during routine checks.

- Include an automated regression check when possible. State which tests ran and which need optional tools.
- For performance changes, repeat the [benchmark](docs/benchmarks.md) with the same workload and report the spread as well as the median. Preserve unsuccessful results when discussing a trade-off.
- Keep screenshots limited to generated data. Check window titles, path bars, device names, network addresses and file metadata.
- Use the [security policy](SECURITY.md) for private reports. Keep credentials and sensitive details out of public issues.
- Preserve the existing licences and notices. Document new dependencies and update the applicable lockfile and dependency inventory.
