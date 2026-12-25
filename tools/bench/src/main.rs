//! 纯原生 HID 真机延迟与吞吐基准工具（零闭源 DLL 依赖）。
//!
//! 运行：`cargo run --release --manifest-path tools/bench/Cargo.toml -- [options]`
//!
//! 可选参数：
//!   --rounds <N>       常规操作采样轮数（默认 200）
//!   --warmup <N>       每项操作预热次数（默认 10）
//!   --width <px>       被控机屏幕宽（默认 2560）
//!   --height <px>      被控机屏幕高（默认 1600）
//!   --io-thread <on|off> 是否启用独立 I/O 线程（默认 on）
//!   --only <name>      仅运行名称包含该子串的基准项
//!   -h, --help         显示帮助
//!
//! 会真实移动鼠标与发送无害按键（F12），请先将光标停靠在安全区域。

use std::hint::black_box;
use std::time::{Duration, Instant};

use msdk_rs::keys::Vk;
use msdk_rs::{Device, OpenMode, OpenOptions};

const VK_F12: u8 = 0x7B;

struct Config {
    rounds: usize,
    warmup: usize,
    width: i32,
    height: i32,
    io_thread: bool,
    only: Option<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            rounds: 200,
            warmup: 10,
            width: 2560,
            height: 1600,
            io_thread: true,
            only: None,
        }
    }
}

struct Summary {
    name: &'static str,
    ok: usize,
    errs: usize,
    p50_us: f64,
    p95_us: f64,
    p99_us: f64,
    mean_us: f64,
    ops_per_sec: f64,
}

fn parse_args() -> Result<Option<Config>, String> {
    let mut cfg = Config::default();
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                print_help();
                return Ok(None);
            }
            "--rounds" => cfg.rounds = parse_pos(&mut it, "--rounds")?,
            "--warmup" => cfg.warmup = parse_usize(&mut it, "--warmup")?,
            "--width" => cfg.width = parse_pos(&mut it, "--width")? as i32,
            "--height" => cfg.height = parse_pos(&mut it, "--height")? as i32,
            "--io-thread" => {
                let v = it.next().ok_or("--io-thread 需要 on 或 off")?;
                cfg.io_thread = parse_bool_flag(&v, "--io-thread")?;
            }
            "--only" => {
                let v = it.next().ok_or("--only 需要基准项名称")?;
                cfg.only = Some(v);
            }
            _ => parse_kv_arg(&mut cfg, &arg)?,
        }
    }
    Ok(Some(cfg))
}

fn parse_kv_arg(cfg: &mut Config, arg: &str) -> Result<(), String> {
    let (key, val) = arg
        .split_once('=')
        .ok_or_else(|| format!("未知参数: {arg}（使用 --help 查看用法）"))?;
    match key {
        "--rounds" => cfg.rounds = parse_pos_str(val, "--rounds")?,
        "--warmup" => {
            cfg.warmup = val
                .parse::<usize>()
                .map_err(|e| format!("非法 --warmup: {val} ({e})"))?
        }
        "--width" => cfg.width = parse_pos_str(val, "--width")? as i32,
        "--height" => cfg.height = parse_pos_str(val, "--height")? as i32,
        "--only" => cfg.only = Some(val.to_owned()),
        "--io-thread" => cfg.io_thread = parse_bool_flag(val, "--io-thread")?,
        _ => return Err(format!("未知参数: {arg}（使用 --help 查看用法）")),
    }
    Ok(())
}

fn parse_bool_flag(v: &str, flag: &str) -> Result<bool, String> {
    match v.to_ascii_lowercase().as_str() {
        "on" | "1" | "true" => Ok(true),
        "off" | "0" | "false" => Ok(false),
        _ => Err(format!("{flag} 仅接受 on|off，收到: {v}")),
    }
}

fn parse_pos_str(v: &str, flag: &str) -> Result<usize, String> {
    let n = v
        .parse::<usize>()
        .map_err(|e| format!("{flag} 需要正整数，收到: {v} ({e})"))?;
    if n == 0 {
        return Err(format!("{flag} 需要正整数，收到: {v}"));
    }
    Ok(n)
}

fn parse_pos(it: &mut impl Iterator<Item = String>, flag: &str) -> Result<usize, String> {
    let v = it.next().ok_or_else(|| format!("{flag} 需要正整数"))?;
    parse_pos_str(&v, flag)
}

fn parse_usize(it: &mut impl Iterator<Item = String>, flag: &str) -> Result<usize, String> {
    let v = it.next().ok_or_else(|| format!("{flag} 需要非负整数"))?;
    v.parse::<usize>()
        .map_err(|_| format!("{flag} 需要非负整数，收到: {v}"))
}

fn print_help() {
    println!(
        "msdk-bench — 纯原生 HID 真机延迟/吞吐基准\n\
         用法: msdk-bench [--rounds N] [--warmup N] [--width W] [--height H] [--io-thread on|off] [--only NAME]"
    );
}

fn open_box(io_thread: bool) -> Result<(Device, f64), msdk_rs::MsdkError> {
    let t0 = Instant::now();
    let dev = msdk_rs::open(OpenOptions {
        mode: OpenMode::Scan,
        io_thread,
        ..OpenOptions::default()
    })?;
    Ok((dev, t0.elapsed().as_secs_f64() * 1000.0))
}

fn bench_op<F, T, E>(name: &'static str, warmup: usize, rounds: usize, mut f: F) -> Summary
where
    F: FnMut() -> Result<T, E>,
{
    for _ in 0..warmup {
        let _ = black_box(f());
    }
    let mut samples_ns = Vec::with_capacity(rounds);
    let mut errs = 0usize;
    let total_start = Instant::now();
    for _ in 0..rounds {
        let t = Instant::now();
        match black_box(f()) {
            Ok(val) => {
                let _ = black_box(val);
                samples_ns.push(t.elapsed().as_nanos());
            }
            Err(_) => {
                errs += 1;
            }
        }
    }
    let total_secs = total_start.elapsed().as_secs_f64();
    let ok = samples_ns.len();
    if ok == 0 {
        return Summary {
            name,
            ok: 0,
            errs,
            p50_us: 0.0,
            p95_us: 0.0,
            p99_us: 0.0,
            mean_us: 0.0,
            ops_per_sec: 0.0,
        };
    }
    samples_ns.sort_unstable();
    let pct = |p: f64| -> f64 {
        let idx = ((ok as f64 * p).ceil() as usize)
            .saturating_sub(1)
            .min(ok - 1);
        samples_ns[idx] as f64 / 1000.0
    };
    let sum_ns: u128 = samples_ns.iter().sum();
    let mean_us = sum_ns as f64 / ok as f64 / 1000.0;
    let ops_per_sec = if total_secs > 0.0 {
        ok as f64 / total_secs
    } else {
        0.0
    };
    Summary {
        name,
        ok,
        errs,
        p50_us: pct(0.50),
        p95_us: pct(0.95),
        p99_us: pct(0.99),
        mean_us,
        ops_per_sec,
    }
}

fn print_row(s: &Summary) {
    println!(
        "{:<22} {:>6} {:>5} {:>10.1} {:>10.1} {:>10.1} {:>10.1} {:>11.1}",
        s.name, s.ok, s.errs, s.p50_us, s.p95_us, s.p99_us, s.mean_us, s.ops_per_sec
    );
}

fn run_bench(cfg: &Config) -> Result<(), Box<dyn std::error::Error>> {
    println!(
        "== 原生 HID 真机基准（rounds={}, warmup={}, res={}x{}, io_thread={}）==",
        cfg.rounds, cfg.warmup, cfg.width, cfg.height, cfg.io_thread
    );
    let (dev, open_ms) = open_box(cfg.io_thread)?;
    println!("open = {open_ms:.2} ms");

    dev.resolution_used(cfg.width, cfg.height)?;
    let home = (300.min(cfg.width / 2), 300.min(cfg.height / 2));
    let _ = dev.move_to3_d(home.0, home.1);
    std::thread::sleep(Duration::from_millis(60));

    let should_run = |name: &str| match cfg.only.as_deref() {
        Some(filter) => name.contains(filter),
        None => true,
    };

    println!(
        "\n{:<22} {:>6} {:>5} {:>10} {:>10} {:>10} {:>10} {:>11}",
        "benchmark", "ok", "err", "p50(us)", "p95(us)", "p99(us)", "mean(us)", "ops/s"
    );
    println!("{}", "-".repeat(92));

    let mut total_errs = 0usize;
    type BenchEntry<'a> = (
        &'static str,
        usize,
        Box<dyn FnMut() -> msdk_rs::MsdkResult<()> + 'a>,
    );
    let ops: [BenchEntry<'_>; 8] = [
        (
            "key_press(F12)",
            cfg.rounds,
            Box::new(|| dev.key_press(Vk(VK_F12), 1)),
        ),
        ("move_r(50,25)", cfg.rounds, Box::new(|| dev.move_r(50, 25))),
        (
            "move_to3_d(300,300)",
            cfg.rounds,
            Box::new(|| dev.move_to3_d(home.0, home.1)),
        ),
        ("left_click(1)", cfg.rounds, Box::new(|| dev.left_click(1))),
        (
            "mouse_wheel(2)",
            cfg.rounds,
            Box::new(|| dev.mouse_wheel(2)),
        ),
        (
            "key_input('Abc123')",
            (cfg.rounds / 2).max(1),
            Box::new(|| dev.key_input_string_ascii("Abc123")),
        ),
        (
            "get_curr_mouse_pos2",
            cfg.rounds,
            Box::new(|| {
                dev.get_curr_mouse_pos2().map(|p| {
                    let _ = black_box(p);
                })
            }),
        ),
        (
            "move_r(32767,0)",
            cfg.rounds.clamp(1, 5),
            Box::new(|| {
                let _ = dev.move_to3_d(home.0, home.1);
                dev.move_r(32767, 0)
            }),
        ),
    ];

    for (name, rounds, f) in ops {
        if !should_run(name) {
            continue;
        }
        let warm = if name == "move_r(32767,0)" {
            0
        } else {
            cfg.warmup
        };
        let summary = bench_op(name, warm, rounds, f);
        total_errs += summary.errs;
        print_row(&summary);
    }

    if should_run("move_to3_d") || cfg.only.is_none() {
        let tx = 500.min(cfg.width - 1);
        let ty = 400.min(cfg.height - 1);
        let t = Instant::now();
        let abs_res = dev.move_to3_d(tx, ty);
        let abs_us = t.elapsed().as_nanos() as f64 / 1000.0;
        std::thread::sleep(Duration::from_millis(40));
        match (abs_res, dev.get_curr_mouse_pos2()) {
            (Ok(()), Ok((ax, ay))) => {
                println!(
                    "\n单次 move_to3_d({tx},{ty}) = {abs_us:.1} us, 落点 = ({ax},{ay}), 误差 = ({},{})",
                    ax - tx,
                    ay - ty
                );
            }
            (a, b) => {
                total_errs += 1;
                println!("\n落点校验失败: move={a:?} pos={b:?}");
            }
        }
    }

    let t = Instant::now();
    if let Err(e) = dev.release_all() {
        total_errs += 1;
        eprintln!("release_all 失败: {e}");
    } else {
        println!(
            "release_all = {:.1} us",
            t.elapsed().as_nanos() as f64 / 1000.0
        );
    }
    println!("io_stats = {:?}", dev.io_stats());
    if total_errs > 0 {
        return Err(format!("基准完成，但出现 {total_errs} 次错误").into());
    }
    Ok(())
}

fn main() {
    let cfg = match parse_args() {
        Ok(Some(c)) => c,
        Ok(None) => return,
        Err(e) => {
            eprintln!("参数错误: {e}");
            std::process::exit(2);
        }
    };
    if !cfg!(windows) {
        println!("提示: msdk-bench 为 Windows 原生真机 HID 基准工具，请在 Windows 主机上连接盒子后运行。");
        return;
    }
    if let Err(e) = run_bench(&cfg) {
        eprintln!("执行失败: {e}");
        std::process::exit(1);
    }
}
