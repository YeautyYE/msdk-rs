//! 一键切换真实设备：身份读取 → 按尾数类随机挑选 → 写入 → USB 重启生效。
//!
//! 运行：`cargo run --release --example change_real_device`
//! 沙盒模拟：`cargo run --features mock --example change_real_device`
//!
//! 说明：仅 34B 双头设备表（`len == 0x22`，即 `chk_support_mdy() == true`）可改写 VID/PID；
//! 非 34B 不可修改形态会按预期返回 `MsdkError::Api { code: -2, .. }`。

#![expect(clippy::print_stdout, reason = "CLI example outputs to terminal")]

use std::time::Duration;

use msdk_rs::{realdev, Device, DeviceIdentity, MsdkResult, OpenOptions};

fn open_any_box() -> MsdkResult<Device> {
    msdk_rs::open(OpenOptions::default())
}

fn print_identity(id: &DeviceIdentity) {
    println!("── 设备身份 ────────────────────────────");
    println!(
        "主控端 VID/PID : {:04X}:{:04X}",
        id.master_vid, id.master_pid
    );
    println!(
        "被控端 VID/PID : {:04X}:{:04X}（{}）",
        id.slave_vid,
        id.slave_pid,
        if id.is_dual_head { "双头" } else { "单头" }
    );
    println!("序列号         : {}", id.serial);
    println!("可改 VID/PID   : {}", id.is_modifiable);
    println!("可改产品名     : {}", id.can_change_name);
    println!("支持加密       : {}", id.supports_enc);
    println!("生产日期候选   : {:02X?}", id.production_date_raw);
    if let Some(m) = id.model {
        println!("型号识别       : {m}");
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dev = open_any_box()?;
    let id = dev.identity()?;
    print_identity(&id);

    let current = realdev::CurrentIdentity {
        master_vid: id.master_vid,
        slave_vid: id.is_dual_head.then_some(id.slave_vid),
    };
    match realdev::random_real_device(&current, Some(id.master_vid), None) {
        Some(target) => {
            println!(
                "\n随机选中: {} → 主 {:04X}:{:04X}（{}）",
                target.model,
                target.vid.unwrap_or(0),
                target.pid.unwrap_or(0),
                target.evidence
            );
            match dev.apply_real_device(target) {
                Ok(applied) => {
                    println!(
                        "已写入: 预期设备名 {} / {}",
                        applied.expected_master_name,
                        applied.expected_slave_name.as_deref().unwrap_or("-")
                    );
                    println!("正在重启盒子（USB 重新枚举，等待 ≤30s）...");
                    dev.reboot_device(Duration::from_secs(30))?;
                    println!("盒子已重连；新 VID/PID 需按 applied 值重新 open。");
                }
                Err(e) => println!("写入被拒（门控预期行为）: {e}"),
            }
        }
        None => println!("\n当前尾数类下无可写入的真实设备条目。"),
    }

    let ini = std::env::temp_dir().join("msdk_rs_identity.ini");
    dev.save_identity_ini(&ini)?;
    let saved = Device::load_identity_ini(&ini)?;
    println!(
        "配置.ini 往返校验: 主 {:04X}:{:04X} 被 {:04X}:{:04X}",
        saved.master_vid, saved.master_pid, saved.slave_vid, saved.slave_pid
    );
    drop(std::fs::remove_file(&ini));
    drop(dev.release_all());
    Ok(())
}
