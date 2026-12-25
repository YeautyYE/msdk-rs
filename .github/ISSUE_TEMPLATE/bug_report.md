---
name: Bug 反馈
about: 报告 msdk-rs、mock 模拟器或诊断工具中的缺陷
title: "[bug] "
labels: bug
assignees: ""
---

## 问题概述
请简要清晰地描述发生了什么问题。

## 运行环境
- `msdk-rs` 版本 / 提交哈希：
- Rust 版本（`rustc --version`）：
- 操作系统与架构：
- 启用的 Feature（如默认 `native` / `mock`）：
- 硬件信息（如有）：单头/双头、VID/PID、固件版本、屏幕分辨率（无硬件请填 `mock`）

## 复现步骤
1. ...
2. ...
3. ...

## 预期行为
你期望出现什么结果。

## 实际行为与日志
请粘贴最小化报错信息、失败测试输出或脱敏后的 65 字节帧十六进制记录。
*（提交前请务必移除本地绝对路径、私网 IP 及个人标识信息。）*

## 补充信息
- 是否可在 `cargo test --features mock` 下复现？
- 若为 Windows 原生环境：`io_thread = true` 与 `io_thread = false` 的表现差异，以及 `dev.diagnostics()` / `dev.io_stats()` 输出。
