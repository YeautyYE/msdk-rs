//! 实时真机探针：身份 / LED 掩码 / 绝对坐标 / 配置往返 / 连发压力验证。
//!
//! 运行：`cargo run --release --manifest-path tools/liveprobe/Cargo.toml`

#[cfg(windows)]
mod app {
    use std::time::{Duration, Instant};

    use msdk_rs::discovery::list_boxes;
    use msdk_rs::hid::{find_all_hid_paths, open_hid_path, HidDevice};
    use msdk_rs::keys::Vk;
    use msdk_rs::protocol::{self, MouseReport};
    use msdk_rs::{abs_coord_to_hid, OpenMode, OpenOptions, VidPidField};

    const RES_W: i32 = 2560;
    const RES_H: i32 = 1600;

    pub fn run() -> Result<(), Box<dyn std::error::Error>> {
        let boxes = list_boxes();
        let b = boxes
            .first()
            .ok_or("未发现易键鼠盒子（usagePage 0xFFA0 / usage 1）")?;
        println!("== 真实枚举路径（{:04X}:{:04X}）==", b.vid, b.pid);
        for p in find_all_hid_paths(b.vid, b.pid) {
            println!("  {p}");
        }

        let dev = msdk_rs::open(OpenOptions {
            mode: OpenMode::VidPid {
                vid: b.vid,
                pid: b.pid,
            },
            ..OpenOptions::default()
        })?;
        let h = open_hid_path(&b.path)?;

        println!("== 1. 身份 ==");
        println!("serial      = {:?}", dev.serial()?);
        println!(
            "master vid  = {:04X}",
            dev.get_vid_pid(VidPidField::MasterVid)?
        );
        println!(
            "master pid  = {:04X}",
            dev.get_vid_pid(VidPidField::MasterPid)?
        );
        println!(
            "slave  vid  = {:04X}",
            dev.get_vid_pid(VidPidField::SlaveVid)?
        );
        println!(
            "slave  pid  = {:04X}",
            dev.get_vid_pid(VidPidField::SlavePid)?
        );
        println!("chk_mdy     = {}", dev.chk_support_mdy()?);
        println!("chk_enc     = {}", dev.chk_support_enc()?);
        println!("chk_prodstr = {}", dev.chk_support_prod_str_mdy()?);
        println!("chk_abscfg  = {}", dev.get_abs_cfg()?);

        println!("\n== 2. LED 原始应答 + 掩码定位 ==");
        let (_, resp) = read_led(&h)?;
        println!(
            "LED raw resp [4]=0x{:02X} [5..8]=[{:02X} {:02X} {:02X}]",
            resp[4], resp[5], resp[6], resp[7]
        );
        println!(
            "当前 num={} caps={} scroll={}（mask=resp[5]）",
            dev.numlock_led()?,
            dev.caps_lock_led()?,
            dev.scroll_lock_led()?
        );

        for (name, vk, bit) in [
            ("NumLock", 0x90u8, 0x01u8),
            ("CapsLock", 0x14u8, 0x02u8),
            ("ScrollLock", 0x91u8, 0x04u8),
        ] {
            let before = read_led(&h)?;
            let _ = dev.key_press(Vk(vk), 1);
            std::thread::sleep(Duration::from_millis(80));
            let after = read_led(&h)?;
            let diff = before.1[5] ^ after.1[5];
            println!(
                "{name}: 按前[{:02X} {:02X} {:02X}] 按后[{:02X} {:02X} {:02X}] diff_bit=0x{diff:02X}(期望 0x{bit:02X})",
                before.1[5], before.1[6], before.1[7],
                after.1[5], after.1[6], after.1[7],
            );
            std::thread::sleep(Duration::from_millis(30));
            let _ = dev.key_press(Vk(vk), 1);
            std::thread::sleep(Duration::from_millis(60));
        }
        println!("（已恢复各锁键原状态）");

        println!("\n== 3. 绝对移动坐标映射（{RES_W}x{RES_H}）==");
        dev.resolution_used(RES_W, RES_H)?;
        for (x, y) in [
            (0i32, 0i32),
            (1, 1),
            (100, 77),
            (300, 250),
            (500, 400),
            (1280, 800),
            (1919, 1079),
            (2559, 1599),
        ] {
            let (ux, uy) = abs_coord_to_hid(x, y, RES_W, RES_H).unwrap_or((0, 0));
            let (ux2, uy2) = (abs_per_axis(x, RES_W), abs_per_axis(y, RES_H));
            dev.move_to3_d(x, y)?;
            std::thread::sleep(Duration::from_millis(60));
            let cur = dev.get_curr_mouse_pos2()?;
            println!(
                "target=({x:4},{y:4})  u16(width bias)=({ux:5},{uy:5})  u16(per-axis)=({ux2:5},{uy2:5})  cursor=({},{})  err=({},{})",
                cur.0, cur.1, cur.0 - x, cur.1 - y
            );
        }

        println!("\n== 4. set_abs_cfg 开关往返 ==");
        dev.set_abs_cfg(true)?;
        println!("set_abs_cfg(true) ok, get={}", dev.get_abs_cfg()?);
        dev.resolution_used(RES_W, RES_H)?;
        let _ = dev.move_to3_d(200, 200);
        std::thread::sleep(Duration::from_millis(60));
        println!("on 之后绝对移动落点={:?}", dev.get_curr_mouse_pos2()?);
        dev.set_abs_cfg(false)?;
        println!("set_abs_cfg(false) ok, get={}", dev.get_abs_cfg()?);

        let _ = dev.move_to3_d(RES_W / 2, RES_H / 2);
        std::thread::sleep(Duration::from_millis(60));
        dev.release_all()?;

        println!("\n== 5. 连发压力 & 盒子忙(0xCC)统计 ==");
        let (tx, ty) = abs_coord_to_hid(1280, 800, RES_W, RES_H).unwrap_or((0, 0));
        let mut aframe = [0u8; 65];
        protocol::absolute_move(&mut aframe, tx, ty);
        for gap_ms in [0u64, 1, 2, 5, 10] {
            let (cc_total, max_chain, fails, el) = burst_probe(&h, &aframe, gap_ms, 400)?;
            println!(
                "绝对移动 间隔 {gap_ms:>2}ms ×400: 0xCC总={cc_total:>4}  最大连续重试={max_chain}  超8次失败={fails}  耗时={el}ms"
            );
        }
        let mut rframe = [0u8; 65];
        MouseReport {
            dx: 20,
            dy: 10,
            ..Default::default()
        }
        .write_to(&mut rframe);
        let (cc_total, _, fails, _) = burst_probe(&h, &rframe, 0, 400)?;
        println!("相对移动 间隔  0ms ×400: 0xCC总={cc_total}  超8次失败={fails}");

        let _ = dev.move_to3_d(1280, 800);
        std::thread::sleep(Duration::from_millis(60));
        println!(
            "突发后落点校验 = {:?}（期望 (1280,800)）",
            dev.get_curr_mouse_pos2()?
        );
        dev.release_all()?;
        println!("\n完成");
        Ok(())
    }

    fn wait_ready(h: &HidDevice) -> Result<(u32, u32, bool), Box<dyn std::error::Error>> {
        let mut resp = [0u8; 65];
        for chain in 0..=8u32 {
            h.get_feature_frame(&mut resp)?;
            match resp[2] {
                0xCC => continue,
                _ => return Ok((chain, chain, false)),
            }
        }
        Ok((9, 9, true))
    }

    fn burst_probe(
        h: &HidDevice,
        frame: &[u8; 65],
        gap_ms: u64,
        count: usize,
    ) -> Result<(u32, u32, u32, u128), Box<dyn std::error::Error>> {
        let (mut cc_total, mut max_chain, mut fails) = (0u32, 0u32, 0u32);
        let t0 = Instant::now();
        for _ in 0..count {
            h.set_feature_frame(frame)?;
            let (cc, chain, failed) = wait_ready(h)?;
            cc_total += cc;
            max_chain = max_chain.max(chain);
            fails += u32::from(failed);
            let _ = (gap_ms > 0).then(|| std::thread::sleep(Duration::from_millis(gap_ms)));
        }
        Ok((cc_total, max_chain, fails, t0.elapsed().as_millis()))
    }

    fn read_led(h: &HidDevice) -> Result<(bool, [u8; 65]), Box<dyn std::error::Error>> {
        let mut frame = [0u8; 65];
        protocol::led_query(&mut frame);
        let mut resp = [0u8; 65];
        h.set_feature(&frame)?;
        h.get_feature(&mut resp)?;
        Ok((protocol::led_mask(&resp) & 0x01 != 0, resp))
    }

    fn abs_per_axis(xy: i32, res: i32) -> u16 {
        let res = res.max(1);
        let base = (xy.clamp(0, res) as u64 * 0x7FFF / res as u64) as u16;
        let q = 0x7FFF / res;
        let bias = (q + (q % 4)) >> 2;
        (u32::from(base) + bias as u32).min(0x7FFF) as u16
    }
}

fn main() {
    #[cfg(windows)]
    if let Err(e) = app::run() {
        eprintln!("执行失败: {e}");
        std::process::exit(1);
    }
    #[cfg(not(windows))]
    println!("提示: msdk-liveprobe 依赖 Windows 原生 HID 原始帧接口，请在 Windows 主机上连接盒子后运行。");
}
