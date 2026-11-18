//! `imgalign A B X Y W H`: finds the offset (dx, dy) in -4..=4 at which region (X, Y, W, H) of A best matches B,
//! to measure layout shifts between the reference and the port.

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 7 {
        eprintln!("usage: imgalign A B X Y W H");
        std::process::exit(2);
    }
    let a = image::open(&args[1]).expect("A").into_rgba8();
    let b = image::open(&args[2]).expect("B").into_rgba8();
    let n: Vec<i64> = args[3..7].iter().map(|s| s.parse().unwrap()).collect();
    let (x, y, w, h) = (n[0], n[1], n[2], n[3]);
    let score = |dx: i64, dy: i64| -> u64 {
        let mut sum = 0u64;
        for yy in y..y + h {
            for xx in x..x + w {
                let (bx, by) = (xx + dx, yy + dy);
                if bx < 0 || by < 0 || bx >= b.width() as i64 || by >= b.height() as i64 {
                    sum += 255 * 3;
                    continue;
                }
                let pa = a.get_pixel(xx as u32, yy as u32);
                let pb = b.get_pixel(bx as u32, by as u32);
                sum += (0..3).map(|i| (pa[i] as i64 - pb[i] as i64).unsigned_abs()).sum::<u64>();
            }
        }
        sum
    };
    let mut results: Vec<(u64, i64, i64)> = Vec::new();
    for dy in -4..=4 {
        for dx in -4..=4 {
            results.push((score(dx, dy), dx, dy));
        }
    }
    results.sort();
    let zero = score(0, 0);
    println!("best: B is shifted by dx={} dy={} (error {}; at 0,0: {})", results[0].1, results[0].2, results[0].0, zero);
}
