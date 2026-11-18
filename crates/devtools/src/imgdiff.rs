//! `imgdiff A B OUT [threshold]`: compares two screenshots pixel by pixel. Writes OUT with differing pixels in
//! magenta over a dimmed copy of A, prints the number of differing pixels and the bounding box of differences.

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 4 {
        eprintln!("usage: imgdiff A B OUT [threshold]");
        std::process::exit(2);
    }
    let a = image::open(&args[1]).expect("A").into_rgba8();
    let b = image::open(&args[2]).expect("B").into_rgba8();
    let threshold: i32 = args.get(4).and_then(|t| t.parse().ok()).unwrap_or(8);
    let (w, h) = (a.width().min(b.width()), a.height().min(b.height()));
    if a.dimensions() != b.dimensions() {
        println!("size differs: {:?} vs {:?}", a.dimensions(), b.dimensions());
    }
    let mut out = image::RgbaImage::new(w, h);
    let mut count = 0u64;
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    for y in 0..h {
        for x in 0..w {
            let pa = a.get_pixel(x, y);
            let pb = b.get_pixel(x, y);
            let d = (0..3).map(|i| (pa[i] as i32 - pb[i] as i32).abs()).max().unwrap();
            if d > threshold {
                count += 1;
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x);
                y1 = y1.max(y);
                out.put_pixel(x, y, image::Rgba([255, 0, 255, 255]));
            } else {
                out.put_pixel(x, y, image::Rgba([pa[0] / 3, pa[1] / 3, pa[2] / 3, 255]));
            }
        }
    }
    out.save(&args[3]).expect("save");
    if count == 0 {
        println!("identical (threshold {threshold})");
    } else {
        println!("{count} pixels differ (threshold {threshold}); bounds x {x0}..{x1}, y {y0}..{y1}");
    }
}
