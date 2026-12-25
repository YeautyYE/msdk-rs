//! 并发演示：`Device` 内部由 `Arc` 共享，可直接 `clone()` 跨线程安全调用。
//!
//! 运行：`cargo run --release --example multithread`
//! 沙盒模拟：`cargo run --features mock --example multithread`

#![expect(clippy::print_stdout, reason = "CLI example outputs to terminal")]

use std::thread;

use msdk_rs::{Device, MsdkResult, OpenOptions};

fn worker(d: &Device, i: i32) {
    let dir = (i % 3) - 1;
    for _ in 0..5 {
        drop(d.move_r(dir * 40, dir * 20));
        drop(d.get_curr_mouse_pos2());
    }
}

fn main() -> MsdkResult<()> {
    let dev = msdk_rs::open(OpenOptions::default())?;
    let mut handles = Vec::new();
    for i in 0..4i32 {
        let d = dev.clone();
        handles.push(thread::spawn(move || worker(&d, i)));
    }
    for h in handles {
        drop(h.join());
    }
    drop(dev.release_all());
    println!("4 线程并发完成。");
    Ok(())
}
