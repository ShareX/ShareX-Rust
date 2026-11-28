//! Plays a file headless and prints what the engine does: `cargo run -p sharex-media --example probe -- <file>`.

use sharex_media::{Player, Status};
use std::time::{Duration, Instant};

fn wait(p: &Player, secs: f64) -> (usize, u64) {
    let (start, v0) = (Instant::now(), p.version());
    let mut frames = 0;
    while start.elapsed().as_secs_f64() < secs {
        if p.take_frame().is_some() {
            frames += 1;
        }
        std::thread::sleep(Duration::from_millis(8));
    }
    (frames, p.version() - v0)
}

fn main() {
    let path = std::env::args().nth(1).expect("a file");
    let t = Instant::now();
    let p = Player::open(path.as_ref()).expect("open");
    let info = loop {
        match p.status() {
            Status::Loading => std::thread::sleep(Duration::from_millis(5)),
            Status::Ready(info) => break info,
            other => {
                println!("status: {other:?} after {:?}", t.elapsed());
                return;
            }
        }
    };
    println!("ready in {:?}: {info:?}", t.elapsed());
    let (frames, changes) = wait(&p, 0.5);
    println!("paused 0.5s: {frames} frames, {changes} changes");
    p.play();
    let (frames, _) = wait(&p, 2.0);
    println!("played 2s: {frames} frames, at {:.3}, playing {}", p.position(), p.is_playing());
    p.seek(info.duration + 5.0);
    let (frames, _) = wait(&p, 1.0);
    println!("seek past end: {frames} frames, at {:.6}, ended {}, playing {}", p.position(), p.is_ended(), p.is_playing());
    p.pause();
    p.seek(10.0);
    wait(&p, 0.5);
    p.step(false);
    let (frames, _) = wait(&p, 0.5);
    println!("seek 10 then step back: {frames} frames, at {:.3}", p.position());
    let (frames, changes) = wait(&p, 1.0);
    println!("idle 1s: {frames} frames, {changes} changes");
}
