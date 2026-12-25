# 参与贡献 `msdk-rs`

感谢考虑参与 `msdk-rs` 的开发与改进！本项目是面向易键鼠（飞易来 / msdk，`0xFFA0`）单/双头 USB HID 盒子的原生零 DLL Rust 驱动，绝大多数开发与测试均可在 **Linux、macOS 与 Windows** 上无硬件运行。

## 开发环境

- **MSRV**：Rust `1.82`（Edition `2021`）。新增代码请保持兼容 `1.82`，避免使用 `1.83+` 才稳定的 API（例如 `slice::as_chunks`）。
- **跨平台无硬件测试**：启用 `--features mock` 后使用内存固件模拟器（`MockTransport` / `GlobalMockTransport`），不依赖 `windows-sys` 或真实 USB 盒子。
- **Windows 原生目标交叉检查**：在 Linux / macOS 上安装目标平台后（如 `rustup target add x86_64-pc-windows-msvc`），可直接交叉检查 Windows 平台代码。

## 常用命令

```bash
# 格式检查
cargo fmt --all -- --check

# Clippy 静态检查（严格工作区 lint，零警告）
cargo clippy --lib --examples --tests --features mock -- -D warnings

# 单元测试 + mock 集成测试 + 14 类属性测试（无需硬件）
cargo test --features mock
cargo test --test mock_hw --features mock
cargo test --test bug_properties --features mock

# 文档构建检查
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --features mock

# 关闭默认特性交叉检查
cargo check --lib --no-default-features

# Windows 原生目标交叉检查
cargo check --lib --target x86_64-pc-windows-msvc
```

### 真机测试（Windows + 物理盒子）

真机测试默认标注 `#[ignore]`，且必须串行运行：

```powershell
cargo test --test native_hw -- --ignored --test-threads=1
```

## 性能基准与形式化验证

- **纯软件热路径微基准**（`benches/hot_paths.rs`）：
  ```bash
  cargo bench --bench hot_paths --features mock
  ```
  性能数据须基于可复现的 `--release` 实测、使用 `std::hint::black_box`、零错误，并诚实区分宿主机软件开销与 USB HID 物理往返地板（p50 ≈ 7.8 ms）。详见 [`docs/benchmark.md`](docs/benchmark.md)。

- **动态 UB 与内存泄漏检查（Miri）**：
  ```bash
  MIRIFLAGS="-Zmiri-disable-isolation" cargo +nightly miri test --lib --features mock
  ```
  *（关闭 isolation 的原因：`device::rand_u64` 调用了 `SystemTime::now()`，且 INI 往返单元测试会读写临时文件。）*

- **形式化验证（Kani / Verus）**：
  验证命令、不变量与 TCB 假设台账见 [`docs/verification.md`](docs/verification.md)。严禁通过弱化断言或添加 `assume`/`admit` 绕过验证失败。

## 代码与安全规范

- `Cargo.toml` 中的工作区 lint 禁用 `unwrap_used`、`panic`、`dbg_macro`、`todo`、`unimplemented`、库内 `print_stdout`/`print_stderr`、`undocumented_unsafe_blocks` 与 `multiple_unsafe_ops_per_block`。
- 所有 `unsafe` 代码必须隔离在 `src/hid.rs`、`src/usbreset.rs` 与 `src/device/io.rs` 中，每个 `unsafe` 块仅包含单条不安全操作，并在上方附清晰的 `// SAFETY:` 不变量说明。
- 协议编解码与数值算法尽量保持为无堆分配纯函数，以便接受 `proptest`、Kani 与 Verus 验证。
- 避免新增运行时外部依赖；生产构建仅在 Windows 下依赖 `windows-sys`。
- 严禁提交私网 IP、本机绝对路径、厂商闭源二进制文件（如 `msdk.dll`）或个人设备隐私信息。

## 提交与 PR 规范

- 推荐遵循 Conventional Commits：`feat:`、`fix:`、`perf:`、`refactor:`、`docs:`、`test:`、`ci:`、`chore:`。
- 每个 PR 聚焦一个内聚改动。
- 涉及协议或 Bug 修复时：
  1. 附上真机抓包、硬件测试或可复现单测证据；
  2. 在 `tests/mock_hw.rs` 或 `tests/bug_properties.rs` 补充回归或属性测试；
  3. 行为或签名变更时同步更新 `docs/` 与 README。
- 提交 PR 前请逐项勾选 [`.github/PULL_REQUEST_TEMPLATE.md`](.github/PULL_REQUEST_TEMPLATE.md)。
