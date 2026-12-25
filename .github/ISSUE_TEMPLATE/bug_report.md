---
name: Bug Report
about: Report a bug in msdk-rs, the mock simulator, or a diagnostic tool
title: "[bug] "
labels: bug
assignees: ""
---

## Summary
A clear and concise description of what happened.

## Environment
- `msdk-rs` version / commit:
- Rust version (`rustc --version`):
- OS & architecture:
- Features used (e.g. default `native` / `mock`):
- Hardware (if applicable): single/dual-head, VID/PID, firmware version, screen resolution (`mock` if no hardware)

## Steps to Reproduce
1. ...
2. ...
3. ...

## Expected Behavior
What you expected to happen.

## Actual Behavior / Logs
Paste minimal error output, test failure, or sanitized 65-byte frame hex trace.
*(Please scrub any private paths, IP addresses, or personal identifiers before posting.)*

## Additional Context
- Does it reproduce with `cargo test --features mock`?
- If Windows native: `io_thread = true` vs `io_thread = false`, and `dev.diagnostics()` / `dev.io_stats()`.
