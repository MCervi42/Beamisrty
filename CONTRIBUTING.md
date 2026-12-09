# Contributing

Thanks for helping. Contributions are accepted under AGPL-3.0-or-later.

By sending a contribution you agree that it is licensed under
AGPL-3.0-or-later, and that the project's maintainer may also release it
under later versions of the GNU AGPL.
There is no CLA.

## Build and test

1. Install Rust with [rustup](https://rustup.rs) (stable) and add the tools:
   `rustup component add rustfmt clippy`
2. Run the same checks CI runs before opening a pull request:

```sh
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## Guidelines

- Keep the core crates free of UI code. Anything the app can do should be
  testable without a window.
- Millimetres and Y-up everywhere in the core. Convert units once, at import.
- Every new feature that touches the machine needs a test proving the laser is
  off afterwards.
- Start each source file with `// SPDX-License-Identifier: AGPL-3.0-or-later`.
- Small pull requests are reviewed faster. Open an issue first for big changes.

## Ways to help without writing Rust

- Test generated G-code on your machine and report the results
- Contribute tested material settings (machine, laser wattage, material, speed, power)
- Write documentation or translations
