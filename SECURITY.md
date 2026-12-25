# Security Policy

## Supported Versions

| Version | Supported |
| --- | --- |
| `0.1.x` | Yes |

## Reporting a Vulnerability

Please **do not** open a public issue for security vulnerabilities, especially
those involving:

- Memory safety issues or undefined behavior in `src/hid.rs` (`unsafe` Win32
  FFI blocks).
- Protocol framing bugs that cause out-of-bounds access, panics on untrusted
  device responses, or unintended device state changes (such as VID/PID writes).
- Supply-chain or CI workflow exposures.

Use your hosting platform's private vulnerability reporting channel (e.g.
GitHub Security Advisories) to report the issue confidentially. Include:

1. Affected version/commit and target OS/architecture.
2. Minimal reproduction steps (prefer a `mock`-feature test case if possible).
3. Potential impact (panic/DoS, memory safety, unexpected HID command, etc.).

Maintainers aim to acknowledge reports within 7 days and coordinate a fix
before public disclosure.

## Security Model & Boundaries

- **Zero closed-source binaries**: `msdk-rs` does **not** bundle, load, or
  execute any proprietary vendor DLL. Production builds only bind to standard
  Windows system libraries (`windows-sys = "0.61"`) on Windows; `--features mock`
  has zero OS dependencies.
- **Physical & console access boundary**: Controlling USB HID hardware requires
  local access to the host where the device is attached. On Windows, raw vendor
  collections (`usagePage = 0xFFA0`, `usage = 1`) are opened with shared access
  (`FILE_SHARE_READ | FILE_SHARE_WRITE`); any local process with sufficient OS
  privileges can access the same device concurrently.
- **Unsafe isolation & TCB**: Public APIs expose zero `unsafe`. All `unsafe`
  Win32 FFI calls (SetupAPI, HidD/HidP, OVERLAPPED I/O, `CancelIoEx`,
  cfgmgr32 re-enumeration) are confined to `src/hid.rs` and `src/usbreset.rs`
  (pure helper utilities remain safe) and tracked in the Trusted Computing Base
  ledger (`verification/tcb.toml`). Workspace lints enforce
  `unsafe_op_in_unsafe_fn = "deny"`, `undocumented_unsafe_blocks = "deny"`, and
  `multiple_unsafe_ops_per_block = "deny"`.
- **Untrusted device input**: Device responses (65-byte feature reports) are
  validated with explicit length checks, non-panicking slicing, and fallible
  encoders (`protocol::cfg::try_write` / `protocol::cfg::write`).
- **Device modification guards**: Destructive/persistent commands
  (`set_new_vid_pid`, `reset_vid_pid`, `set_prod_str`, password/encryption APIs)
  are gated behind explicit device capability flags and argument validation.
  See [`docs/protocol.md`](docs/protocol.md) and
  [`docs/verification.md`](docs/verification.md) for details.
