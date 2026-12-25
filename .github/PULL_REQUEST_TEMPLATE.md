## 变更摘要
请简要说明本次改动内容与原因。

## 变更类型
- [ ] Bug 修复（非破坏性）
- [ ] 新功能（非破坏性）
- [ ] 破坏性变更（Breaking change）
- [ ] 性能优化（请在 `docs/benchmark.md` 补充可复现对比数据）
- [ ] 重构 / 精简
- [ ] 测试 / 形式化验证 / CI / 文档

## 提交前检查清单
- [ ] `cargo fmt --all -- --check` 通过
- [ ] `cargo clippy --lib --examples --tests --features mock -- -D warnings` 通过
- [ ] `cargo test --features mock` 通过（含 `mock_hw` 与 `bug_properties`）
- [ ] `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --features mock` 通过
- [ ] 若改动 `src/hid.rs`、`src/device/io.rs`、`src/usbreset.rs` 或 `tools/`，已验证 Windows 原生目标
- [ ] 保持 MSRV `1.82` 兼容性
- [ ] 未在 `src/hid.rs` / `src/usbreset.rs` / `src/device/io.rs` 之外新增 `unsafe`（或已在 `verification/tcb.toml` 登记）
- [ ] 未提交私网 IP、本机路径或厂商闭源二进制文件
- [ ] 若公开 API 或行为变更，已同步更新 `README.md`、`README.en.md`、`docs/*.md` 与 `CHANGELOG.md`

## 硬件 / 形式化验证说明
- 硬件测试状态（`native_hw` / `liveprobe` / 仅 `mock`）：
- 性能基准或形式化证明影响（附报告链接或填“无”）：
