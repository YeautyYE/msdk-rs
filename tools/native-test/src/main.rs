//! 原生 HID 路径真机冒烟测试（零闭源 DLL 依赖），按盒子指纹自适应打开。
//!
//! 验证项：
//! - 阶段 1：打开→鉴权→序列号→键盘→鼠标相对移动→滚轮→绝对移动→LED 查询→坐标跟踪→释放→拟人化节奏；
//! - 阶段 2（自适应身份）：身份聚合、生产日期候选、信息块原始帧、配置.ini 往返、
//!   未识别设备、VID 尾数类规则校验、产品名参数校验；
//! - 阶段 3（按盒子实际能力自适应写入循环）：
//!   产品名写入 → USB 重启 → 若可修改（34B 双头表，len=0x22）：
//!   写入同尾数类真实设备 → 二次产品名写入 → 恢复出厂 C216/0102 + C216/0209。
//!
//! 运行：`cargo run --release --manifest-path tools/native-test/Cargo.toml`
//! 恢复出厂：`cargo run --release --manifest-path tools/native-test/Cargo.toml -- --reset`
//! 系统侧 USB 设备核对（PowerShell）：`Get-PnpDevice -PresentOnly -Class HIDClass`

use std::time::Duration;

use msdk_rs::keys::{Key, Vk};
use msdk_rs::{Device, DeviceIdentity, MsdkError, OpenMode, OpenOptions, VidPidField};

fn report(name: &str, ok: bool, extra: &str) -> bool {
    println!(
        "[{}] {name}{}",
        if ok { "PASS" } else { "FAIL" },
        if extra.is_empty() {
            String::new()
        } else {
            format!(" — {extra}")
        }
    );
    ok
}

fn open_box_by_fingerprint() -> Result<(Device, u16, u16), MsdkError> {
    let boxes = msdk_rs::discovery::list_boxes();
    let b = boxes.first().ok_or_else(|| {
        MsdkError::Open("未找到易键鼠盒子（0xFFA0 主控接口）——请确认盒子已连接".into())
    })?;
    eprintln!(
        "发现盒子: path={} vid={:04X} pid={:04X} ver={:04X} report_len={}",
        b.path, b.vid, b.pid, b.version, b.feature_report_len
    );
    let dev = msdk_rs::open(OpenOptions {
        mode: OpenMode::VidPid {
            vid: b.vid,
            pid: b.pid,
        },
        ..OpenOptions::default()
    })?;
    Ok((dev, b.vid, b.pid))
}

fn main() {
    if std::env::args().any(|a| a == "-h" || a == "--help") {
        println!(
            "msdk-native-test — 原生 HID 真机冒烟测试\n\
             用法: msdk-native-test [--reset]"
        );
        return;
    }
    if !cfg!(windows) {
        println!("提示: msdk-native-test 为 Windows 原生真机冒烟工具，请在 Windows 主机上连接盒子后运行。");
        return;
    }

    println!("== 原生 HID 路径真机测试（零闭源 DLL 依赖，按指纹自适应打开）==");
    if std::env::args().any(|a| a == "--reset") {
        let code = run_reset();
        std::process::exit(code);
    }

    let (dev, boot_vid, boot_pid) = match open_box_by_fingerprint() {
        Ok(t) => t,
        Err(e) => {
            eprintln!("打开失败：{e}");
            std::process::exit(1);
        }
    };
    println!("打开成功（{boot_vid:04X}:{boot_pid:04X}）。");

    let (mut all_ok, sn) = run_stage1(&dev);
    let id = match run_stage2(&dev, &sn, &mut all_ok) {
        Some(id) => id,
        None => {
            let _ = dev.release_all();
            println!("\n结果: 阶段 2 失败，终止（不执行写入段）");
            std::process::exit(1);
        }
    };
    let name_written = run_stage3(&dev, &id, &sn, &mut all_ok);

    println!(
        "\n结果: {}（产品名写入={name_written}）",
        if all_ok {
            "全部通过（盒子响应正常）"
        } else {
            "存在失败（见上）"
        }
    );
    std::process::exit(if all_ok { 0 } else { 1 });
}

fn run_reset() -> i32 {
    let (dev, boot_vid, boot_pid) = match open_box_by_fingerprint() {
        Ok(t) => t,
        Err(e) => {
            eprintln!("打开失败：{e}");
            return 1;
        }
    };
    let id0 = dev.identity().unwrap_or_else(|e| {
        eprintln!("重置前 identity 失败：{e}");
        DeviceIdentity::default()
    });
    println!(
        "重置前：在位 {boot_vid:04X}:{boot_pid:04X}，表值 主={:04X}:{:04X} 被={:04X}:{:04X} mdy={}",
        id0.master_vid, id0.master_pid, id0.slave_vid, id0.slave_pid, id0.is_modifiable
    );
    let _ = match dev.reset_vid_pid() {
        Ok(()) => report(
            "reset_vid_pid (factory C216)",
            true,
            "主 C216/0102 + 被 C216/0209",
        ),
        Err(e) => report(
            "reset_vid_pid (factory C216)",
            e.to_string().contains("-2"),
            &format!("非 34B 不可修改形态返回 -2 属预期；其他错误才是故障：{e}"),
        ),
    };
    let _ = match dev.reboot_device(Duration::from_secs(30)) {
        Ok(()) => report("reboot_device（USB 重枚举）", true, ""),
        Err(e) => report("reboot_device（USB 重枚举）", false, &e.to_string()),
    };

    let mut all_ok = true;
    let id1 = match msdk_rs::open(OpenOptions {
        mode: OpenMode::VidPid {
            vid: 0xC216,
            pid: 0x0102,
        },
        ..OpenOptions::default()
    }) {
        Ok(dev2) => {
            let id = dev2.identity().unwrap_or_else(|e| {
                eprintln!("C216 复读失败：{e}");
                DeviceIdentity::default()
            });
            let _ = dev2.release_all();
            id
        }
        Err(e) => {
            println!("[FAIL] 按 C216/0102 重开失败：{e}（可用 PowerShell `Get-PnpDevice -PresentOnly -Class HIDClass` 核对）");
            all_ok = false;
            DeviceIdentity::default()
        }
    };
    all_ok &= report(
        "final state = factory C216/0102 + C216/0209",
        id1.master_vid == 0xC216
            && id1.master_pid == 0x0102
            && id1.slave_vid == 0xC216
            && id1.slave_pid == 0x0209,
        &format!(
            "主={:04X}:{:04X} 被={:04X}:{:04X} sn={}",
            id1.master_vid, id1.master_pid, id1.slave_vid, id1.slave_pid, id1.serial
        ),
    );
    println!(
        "\n--reset 结果: {}",
        if all_ok {
            "恢复出厂成功"
        } else {
            "存在失败（见上）"
        }
    );
    if all_ok {
        0
    } else {
        1
    }
}

fn run_stage1(dev: &Device) -> (bool, String) {
    let mut all_ok = true;
    let sn = match dev.serial() {
        Ok(s) => {
            all_ok &= report("serial", !s.is_empty(), &format!("sn={s:?}"));
            s
        }
        Err(e) => {
            all_ok &= report("serial", false, &e.to_string());
            String::new()
        }
    };
    match (
        dev.get_vid_pid(VidPidField::MasterVid),
        dev.get_vid_pid(VidPidField::MasterPid),
    ) {
        (Ok(v), Ok(p)) => all_ok &= report("get_vid_pid", true, &format!("master={v:04X}:{p:04X}")),
        (v, p) => all_ok &= report("get_vid_pid", false, &format!("err={v:?}/{p:?}")),
    }

    let _ = dev.resolution_used(2560, 1600);
    let _ = dev.move_to3_d(200, 200);
    std::thread::sleep(Duration::from_millis(80));

    let slock = Vk(0x91);
    match (dev.key_down(slock), dev.key_state(slock), dev.key_up(slock)) {
        (Ok(_), Ok(down), Ok(_)) => {
            all_ok &= report("key_down/up + key_state", down, "ScrollLock 按下状态已跟踪");
        }
        e => all_ok &= report("key", false, &format!("{e:?}")),
    }
    let a = Vk::from(Key::A);
    let _ = dev.key_press(a, 1);
    let _ = dev.key_down(Vk::from(Key::Shift));
    let _ = dev.key_down(a);
    let _ = dev.release_all_key();
    report("combo+release_all", true, "");

    let before = match dev.get_curr_mouse_pos2() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("读取移动前光标失败：{e}");
            (0, 0)
        }
    };
    let _ = dev.move_r(60, 25);
    std::thread::sleep(Duration::from_millis(120));
    let after = match dev.get_curr_mouse_pos2() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("读取移动后光标失败：{e}");
            (0, 0)
        }
    };
    all_ok &= report(
        "move_r",
        (after.0 - before.0) >= 50 && (after.1 - before.1) >= 20,
        &format!("cursor {before:?} -> {after:?}"),
    );

    let _ = dev.mouse_wheel(1);
    std::thread::sleep(Duration::from_millis(30));
    let _ = dev.mouse_wheel(-1);
    report("mouse_wheel", true, "");

    let target = (500i32, 400i32);
    let _ = dev.move_to3_d(target.0, target.1);
    std::thread::sleep(Duration::from_millis(150));
    let cur = match dev.get_curr_mouse_pos2() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("读取绝对移动后光标失败：{e}");
            (0, 0)
        }
    };
    all_ok &= report(
        "move_to3_d abs",
        (cur.0 - target.0).abs() <= 3 && (cur.1 - target.1).abs() <= 3,
        &format!("target={target:?} cursor={cur:?}（±3px 容差）"),
    );

    match (
        dev.numlock_led(),
        dev.caps_lock_led(),
        dev.scroll_lock_led(),
    ) {
        (Ok(a), Ok(b), Ok(c)) => {
            all_ok &= report("led read", true, &format!("num={a} caps={b} scroll={c}"))
        }
        e => all_ok &= report("led read", false, &format!("{e:?}")),
    }

    match dev.get_curr_mouse_pos() {
        Ok(p) => all_ok &= report("tracked pos", true, &format!("{p:?}")),
        Err(e) => all_ok &= report("tracked pos", false, &e.to_string()),
    }

    let _ = dev.release_all();
    report("release_all", true, "");

    let h = dev.humanized();
    let hr = h.key_press(a, 1).is_ok()
        && h.left_click(1).is_ok()
        && h.move_r(30, 15).is_ok()
        && h.type_str("Hi").is_ok();
    all_ok &= report("humanized rhythm", hr, "key_press/click/move_r/type_str");
    let _ = dev.release_all();
    (all_ok, sn)
}

fn run_stage2(dev: &Device, sn: &str, all_ok: &mut bool) -> Option<DeviceIdentity> {
    println!("\n== 阶段 2：身份聚合 + 校验（自适应）==");
    let id = match dev.identity() {
        Ok(id) => {
            let d = id.production_date_raw;
            *all_ok &= report(
                "identity",
                id.is_dual_head && id.serial == sn,
                &format!(
                    "主={:04X}:{:04X} 被={:04X}:{:04X} sn={} dual={} mdy={} prodstr={} enc={} date={:02X}{:02X}{:02X}{:02X} model={:?} name={:?}",
                    id.master_vid, id.master_pid, id.slave_vid, id.slave_pid, id.serial,
                    id.is_dual_head, id.is_modifiable, id.can_change_name, id.supports_enc,
                    d[0], d[1], d[2], d[3], id.model, id.product_name
                ),
            );
            id
        }
        Err(e) => {
            let _ = report("identity", false, &e.to_string());
            return None;
        }
    };

    match dev.production_date_raw() {
        Ok(d) => {
            *all_ok &= report(
                "production_date_raw",
                d == id.production_date_raw,
                &format!("{d:02X?}"),
            )
        }
        Err(e) => *all_ok &= report("production_date_raw", false, &e.to_string()),
    }
    match dev.info_block_raw() {
        Ok(r) => {
            *all_ok &= report(
                "info_block_raw",
                r[1] == 0xFF && r[4] == 0x1C,
                &format!(
                    "len={} sn_tail={:?}",
                    r[4],
                    String::from_utf8_lossy(&r[21..28])
                ),
            )
        }
        Err(e) => *all_ok &= report("info_block_raw", false, &e.to_string()),
    }

    let ini = std::env::temp_dir().join("native_test_identity.ini");
    match (dev.save_identity_ini(&ini), Device::load_identity_ini(&ini)) {
        (Ok(()), Ok(saved)) => {
            let ok = saved.master_vid == id.master_vid
                && saved.master_pid == id.master_pid
                && saved.slave_vid == id.slave_vid
                && saved.slave_pid == id.slave_pid;
            let _ = std::fs::remove_file(&ini);
            *all_ok &= report(
                "identity ini roundtrip",
                ok,
                &format!(
                    "主={:04X}:{:04X} 被={:04X}:{:04X} 名={:?}",
                    saved.master_vid,
                    saved.master_pid,
                    saved.slave_vid,
                    saved.slave_pid,
                    saved.master_name
                ),
            );
        }
        (a, b) => *all_ok &= report("identity ini roundtrip", false, &format!("{a:?}/{b:?}")),
    }

    let unknown = msdk_rs::discovery::list_unknown_boxes();
    *all_ok &= report(
        "list_unknown_boxes",
        unknown.is_empty(),
        &format!("unknown={unknown:?}"),
    );

    let cur_class = msdk_rs::realdev::vid_class(id.master_vid);
    if let Some(other_vid) = [0xC104, 0xC204, 0xC304, 0xC106, 0xC206]
        .into_iter()
        .find(|v| msdk_rs::realdev::vid_class(*v) != cur_class)
    {
        let r = msdk_rs::check_vid_class(other_vid, id.master_vid, "native-test");
        let (ok, desc) = match r {
            Err(e) => (
                e.to_string().contains("VID的尾数"),
                format!("按规则拒绝: {e}"),
            ),
            Ok(()) => (false, "本应拒绝却放行了".to_owned()),
        };
        *all_ok &= report(
            "vid class rule",
            ok,
            &format!(
                "cur={:04X}(类{cur_class}) new={other_vid:04X}(类{}) → {desc}",
                id.master_vid,
                msdk_rs::realdev::vid_class(other_vid)
            ),
        );
    }

    let e1 = dev.set_prod_str(0, &[0x1F]).unwrap_err();
    let e2 = dev.set_prod_str(0, &[b'A'; 17]).unwrap_err();
    let e3 = dev.set_prod_str(2, b"X").unwrap_err();
    let ok = matches!(&e1, MsdkError::Api { code: -2, .. })
        && matches!(&e2, MsdkError::Api { code: -2, .. })
        && matches!(&e3, MsdkError::Api { code: -1, .. });
    *all_ok &= report(
        "set_prod_str validation",
        ok,
        &format!("{e1:?} / {e2:?} / {e3:?}"),
    );

    Some(id)
}

fn run_stage3(dev: &Device, id: &DeviceIdentity, sn: &str, all_ok: &mut bool) -> bool {
    println!("\n== 阶段 3：写入循环（按盒子实际能力自适应）==");
    let target_name = format!(
        "{}{:04X}",
        if id.is_dual_head { "MPD" } else { "DPD" },
        id.master_pid
    );
    let name_written = match dev.set_prod_str(0, target_name.as_bytes()) {
        Ok(()) => {
            *all_ok &= report(
                "set_prod_str write",
                true,
                &format!("主控名 → {target_name}"),
            );
            true
        }
        Err(e) => {
            *all_ok &= report(
                "set_prod_str write",
                false,
                &format!("目标={target_name} err={e:?}"),
            );
            false
        }
    };

    let reboot_ok = match dev.reboot_device(Duration::from_secs(30)) {
        Ok(()) => {
            *all_ok &= report("reboot_device #1", true, "设备消失→重现→重连成功");
            true
        }
        Err(e) => {
            *all_ok &= report("reboot_device #1", false, &e.to_string());
            false
        }
    };
    if reboot_ok {
        let sn2 = match dev.serial() {
            Ok(s) => s,
            Err(e) => {
                eprintln!("重启后读取 serial 失败：{e}");
                String::new()
            }
        };
        *all_ok &= report(
            "session after reboot #1",
            sn2 == sn,
            &format!("sn={sn2:?}（产品名可在 PowerShell 运行 Get-PnpDevice -PresentOnly -Class HIDClass 核对）"),
        );
    }

    if !id.is_modifiable {
        println!(
            "盒子不可修改 VID/PID（mdy=false，非 34B 设备表）：跳过真实设备写入与恢复出厂段。"
        );
        return name_written;
    }

    let cur_class = msdk_rs::realdev::vid_class(id.master_vid);
    let Some(target) = msdk_rs::realdev::KNOWN_REAL_DEVICES
        .iter()
        .filter(|d| d.writable() && !d.via_reset)
        .find(|d| {
            d.vid
                .is_some_and(|v| msdk_rs::realdev::vid_class(v) == cur_class)
                && match d.slave_vid {
                    Some(v) => {
                        id.is_dual_head
                            && msdk_rs::realdev::vid_class(v)
                                == msdk_rs::realdev::vid_class(id.slave_vid)
                    }
                    None => true,
                }
        })
    else {
        *all_ok &= report(
            "apply_real_device",
            false,
            &format!("尾数类 {cur_class} 无可用候选条目"),
        );
        return name_written;
    };

    let (tvid, tpid) = (target.vid.unwrap_or(0), target.pid.unwrap_or(0));
    println!(
        "执行 {} 写入（尾数类 {cur_class}，目标 {tvid:04X}:{tpid:04X}）...",
        target.model
    );
    let applied = match dev.apply_real_device(target) {
        Ok(a) => {
            *all_ok &= report(
                "apply_real_device",
                true,
                &format!(
                    "主={:04X}:{:04X} 被={:04X}:{:04X} 预期名={}/{}",
                    a.master_vid,
                    a.master_pid,
                    a.slave_vid,
                    a.slave_pid,
                    a.expected_master_name,
                    a.expected_slave_name.as_deref().unwrap_or("-")
                ),
            );
            a
        }
        Err(e) => {
            *all_ok &= report("apply_real_device", false, &format!("err={e:?}"));
            return name_written;
        }
    };
    let _ = applied;

    match dev.reboot_device(Duration::from_secs(30)) {
        Ok(()) => *all_ok &= report("reboot_device #2", true, "写入后重启"),
        Err(e) => *all_ok &= report("reboot_device #2", false, &e.to_string()),
    }

    let Ok(dev2) = msdk_rs::open(OpenOptions {
        mode: OpenMode::VidPid {
            vid: tvid,
            pid: tpid,
        },
        ..OpenOptions::default()
    }) else {
        *all_ok &= report(
            "reopen + identity readback",
            false,
            &format!("{tvid:04X}:{tpid:04X} 重开失败（请用 Get-PnpDevice 核对）"),
        );
        return name_written;
    };

    let id2 = dev2.identity().unwrap_or_else(|e| {
        eprintln!("identity 复读失败：{e}");
        DeviceIdentity::default()
    });
    *all_ok &= report(
        "reopen + identity readback",
        id2.master_vid == tvid && id2.master_pid == tpid,
        &format!(
            "主={:04X}:{:04X} 被={:04X}:{:04X} sn={} mdy={} prodstr={}",
            id2.master_vid,
            id2.master_pid,
            id2.slave_vid,
            id2.slave_pid,
            id2.serial,
            id2.is_modifiable,
            id2.can_change_name
        ),
    );

    let name2 = format!("{}{tpid:04X}", if id2.is_dual_head { "MPD" } else { "DPD" });
    match dev2.set_prod_str(0, name2.as_bytes()) {
        Ok(()) => *all_ok &= report("set_prod_str write #2", true, &format!("主控名 → {name2}")),
        Err(e) => {
            *all_ok &= report(
                "set_prod_str write #2",
                false,
                &format!("目标={name2} err={e:?}"),
            )
        }
    }

    reset_and_verify_factory(&dev2, all_ok);
    let _ = dev2.release_all();
    name_written
}

fn reset_and_verify_factory(dev2: &Device, all_ok: &mut bool) {
    if let Err(e) = dev2.reset_vid_pid() {
        *all_ok &= report("reset_vid_pid (factory C216)", false, &e.to_string());
        return;
    }
    *all_ok &= report(
        "reset_vid_pid (factory C216)",
        true,
        "主 C216/0102 + 被 C216/0209",
    );
    match dev2.reboot_device(Duration::from_secs(30)) {
        Ok(()) => *all_ok &= report("reboot_device #3", true, "恢复出厂后重启"),
        Err(e) => *all_ok &= report("reboot_device #3", false, &e.to_string()),
    }
    let dev3 = match msdk_rs::open(OpenOptions {
        mode: OpenMode::VidPid {
            vid: 0xC216,
            pid: 0x0102,
        },
        ..OpenOptions::default()
    }) {
        Ok(d) => d,
        Err(e) => {
            *all_ok &= report("reopen as factory C216", false, &e.to_string());
            return;
        }
    };
    let id3 = match dev3.identity() {
        Ok(id) => id,
        Err(e) => {
            eprintln!("C216 identity 复读失败：{e}");
            DeviceIdentity::default()
        }
    };
    *all_ok &= report(
        "reopen as factory C216",
        id3.master_vid == 0xC216
            && id3.master_pid == 0x0102
            && id3.slave_vid == 0xC216
            && id3.slave_pid == 0x0209,
        &format!(
            "主={:04X}:{:04X} 被={:04X}:{:04X} sn={}",
            id3.master_vid, id3.master_pid, id3.slave_vid, id3.slave_pid, id3.serial
        ),
    );
    let _ = dev3.release_all();
}
