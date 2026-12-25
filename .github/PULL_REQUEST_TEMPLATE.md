## Summary
Describe what changed and why.

## Type of Change
- [ ] Bug fix (non-breaking)
- [ ] Feature (non-breaking)
- [ ] Breaking change
- [ ] Performance improvement (include A/B data in `docs/benchmark.md`)
- [ ] Refactor / simplification
- [ ] Tests / Formal verification / CI / Docs

## Verification Checklist
- [ ] `cargo fmt --all -- --check` passes
- [ ] `cargo clippy --lib --examples --tests --features mock -- -D warnings` passes
- [ ] `cargo test --features mock` passes (including `mock_hw` and `bug_properties`)
- [ ] `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --features mock` passes
- [ ] Windows native target checked (if touching `src/hid.rs`, `src/device/io.rs`, `src/usbreset.rs`, or `tools/`)
- [ ] MSRV `1.82` compatibility preserved
- [ ] No new `unsafe` outside isolated `src/hid.rs` (`win_hid`) / `src/usbreset.rs` (or documented in `verification/tcb.toml`)
- [ ] No private IPs, local paths, or proprietary binaries committed
- [ ] Docs updated (`README.md`, `README.zh-CN.md`, `docs/*.md`, `CHANGELOG.md`) if public API or behavior changed

## Hardware / Formal Notes
- Hardware test status (`native_hw` / `liveprobe` / `mock` only):
- Benchmark or formal proof impact (link to updated report or note "N/A"):
