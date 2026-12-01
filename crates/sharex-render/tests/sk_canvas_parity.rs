//! `sharex_render::sk_canvas` against SkiaSharp 3.119: the scene `scripts/effect-parity/Program.cs fillscene` draws
//! (solid colour path fills, opaque, translucent and black, antialiased and aliased, Winding and EvenOdd, under
//! no clip, one antialiased clip and two), written there as `tests/golden/fill_scene.rgba`.
//!
//! The same scene on an unpremultiplied bitmap is `fill_scene_unpremul.rgba`, straight RGBA.
//!
//! To rewrite the goldens: `dotnet build scripts/effect-parity/EffectRef.csproj -c Release -o target/effect-ref/bin`,
//! then `target/effect-ref/bin/EffectRef fillscene crates/sharex-render/tests/golden/fill_scene.rgba` and
//! `... fillscene crates/sharex-render/tests/golden/fill_scene_unpremul.rgba unpremul`.

use sharex_render::sk_canvas::Canvas;
use sharex_render::sk_path::SkPath;
use tiny_skia::FillRule;

const W: u32 = 160;
const H: u32 = 120;

/// The scene's generator: the same linear congruential sequence as the C# side.
struct Gen(u32);

impl Gen {
    fn next(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(1664525).wrapping_add(1013904223);
        self.0 >> 8
    }

    fn coord(&mut self, range: u32) -> f32 {
        (self.next() % (range * 4 + 80)) as f32 / 4.0 - 10.0
    }
}

fn shape(canvas: &mut Canvas, g: &mut Gen, i: usize) {
    let kind = g.next() % 4;
    let a = [255u8, 255, 128, 40, 200][(g.next() % 5) as usize];
    let (r, gr, b) = ((g.next() % 256) as u8, (g.next() % 256) as u8, (g.next() % 256) as u8);
    let color = if i % 7 == 3 { [0, 0, 0, 255] } else { [r, gr, b, a] };
    let aa = g.next() % 5 != 0;
    let even_odd = g.next() % 3 == 0;
    let mut path = SkPath::new();
    match kind {
        0 => {
            let n = 3 + g.next() % 4;
            let (x, y) = (g.coord(W), g.coord(H));
            path.move_to(x, y);
            for _ in 1..n {
                let (x, y) = (g.coord(W), g.coord(H));
                path.line_to(x, y);
            }
            path.close();
        }
        1 => {
            let (cx, cy) = (g.coord(W), g.coord(H));
            path.add_circle(cx, cy, (g.next() % 80 + 1) as f32 / 4.0);
        }
        _ => {
            let (l, t) = (g.coord(W), g.coord(H));
            let (w, h) = ((g.next() % 240 + 4) as f32 / 4.0, (g.next() % 160 + 4) as f32 / 4.0);
            if kind == 2 {
                let (rx, ry) = ((g.next() % 40) as f32 / 4.0, (g.next() % 40) as f32 / 4.0);
                path.add_round_rect(l, t, l + w, t + h, rx, ry);
            } else {
                path.add_oval(l, t, l + w, t + h, 1);
            }
        }
    }
    let rule = if even_odd { FillRule::EvenOdd } else { FillRule::Winding };
    canvas.fill_path(&path, rule, color, aa);
}

fn draw(unpremul: bool) -> Vec<[u8; 4]> {
    let mut canvas = if unpremul { Canvas::new_unpremul(W, H) } else { Canvas::new(W, H) };
    let mut bg = SkPath::new();
    bg.add_rect(0.0, 0.0, W as f32, H as f32, 0);
    canvas.fill_path(&bg, FillRule::Winding, [20, 40, 60, 160], true);
    let mut g = Gen(12345);
    let mut i = 0;
    for _ in 0..40 {
        shape(&mut canvas, &mut g, i);
        i += 1;
    }
    canvas.save();
    let mut clip = SkPath::new();
    clip.add_round_rect(20.0, 15.0, W as f32 - 20.0, H as f32 - 15.0, 18.0, 18.0);
    canvas.clip_path(&clip, FillRule::Winding);
    for _ in 0..20 {
        shape(&mut canvas, &mut g, i);
        i += 1;
    }
    let mut clip = SkPath::new();
    clip.add_circle(W as f32 / 2.0, H as f32 / 2.0, 45.0);
    canvas.clip_path(&clip, FillRule::Winding);
    for _ in 0..15 {
        shape(&mut canvas, &mut g, i);
        i += 1;
    }
    canvas.restore();
    for _ in 0..10 {
        shape(&mut canvas, &mut g, i);
        i += 1;
    }
    // A whole-pixel rectangle clip, then a circle within it, with a translucent rectangle that crosses it.
    canvas.save();
    let mut clip = SkPath::new();
    clip.add_rect(12.0, 8.0, W as f32 - 12.0, H as f32 - 8.0, 0);
    canvas.clip_path(&clip, FillRule::Winding);
    for _ in 0..10 {
        shape(&mut canvas, &mut g, i);
        i += 1;
    }
    let mut clip = SkPath::new();
    clip.add_circle(W as f32 / 2.0, H as f32 / 2.0, 50.0);
    canvas.clip_path(&clip, FillRule::Winding);
    let mut cross = SkPath::new();
    cross.add_rect(30.5, 0.0, 200.0, 200.0, 0);
    canvas.fill_path(&cross, FillRule::Winding, [200, 100, 50, 128], true);
    for _ in 0..12 {
        shape(&mut canvas, &mut g, i);
        i += 1;
    }
    canvas.restore();
    canvas.into_pixels()
}

#[test]
fn fill_scene_matches_skiasharp() {
    compare("fill_scene.rgba", false);
}

#[test]
fn fill_scene_on_an_unpremultiplied_bitmap_matches_skiasharp() {
    compare("fill_scene_unpremul.rgba", true);
}

fn compare(golden: &str, unpremul: bool) {
    let golden = std::fs::read(format!("{}/tests/golden/{golden}", env!("CARGO_MANIFEST_DIR"))).expect("golden");
    let ours = draw(unpremul);
    let mut diffs = Vec::new();
    for (i, (p, q)) in ours.iter().zip(golden.chunks_exact(4)).enumerate() {
        if p[..] != q[..] {
            diffs.push((i as u32 % W, i as u32 / W, *p, [q[0], q[1], q[2], q[3]]));
        }
    }
    let max = diffs.iter().map(|d| (0..4).map(|c| (d.2[c] as i32 - d.3[c] as i32).abs()).max().unwrap()).max().unwrap_or(0);
    assert!(diffs.is_empty(), "{} pixels differ, by up to {max}; first: {:?}", diffs.len(), &diffs[..diffs.len().min(8)]);
}
