# Contributing to msdk-rs

Thank you for considering contributing to `msdk-rs`. This project is a native,
zero-DLL Rust driver for Yijianshu (Feiyilai / msdk, `0xFFA0`) USB HID boxes,
designed so most development and testing can run on **Linux, macOS, and Windows**
without physical hardware attached.

## Development Environment

- **MSRV**: Rust `1.82` (Edition `2021`). Keep new code compatible with MSRV 1.82
  (avoid APIs stabilized after 1.82 such as `Option::is_none_or` or
  `slice::as_chunks`).
- **Cross-platform testing**: Enable the `mock` feature to use the in-memory
  firmware simulator (`MockTransport` / `GlobalMockTransport`) without requiring
  `windows-sys` or a USB device.
- **Native Windows checks**: On Linux/macOS, you can cross-check Windows targets
  with `rustup target add x86_64-pc-windows-msvc` if MSVC/target std is present.

## Common Commands

```bash
# Format check
cargo fmt --all -- --check

# Clippy (strict workspace lints, zero warnings)
cargo clippy --lib --examples --tests --features mock -- -D warnings

# Unit tests + mock integration tests + 14 bug property tests (no hardware)
cargo test --features mock
cargo test --test mock_hw --features mock
cargo test --test bug_properties --features mock

# Documentation build
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --features mock

# Cross-check without default features
cargo check --lib --no-default-features

# Cross-check Windows native build (from any host with target installed)
cargo check --lib --target x86_64-pc-windows-msvc
```

### Hardware Tests (Windows with Physical Box)

Hardware tests are marked `#[ignore]` by default and must run serially:

```powershell
cargo test --test native_hw -- --ignored --test-threads=1
```

## Benchmarks & Formal Verification

- **Software hot-path benchmarks** (`benches/hot_paths.rs`):
  ```bash
  cargo bench --bench hot_paths --features mock
  ```
  Performance claims should use reproducible `--release` measurements with
  `std::hint::black_box`, zero errors, and honest separation of software overhead
  vs. the physical USB HID round-trip floor (~7.8 ms p50).
  See [`docs/benchmark.md`](docs/benchmark.md).

- **Dynamic UB check (Miri)**:
  ```bash
  MIRIFLAGS="-Zmiri-disable-isolation" cargo +nightly miri test --lib --features mock
  ```
  *(Isolation is disabled because `device::rand_u64` calls `SystemTime::now()` and the INI round-trip unit test reads/writes a temp file.)*

- **Formal verification** (Kani / Verus):
  See [`docs/verification.md`](docs/verification.md) for harness commands,
  invariants, and TCB assumptions. Never weaken assertions or add
  `assume`/`admit` escapes to force a green run.

## Code & Safety Standards

- Workspace lints in `Cargo.toml` deny `unwrap_used`, `panic`, `dbg_macro`,
  `todo`, `unimplemented`, `print_stdout`/`print_stderr` in the library crate,
  `undocumented_unsafe_blocks`, and `multiple_unsafe_ops_per_block`.
- All `unsafe` code must remain isolated inside `src/hid.rs` (`win_hid`) with
  one unsafe operation per block and an explicit `// SAFETY:` comment explaining
  every invariant.
- Prefer pure, allocation-free protocol/math helpers so they can be verified by
  `proptest`, Kani, and Verus.
- Avoid adding external runtime dependencies. Production builds only depend on
  `windows-sys` on Windows.
- Never commit private IP addresses, local absolute paths, vendor proprietary
  binaries, or personally identifiable machine data.

## Commit & Pull Request Conventions

- Use Conventional Commits where practical:
  `feat:`, `fix:`, `perf:`, `refactor:`, `docs:`, `test:`, `ci:`, `chore:`.
- Keep PRs focused on a single cohesive change.
- For protocol or bug fixes:
  1. Cite ground-truth evidence (frame capture, hardware test, or unit repro).
  2. Add a regression test in `tests/mock_hw.rs` or a property test in
     `tests/bug_properties.rs`.
  3. Update the matching documentation in `docs/` when behavior or signatures
     change.
- Complete the checklist in [`.github/PULL_REQUEST_TEMPLATE.md`](.github/PULL_REQUEST_TEMPLATE.md).
