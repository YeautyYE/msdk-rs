//! 真机延迟探针：测量 HID 命令各环节真实耗时 + 低层调度因子归因。
//!
//! 模式（CLI 参数）：
//!   （无参数）   全量：A 稳定吞吐 / B 绝对执行率 / C fire-and-forget / D get 成本 / E 调度归因
//!   --e-only     只跑 E（调度归因）
//!   --idle       空闲挂起测试：预热→空闲 40s→测首命令 vs 稳态延迟
//!   --ab         worker vs direct 端到端 A/B（各 150 次真实命令）
//!   --batch      单帧多命令（批处理）可行性探测
//!
//! 运行：`cargo run --release --manifest-path tools/latprobe/Cargo.toml -- [模式]`

#[cfg(windows)]
mod app {
    use std::time::{Duration, Instant};

    use msdk_rs::discovery::list_boxes;
    use msdk_rs::hid::{open_hid_path, HidDevice};
    use msdk_rs::protocol::MouseReport;
    use msdk_rs::{abs_coord_to_hid, Device, OpenMode, OpenOptions};

    const N: usize = 300;
    const RES_W: i32 = 2560;
    const RES_H: i32 = 1600;

    fn open_box_and_raw() -> Result<(Device, HidDevice, u16, u16), Box<dyn std::error::Error>> {
        let boxes = list_boxes();
        let b = boxes
            .first()
            .ok_or("未发现易键鼠盒子（usagePage 0xFFA0 / usage 1）")?;
        let dev = msdk_rs::open(OpenOptions {
            mode: OpenMode::VidPid {
                vid: b.vid,
                pid: b.pid,
            },
            ..OpenOptions::default()
        })?;
        let h = open_hid_path(&b.path)?;
        Ok((dev, h, b.vid, b.pid))
    }

    pub fn run() -> Result<(), Box<dyn std::error::Error>> {
        let args: Vec<String> = std::env::args().skip(1).collect();
        if args.iter().any(|a| a == "-h" || a == "--help") {
            println!(
                "msdk-latprobe — HID 真机延迟与批处理探针\n\
                 用法: msdk-latprobe [--e-only | --idle | --ab | --batch]"
            );
            return Ok(());
        }
        let e_only = args.iter().any(|a| a == "--e-only");
        let idle_test = args.iter().any(|a| a == "--idle");
        let ab = args.iter().any(|a| a == "--ab");
        let batch = args.iter().any(|a| a == "--batch");

        let (dev, h, vid, pid) = open_box_and_raw()?;
        println!("已打开盒子: {vid:04X}:{pid:04X}");

        dev.resolution_used(RES_W, RES_H)?;
        let _ = dev.move_to3_d(300, 300);
        std::thread::sleep(Duration::from_millis(100));
        let (home_x, home_y) = dev.get_curr_mouse_pos2()?;
        println!("起始光标 = ({home_x},{home_y})");

        let mut frame = [0u8; 65];
        MouseReport {
            dx: 50,
            dy: 0,
            ..Default::default()
        }
        .write_to(&mut frame);
        let mut resp = [0u8; 65];

        if idle_test {
            let res = run_idle_test(&dev, &h, &frame, &mut resp);
            let _ = dev.release_all();
            return res;
        }
        if ab {
            let res = run_ab(vid, pid);
            let _ = dev.release_all();
            return res;
        }
        if batch {
            let res = run_batch(&dev, &h);
            let _ = dev.release_all();
            return res;
        }

        if !e_only {
            run_basic(&dev, &h, &frame, &mut resp)?;
        }
        run_scheduler_attribution(&dev, &h, &frame, &mut resp)?;

        restore_cursor(&dev, home_x, home_y)?;
        let _ = dev.release_all();
        println!("\n完成");
        Ok(())
    }

    fn try_restore_once(
        dev: &Device,
        home_x: i32,
        home_y: i32,
        attempt: u32,
    ) -> Result<bool, Box<dyn std::error::Error>> {
        let _ = dev.move_to3_d(home_x, home_y);
        std::thread::sleep(Duration::from_millis(300));
        let (cx, cy) = dev.get_curr_mouse_pos2()?;
        if (cx - home_x).abs() <= 2 && (cy - home_y).abs() <= 2 {
            println!("恢复光标 = ({cx},{cy})（第 {attempt} 次尝试）");
            return Ok(true);
        }
        println!("恢复光标 = ({cx},{cy})，重试 {attempt}...");
        Ok(false)
    }

    fn restore_cursor(
        dev: &Device,
        home_x: i32,
        home_y: i32,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let mut attempt = 0;
        while attempt < 3 && !try_restore_once(dev, home_x, home_y, attempt)? {
            attempt += 1;
        }
        Ok(())
    }

    fn run_basic(
        dev: &Device,
        h: &HidDevice,
        frame: &[u8; 65],
        resp: &mut [u8; 65],
    ) -> Result<(), Box<dyn std::error::Error>> {
        run_basic_throughput(h, frame, resp)?;
        run_basic_abs_rate(dev)?;
        run_basic_set_only(h, frame)?;
        run_basic_get_only(h, resp)?;
        Ok(())
    }

    fn run_basic_throughput(
        h: &HidDevice,
        frame: &[u8; 65],
        resp: &mut [u8; 65],
    ) -> Result<(), Box<dyn std::error::Error>> {
        let mut s = Vec::with_capacity(N);
        let mut busy = 0u32;
        let t0 = Instant::now();
        for _ in 0..N {
            let t = Instant::now();
            h.set_feature_frame(frame)?;
            h.get_feature_frame(resp)?;
            busy += u32::from(resp[2] == 0xCC);
            s.push(t.elapsed().as_nanos());
        }
        let el = t0.elapsed();
        stats("A 稳定态 set+get ×N", &mut s);
        println!(
            "   A 总耗时={:.2}s  吞吐={:.0} 命令/s   busy(0xCC)={busy}",
            el.as_secs_f64(),
            N as f64 / el.as_secs_f64()
        );
        Ok(())
    }

    fn run_abs_sweep(dev: &Device, gap_ms: u64) -> Result<(), Box<dyn std::error::Error>> {
        for i in 0..16 {
            dev.move_to3_d(300 + 5 * i, 300)?;
            let _ = (gap_ms > 0).then(|| std::thread::sleep(Duration::from_millis(gap_ms)));
        }
        std::thread::sleep(Duration::from_millis(150));
        let (cx, _) = dev.get_curr_mouse_pos2()?;
        let n_done = ((cx - 300) / 5).clamp(0, 16) + 1;
        println!(
            "   间隔 {gap_ms:>2}ms ×16 绝对:  终点x={cx:4}（最后目标=375）→ 执行 {n_done}/16（{:.0}%）",
            100.0 * n_done as f64 / 16.0
        );
        Ok(())
    }

    fn run_basic_abs_rate(dev: &Device) -> Result<(), Box<dyn std::error::Error>> {
        println!("\n== B: 绝对移动单调序列有效执行率 ==");
        for gap_ms in [0u64, 10, 20] {
            run_abs_sweep(dev, gap_ms)?;
        }
        Ok(())
    }

    fn run_basic_set_only(
        h: &HidDevice,
        frame: &[u8; 65],
    ) -> Result<(), Box<dyn std::error::Error>> {
        let t0 = Instant::now();
        for _ in 0..N {
            h.set_feature_frame(frame)?;
        }
        let el = t0.elapsed();
        println!(
            "\nC 仅 set_feature ×{N} = {:.2} ms（=> {:.1} us/包, 吞吐 {:.0}/s）",
            el.as_secs_f64() * 1e3,
            el.as_secs_f64() * 1e9 / N as f64 / 1000.0,
            N as f64 / el.as_secs_f64()
        );
        Ok(())
    }

    fn run_basic_get_only(
        h: &HidDevice,
        resp: &mut [u8; 65],
    ) -> Result<(), Box<dyn std::error::Error>> {
        let mut lf = [0u8; 65];
        msdk_rs::protocol::led_query(&mut lf);
        h.set_feature_frame(&lf)?;
        let mut s = Vec::with_capacity(200);
        for _ in 0..200 {
            let t = Instant::now();
            h.get_feature_frame(resp)?;
            s.push(t.elapsed().as_nanos());
        }
        stats("D 仅 get_feature ×200", &mut s);
        Ok(())
    }

    fn run_scheduler_attribution(
        dev: &Device,
        h: &HidDevice,
        frame: &[u8; 65],
        resp: &mut [u8; 65],
    ) -> Result<(), Box<dyn std::error::Error>> {
        println!("\n== E: 低层调度因子归因 ==");
        let _ = dev.move_to3_d(300, 300);
        std::thread::sleep(Duration::from_millis(100));
        measure_roundtrip("E1 普通基准", h, frame, resp, 150)?;

        // SAFETY: timeBeginPeriod/timeEndPeriod 成对调用，调整系统定时器分辨率。
        unsafe { windows_sys::Win32::Media::timeBeginPeriod(1) };
        println!("   （仅 timeBeginPeriod(1)）");
        let e2 = measure_roundtrip("E2 仅 1ms 定时器", h, frame, resp, 150);
        // SAFETY: 与上方 timeBeginPeriod(1) 成对恢复。
        unsafe { windows_sys::Win32::Media::timeEndPeriod(1) };
        e2?;

        // SAFETY: 获取当前线程伪句柄并设置为最高优先级。
        unsafe {
            let t = windows_sys::Win32::System::Threading::GetCurrentThread();
            let _ = windows_sys::Win32::System::Threading::SetThreadPriority(
                t,
                windows_sys::Win32::System::Threading::THREAD_PRIORITY_TIME_CRITICAL,
            );
        }
        println!("   （仅线程 TIME_CRITICAL）");
        let e3 = measure_roundtrip("E3 仅线程 TIME_CRITICAL", h, frame, resp, 150);

        // SAFETY: 提升当前进程优先级并启用 1ms 定时器以测试全量调度优化效果。
        unsafe {
            let p = windows_sys::Win32::System::Threading::GetCurrentProcess();
            let _ = windows_sys::Win32::System::Threading::SetPriorityClass(
                p,
                windows_sys::Win32::System::Threading::HIGH_PRIORITY_CLASS,
            );
            let _ = windows_sys::Win32::System::Threading::SetProcessPriorityBoost(p, 1);
            windows_sys::Win32::Media::timeBeginPeriod(1);
        }
        println!("   （全量：HIGH_CLASS + TIME_CRITICAL + 禁提升 + 1ms 定时器）");
        let e4 = e3.and_then(|()| measure_roundtrip("E4 全量优化", h, frame, resp, 150));

        // SAFETY: 还原进程/线程优先级和定时器分辨率。
        unsafe {
            let p = windows_sys::Win32::System::Threading::GetCurrentProcess();
            let t = windows_sys::Win32::System::Threading::GetCurrentThread();
            let _ = windows_sys::Win32::System::Threading::SetPriorityClass(
                p,
                windows_sys::Win32::System::Threading::NORMAL_PRIORITY_CLASS,
            );
            let _ = windows_sys::Win32::System::Threading::SetThreadPriority(
                t,
                windows_sys::Win32::System::Threading::THREAD_PRIORITY_NORMAL,
            );
            windows_sys::Win32::Media::timeEndPeriod(1);
        }
        e4
    }

    fn head8(frame: &[u8; 65]) -> &[u8] {
        match frame.first_chunk::<8>() {
            Some(h) => h.as_slice(),
            None => &[],
        }
    }

    fn run_ab_one(
        vid: u16,
        pid: u16,
        name: &str,
        io_thread: bool,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let opts = OpenOptions {
            mode: OpenMode::VidPid { vid, pid },
            io_thread,
            keepalive: false,
            ..OpenOptions::default()
        };
        let dev = msdk_rs::open(opts)?;
        dev.resolution_used(RES_W, RES_H)?;
        let _ = dev.move_to3_d(300, 300);
        std::thread::sleep(Duration::from_millis(80));
        for _ in 0..5 {
            dev.move_r(2, 0)?;
        }
        std::thread::sleep(Duration::from_millis(30));
        let mut s = Vec::with_capacity(150);
        let t0 = Instant::now();
        for _ in 0..150 {
            let t = Instant::now();
            dev.move_r(2, 0)?;
            s.push(t.elapsed().as_nanos());
        }
        let el = t0.elapsed();
        stats(name, &mut s);
        println!(
            "   吞吐 = {:.0} cmd/s    io_stats = {:?}\n",
            150.0 / el.as_secs_f64(),
            dev.io_stats()
        );
        drop(dev);
        std::thread::sleep(Duration::from_millis(80));
        Ok(())
    }

    fn run_ab(vid: u16, pid: u16) -> Result<(), Box<dyn std::error::Error>> {
        println!("== worker vs direct 端到端 A/B（各 150 次真实命令）==");
        for (name, io_thread) in [
            ("直达 Direct(io_thread=false)", false),
            ("I/O线程 Worker(默认)", true),
        ] {
            run_ab_one(vid, pid, name, io_thread)?;
        }
        let dev = msdk_rs::open(OpenOptions {
            mode: OpenMode::VidPid { vid, pid },
            ..OpenOptions::default()
        })?;
        dev.resolution_used(RES_W, RES_H)?;
        let _ = dev.move_to3_d(300, 300);
        std::thread::sleep(Duration::from_millis(80));
        Ok(())
    }

    fn run_batch(dev: &Device, h: &HidDevice) -> Result<(), Box<dyn std::error::Error>> {
        println!("== 单帧多命令（批处理）可行性探测 ==");
        dev.resolution_used(RES_W, RES_H)?;
        dev.set_abs_cfg(true)?;
        std::thread::sleep(Duration::from_millis(60));
        let _ = dev.move_to3_d(300, 300);
        std::thread::sleep(Duration::from_millis(100));

        let abs_cmd = |x: i32, y: i32| -> Vec<u8> {
            let (ux, uy) = abs_coord_to_hid(x, y, RES_W, RES_H).unwrap_or((0, 0));
            let [x0, x1] = ux.to_le_bytes();
            let [y0, y1] = uy.to_le_bytes();
            vec![0x06, 0x00, x0, x1, y0, y1, 0x00]
        };
        let send = |payload: &[u8]| -> Result<[u8; 65], Box<dyn std::error::Error>> {
            let mut f = [0u8; 65];
            let end = 5 + payload.len();
            let dst = f.get_mut(5..end).ok_or("payload 过长")?;
            dst.copy_from_slice(payload);
            f[4] = payload.len() as u8;
            let mut r = [0u8; 65];
            h.set_feature_frame(&f)?;
            h.get_feature_frame(&mut r)?;
            Ok(r)
        };
        let probe = |payload: &[u8]| -> Result<(i32, i32, [u8; 65]), Box<dyn std::error::Error>> {
            let _ = dev.move_to3_d(300, 300);
            std::thread::sleep(Duration::from_millis(60));
            let r = send(payload)?;
            std::thread::sleep(Duration::from_millis(120));
            let (cx, cy) = dev.get_curr_mouse_pos2()?;
            Ok((cx, cy, r))
        };

        let t1 = abs_cmd(700, 300);
        let (cx, cy, r) = probe(&t1)?;
        println!(
            "T1 单条绝对(700,300): 落点=({cx},{cy}) 应答[0..8]={:02X?}",
            head8(&r)
        );

        let mut t2 = abs_cmd(700, 300);
        t2.extend(abs_cmd(1100, 300));
        let (cx, cy, r) = probe(&t2)?;
        println!(
            "T2 双绝对合帧(700+1100, len={}): 落点=({cx},{cy}) 应答[0..8]={:02X?}",
            t2.len(),
            head8(&r)
        );
        let verdict = if cx == 1100 {
            "双命令都执行，批处理可行"
        } else if cx == 700 {
            "只执行第一条"
        } else if cx == 300 {
            "未移动（整体忽略）"
        } else {
            "按长度整段解析，结果异常"
        };
        println!("   判定: {verdict}");

        let mut t3 = abs_cmd(700, 300);
        t3.extend(vec![0xAA; 8]);
        let (cx, cy, r) = probe(&t3)?;
        println!(
            "T3 单绝对(700,300)+垃圾尾(len={}): 落点=({cx},{cy}) 应答[0..8]={:02X?}",
            t3.len(),
            head8(&r)
        );
        let verdict = if cx == 700 {
            "首条正常执行、忽略尾部"
        } else if cx == 300 {
            "未移动（垃圾尾破坏解析）"
        } else {
            "垃圾尾被当作内容解析"
        };
        println!("   判定: {verdict}");

        let mut t4 = abs_cmd(700, 300);
        t4.extend(abs_cmd(500, 700));
        let (cx, cy, _) = probe(&t4)?;
        println!(
            "T4 双绝对合帧(700,300)+(500,700, len={}): 落点=({cx},{cy})",
            t4.len()
        );
        let verdict = if cx == 500 && cy == 700 {
            "两条都执行（跨轴全生效）"
        } else if cx == 700 && cy == 300 {
            "只取第一条"
        } else {
            "其他/整体忽略"
        };
        println!("   判定: {verdict}");

        println!("\n-- 相对合帧对照（位移比例）--");
        let rel_cmd = |dx: i8, dy: i8| -> Vec<u8> { vec![0x04, 0x00, dx as u8, dy as u8, 0x00] };
        let (d1, _) = measure_rel_payloads(dev, h, &[rel_cmd(50, 0)])?;
        let (d2, _) = measure_rel_payloads(dev, h, &[rel_cmd(100, 0)])?;
        let (d3, _) = measure_rel_payloads(dev, h, &[rel_cmd(50, 0), rel_cmd(50, 0)])?;
        let mut d3b_p = rel_cmd(50, 0);
        d3b_p.extend(rel_cmd(50, 0));
        let (d3b, _) = measure_rel_payloads(dev, h, &[d3b_p])?;
        println!("相对位移: dx50={d1}px, dx100={d2}px, 两分帧={d3}px, 合帧={d3b}px");
        println!(
            "   合帧/两分帧比例 = {:.3}（≈1.0 合帧生效；≈0.5 仅执行一条）",
            dx_ratio(d1, d3b, d3)
        );

        println!("\n-- 键盘合帧（按下 A + 释放）--");
        let mut kb = vec![0x83u8, 0x00, 0x00, 0x04];
        kb.push(0x00);
        let r = send(&kb)?;
        println!("键盘合帧(len={}): 应答[0..8]={:02X?}", kb.len(), head8(&r));
        std::thread::sleep(Duration::from_millis(60));
        let _ = send(&[0x00]);
        println!("   兜底释放已发");

        dev.set_abs_cfg(false)?;
        let _ = dev.move_to3_d(300, 300);
        std::thread::sleep(Duration::from_millis(60));
        println!("完成");
        Ok(())
    }

    fn measure_rel_payloads(
        dev: &Device,
        h: &HidDevice,
        payloads: &[Vec<u8>],
    ) -> Result<(i32, i32), Box<dyn std::error::Error>> {
        let _ = dev.move_to3_d(400, 300);
        std::thread::sleep(Duration::from_millis(60));
        let (sx, sy) = dev.get_curr_mouse_pos2()?;
        for p in payloads {
            let mut f = [0u8; 65];
            let end = 5 + p.len();
            let dst = f.get_mut(5..end).ok_or("payload 过长")?;
            dst.copy_from_slice(p);
            f[4] = p.len() as u8;
            h.set_feature_frame(&f)?;
            let mut rr = [0u8; 65];
            h.get_feature_frame(&mut rr)?;
            std::thread::sleep(Duration::from_millis(60));
        }
        let (ex, ey) = dev.get_curr_mouse_pos2()?;
        Ok((ex - sx, ey - sy))
    }

    fn dx_ratio(single50: i32, combined: i32, two_frames: i32) -> f64 {
        let scale = if two_frames.abs() > 4 {
            two_frames as f64
        } else {
            single50 as f64 * 2.0
        };
        combined as f64 / scale.max(1.0)
    }

    fn measure_roundtrip(
        name: &str,
        h: &HidDevice,
        frame: &[u8; 65],
        resp: &mut [u8; 65],
        n: usize,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let mut s = Vec::with_capacity(n);
        for _ in 0..n {
            let t = Instant::now();
            h.set_feature_frame(frame)?;
            h.get_feature_frame(resp)?;
            s.push(t.elapsed().as_nanos());
        }
        stats(name, &mut s);
        Ok(())
    }

    fn run_idle_test(
        dev: &Device,
        h: &HidDevice,
        frame: &[u8; 65],
        resp: &mut [u8; 65],
    ) -> Result<(), Box<dyn std::error::Error>> {
        println!("== 空闲挂起测试（selective suspend）==");
        let mut warm = Vec::with_capacity(10);
        for _ in 0..10 {
            let t = Instant::now();
            h.set_feature_frame(frame)?;
            h.get_feature_frame(resp)?;
            warm.push(t.elapsed().as_nanos());
        }
        warm.sort_unstable();
        let steady = warm[warm.len() / 2] as f64 / 1000.0;
        println!("稳态往返(预热中位) = {steady:.1} us");
        println!("· 空闲 40 秒（期间不访问盒子）...");
        std::thread::sleep(Duration::from_secs(40));
        let t = Instant::now();
        h.set_feature_frame(frame)?;
        h.get_feature_frame(resp)?;
        let first = t.elapsed().as_nanos() as f64 / 1000.0;
        println!(
            "· 空闲后第一发 = {first:.1} us (vs 稳态 {steady:.1} us, 慢 {:.3}ms)",
            (first - steady).max(0.0) / 1000.0
        );
        let mut after = Vec::with_capacity(9);
        for _ in 0..9 {
            let t = Instant::now();
            h.set_feature_frame(frame)?;
            h.get_feature_frame(resp)?;
            after.push(t.elapsed().as_nanos());
        }
        let _ = dev.move_to3_d(300, 300);
        std::thread::sleep(Duration::from_millis(60));
        stats("空闲后接下来 9 发", &mut after);
        Ok(())
    }

    fn stats(name: &str, samples: &mut [u128]) {
        samples.sort_unstable();
        let n = samples.len();
        if n == 0 {
            return;
        }
        let sum: u128 = samples.iter().sum();
        let mean = sum as f64 / n as f64 / 1000.0;
        let pct = |p: f64| samples[((n as f64 * p).floor() as usize).min(n - 1)] as f64 / 1000.0;
        println!(
            "{name:<40} n={n:<3} min={:8.1}us p50={:8.1}us p90={:8.1}us p99={:8.1}us max={:8.1}us mean={:8.1}us",
            pct(0.0), pct(0.5), pct(0.9), pct(0.99), pct(1.0), mean
        );
    }
}

fn main() {
    #[cfg(windows)]
    if let Err(e) = app::run() {
        eprintln!("执行失败: {e}");
        std::process::exit(1);
    }
    #[cfg(not(windows))]
    println!(
        "提示: msdk-latprobe 依赖 Windows 原生 HID 与调度 API，请在 Windows 主机上连接盒子后运行。"
    );
}
