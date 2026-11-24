//! Monitor test (`ShareX.Tools/Tools/MonitorTest/MonitorTestViewModel.cs` and `Controls/MonitorTestPatternControl.cs`):
//! the test modes and their settings, the patterns as pixels, and the moving bars' animation.
//!
//! Grayscale and RGB are solid colors and the moving bars are a few rectangles, which the window draws itself. The
//! gradient and the line and checkerboard patterns are rendered here as whole images at the monitor's pixel size, so
//! every pixel is exact: no dithering and no resampling of the tile.
//!
//! Ported from the logic of the earlier sharexrs port (`crates/sharex-tools/src/monitor_test.rs`), which was checked
//! against ShareX, and adapted to plain image buffers.

use image::RgbaImage;

/// `MonitorTestMode`, in the order of the mode buttons (and of Left and Right).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Grayscale,
    Rgb,
    Gradient,
    Pattern,
    Motion,
}

impl Mode {
    pub const ALL: [Mode; 5] = [Mode::Grayscale, Mode::Rgb, Mode::Gradient, Mode::Pattern, Mode::Motion];

    /// `SelectRelativeMode`: `offset` modes on, wrapping around at both ends.
    pub fn relative(self, offset: i32) -> Mode {
        let count = Self::ALL.len() as i32;
        let index = Self::ALL.iter().position(|m| *m == self).unwrap_or(0) as i32;
        Self::ALL[(index + offset).rem_euclid(count) as usize]
    }
}

/// `MonitorGradientDirection`, in the combo box's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GradientDirection {
    Horizontal,
    Vertical,
    ForwardDiagonal,
    BackwardDiagonal,
}

impl GradientDirection {
    pub const ALL: [GradientDirection; 4] = [Self::Horizontal, Self::Vertical, Self::ForwardDiagonal, Self::BackwardDiagonal];

    /// `CreateGradientBrush`: the start and end points relative to the bounds.
    pub fn relative_points(self) -> ((f64, f64), (f64, f64)) {
        match self {
            Self::Horizontal => ((0.0, 0.5), (1.0, 0.5)),
            Self::Vertical => ((0.5, 0.0), (0.5, 1.0)),
            Self::ForwardDiagonal => ((0.0, 0.0), (1.0, 1.0)),
            Self::BackwardDiagonal => ((1.0, 0.0), (0.0, 1.0)),
        }
    }
}

/// `MonitorPattern`, in the combo box's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Pattern {
    HorizontalLines,
    VerticalLines,
    Checkerboard,
}

impl Pattern {
    pub const ALL: [Pattern; 3] = [Self::HorizontalLines, Self::VerticalLines, Self::Checkerboard];
}

/// `MonitorMotionDirection`, in the combo box's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MotionDirection {
    VerticalBars,
    HorizontalBars,
}

impl MotionDirection {
    pub const ALL: [MotionDirection; 2] = [Self::VerticalBars, Self::HorizontalBars];
}

/// An sRGB color with straight (not premultiplied) alpha.
pub type Rgba = [u8; 4];

pub const WHITE: Rgba = [255, 255, 255, 255];
pub const BLACK: Rgba = [0, 0, 0, 255];

/// The Brightness, Red, Green and Blue sliders (`Minimum="0" Maximum="255"`).
pub const CHANNEL_MAX: f64 = 255.0;
/// The Cell size slider (`Minimum="1" Maximum="100"`).
pub const PATTERN_SIZE_MIN: f64 = 1.0;
pub const PATTERN_SIZE_MAX: f64 = 100.0;
/// The Speed slider (`Minimum="100" Maximum="2000"`), and the clamp `OnAnimationTick` and the mouse wheel apply.
pub const MOTION_SPEED_MIN: f64 = 100.0;
pub const MOTION_SPEED_MAX: f64 = 2000.0;
/// How much one wheel notch changes the speed (`OnSurfacePointerWheelChanged`).
pub const MOTION_SPEED_WHEEL_STEP: f64 = 50.0;
/// `DrawMotion`'s `barSize`: each bar and each gap between bars, in device independent pixels.
pub const MOTION_BAR_SIZE: f64 = 50.0;

/// `MonitorTestViewModel`'s settings, with its defaults.
#[derive(Debug, Clone, PartialEq)]
pub struct MonitorTest {
    pub mode: Mode,
    pub gray: f64,
    pub red: f64,
    pub green: f64,
    pub blue: f64,
    pub gradient_start: Rgba,
    pub gradient_end: Rgba,
    pub gradient_direction: GradientDirection,
    pub pattern: Pattern,
    pub pattern_size: f64,
    pub motion_direction: MotionDirection,
    pub motion_speed: f64,
}

impl Default for MonitorTest {
    fn default() -> Self {
        MonitorTest {
            mode: Mode::Grayscale,
            gray: 255.0,
            red: 255.0,
            green: 0.0,
            blue: 0.0,
            gradient_start: WHITE,
            gradient_end: BLACK,
            gradient_direction: GradientDirection::Vertical,
            pattern: Pattern::HorizontalLines,
            pattern_size: 5.0,
            motion_direction: MotionDirection::VerticalBars,
            motion_speed: 500.0,
        }
    }
}

/// `ToByte`: clamped to 0 to 255 and rounded half to even, as `Math.Round` does.
pub fn to_byte(v: f64) -> u8 {
    v.clamp(0.0, 255.0).round_ties_even() as u8
}

/// `RgbText`, `GradientStartText`, `GradientEndText`: `#RRGGBB`, without the alpha.
pub fn hex(c: Rgba) -> String {
    format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2])
}

/// A slider's value as `StringFormat={}{0:0}` shows it: rounded half away from zero, as .NET's custom formats round.
pub fn format_value(v: f64) -> String {
    format!("{}", v.round() as i64)
}

/// `OnAnimationTick`: the offset after `elapsed_seconds` more at `speed` pixels per second (clamped to 100 to 2000).
pub fn advance_motion(offset: f64, elapsed_seconds: f64, speed: f64) -> f64 {
    offset + elapsed_seconds * speed.clamp(MOTION_SPEED_MIN, MOTION_SPEED_MAX)
}

/// `OnSurfacePointerWheelChanged`: one notch up is 50 pixels per second faster, one down 50 slower, within 100 to 2000.
/// `delta_y` is the wheel's vertical delta, positive when scrolled up; only its sign counts.
pub fn wheel_speed(speed: f64, delta_y: f64) -> f64 {
    let direction = if delta_y > 0.0 {
        1.0
    } else if delta_y < 0.0 {
        -1.0
    } else {
        0.0
    };
    (speed + direction * MOTION_SPEED_WHEEL_STEP).clamp(MOTION_SPEED_MIN, MOTION_SPEED_MAX)
}

/// `DrawMotion`: where each black bar starts along the motion axis, for an `extent` (the width for vertical bars, the
/// height for horizontal ones). Bars are 50 wide with 50 between them; the first may start off screen.
pub fn motion_bar_starts(offset: f64, extent: f64) -> Vec<f64> {
    let period = MOTION_BAR_SIZE * 2.0;
    // C#'s `%` keeps the sign of the dividend, as Rust's does; the offset only grows, so it is never negative.
    let mut p = offset % period - MOTION_BAR_SIZE;
    let mut starts = Vec::new();
    while p < extent {
        starts.push(p);
        p += period;
    }
    starts
}

/// `DrawPattern`'s `size`: the cell size in device independent pixels, rounded half to even and at least 1.
pub fn pattern_cell(size: f64) -> f64 {
    size.round_ties_even().max(1.0)
}

/// The cell size in device pixels for a monitor with `scale` device pixels per device independent pixel, so every
/// line and square is a whole number of pixels.
pub fn pattern_cell_pixels(size: f64, scale: f64) -> u32 {
    (pattern_cell(size) * scale).round().max(1.0) as u32
}

impl MonitorTest {
    /// `RgbColor`: the RGB mode's color, opaque.
    pub fn rgb_color(&self) -> Rgba {
        [to_byte(self.red), to_byte(self.green), to_byte(self.blue), 255]
    }

    /// The `RgbColor` setter: a color picked for the RGB mode sets Red, Green and Blue; its alpha is ignored.
    pub fn set_rgb_color(&mut self, c: Rgba) {
        self.red = f64::from(c[0]);
        self.green = f64::from(c[1]);
        self.blue = f64::from(c[2]);
    }

    /// The color the Grayscale or RGB mode fills the screen with; `None` for the other modes.
    pub fn solid_color(&self) -> Option<Rgba> {
        match self.mode {
            Mode::Grayscale => {
                let g = to_byte(self.gray);
                Some([g, g, g, 255])
            }
            Mode::Rgb => Some(self.rgb_color()),
            _ => None,
        }
    }

    /// What the Gradient or Pattern mode draws at `scale`, as a key that changes exactly when the image would.
    /// `None` for the modes the window draws itself.
    pub fn image_key(&self, scale: f64) -> Option<ImageKey> {
        match self.mode {
            Mode::Gradient => Some(ImageKey::Gradient { start: self.gradient_start, end: self.gradient_end, direction: self.gradient_direction }),
            Mode::Pattern => Some(ImageKey::Pattern { pattern: self.pattern, cell: pattern_cell_pixels(self.pattern_size, scale) }),
            _ => None,
        }
    }
}

/// A Gradient or Pattern mode image: everything it depends on besides its size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ImageKey {
    Gradient { start: Rgba, end: Rgba, direction: GradientDirection },
    Pattern { pattern: Pattern, cell: u32 },
}

impl ImageKey {
    /// The image at `width` x `height` device pixels, opaque.
    pub fn render(&self, width: u32, height: u32) -> RgbaImage {
        match *self {
            ImageKey::Gradient { start, end, direction } => render_gradient(start, end, direction, width, height),
            ImageKey::Pattern { pattern, cell } => render_pattern(pattern, cell, width, height),
        }
    }
}

/// `DrawPattern`: white, with the black part of a `2 * cell` square tile repeated from the top-left corner: the top
/// half of each tile for horizontal lines, the left half for vertical lines, and the top-left and bottom-right
/// quarters for the checkerboard. `cell` is in device pixels.
pub fn render_pattern(pattern: Pattern, cell: u32, width: u32, height: u32) -> RgbaImage {
    let cell = cell.max(1) as usize;
    let period = cell * 2;
    let (w, h) = (width as usize, height as usize);
    if w == 0 || h == 0 {
        return RgbaImage::new(width, height);
    }
    // The two rows the pattern is made of: the first half of each tile's rows, and the second half.
    let row = |black_at: &dyn Fn(usize) -> bool| -> Vec<u8> { (0..w).flat_map(|x| if black_at(x) { BLACK } else { WHITE }).collect() };
    let (top, bottom) = match pattern {
        Pattern::HorizontalLines => (row(&|_| true), row(&|_| false)),
        Pattern::VerticalLines => {
            let r = row(&|x| x % period < cell);
            (r.clone(), r)
        }
        Pattern::Checkerboard => (row(&|x| x % period < cell), row(&|x| x % period >= cell)),
    };
    let mut data = vec![0u8; w * h * 4];
    for (y, out) in data.chunks_exact_mut(w * 4).enumerate() {
        out.copy_from_slice(if y % period < cell { &top } else { &bottom });
    }
    RgbaImage::from_raw(width, height, data).expect("the buffer is width x height x 4")
}

/// `CreateGradientBrush` over a black background (the window's `Grid Background="Black"`): a linear gradient from
/// `start` at the start point to `end` at the end point, with the lines of equal color at right angles to the line
/// between them, clamped beyond both ends. Colors are mixed in sRGB with straight alpha, as Skia does, then laid over
/// black. Each pixel is taken at its center.
pub fn render_gradient(start: Rgba, end: Rgba, direction: GradientDirection, width: u32, height: u32) -> RgbaImage {
    let (w, h) = (width as usize, height as usize);
    let mut data = vec![0u8; w * h * 4];
    if w == 0 || h == 0 {
        return RgbaImage::from_raw(width, height, data).expect("empty");
    }
    let ((sx, sy), (ex, ey)) = direction.relative_points();
    let (sx, sy, ex, ey) = (sx * width as f64, sy * height as f64, ex * width as f64, ey * height as f64);
    let (dx, dy) = (ex - sx, ey - sy);
    let length_squared = dx * dx + dy * dy;
    // t = ((x + 0.5 - sx) * dx + (y + 0.5 - sy) * dy) / |d|², linear in x and in y.
    let (tx, ty) = (dx / length_squared, dy / length_squared);
    let t0 = ((0.5 - sx) * dx + (0.5 - sy) * dy) / length_squared;
    let color = |t: f64| -> [u8; 4] {
        let t = t.clamp(0.0, 1.0);
        let mix = |a: u8, b: u8| f64::from(a) + (f64::from(b) - f64::from(a)) * t;
        let alpha = mix(start[3], end[3]) / 255.0;
        let channel = |i: usize| (mix(start[i], end[i]) * alpha).round().clamp(0.0, 255.0) as u8;
        [channel(0), channel(1), channel(2), 255]
    };
    if ty == 0.0 {
        // Horizontal: every row is the same.
        let row: Vec<u8> = (0..w).flat_map(|x| color(t0 + tx * x as f64)).collect();
        for out in data.chunks_exact_mut(w * 4) {
            out.copy_from_slice(&row);
        }
    } else if tx == 0.0 {
        // Vertical: every row is one color.
        for (y, out) in data.chunks_exact_mut(w * 4).enumerate() {
            let c = color(t0 + ty * y as f64);
            for px in out.chunks_exact_mut(4) {
                px.copy_from_slice(&c);
            }
        }
    } else {
        for (y, out) in data.chunks_exact_mut(w * 4).enumerate() {
            let row_t = t0 + ty * y as f64;
            for (x, px) in out.chunks_exact_mut(4).enumerate() {
                px.copy_from_slice(&color(row_t + tx * x as f64));
            }
        }
    }
    RgbaImage::from_raw(width, height, data).expect("the buffer is width x height x 4")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel(img: &RgbaImage, x: u32, y: u32) -> Rgba {
        img.get_pixel(x, y).0
    }

    #[test]
    fn defaults_match_the_view_model() {
        let t = MonitorTest::default();
        assert_eq!(t.mode, Mode::Grayscale);
        assert_eq!((t.gray, t.red, t.green, t.blue), (255.0, 255.0, 0.0, 0.0));
        assert_eq!((t.gradient_start, t.gradient_end, t.gradient_direction), (WHITE, BLACK, GradientDirection::Vertical));
        assert_eq!((t.pattern, t.pattern_size), (Pattern::HorizontalLines, 5.0));
        assert_eq!((t.motion_direction, t.motion_speed), (MotionDirection::VerticalBars, 500.0));
        assert_eq!(t.solid_color(), Some(WHITE));
        assert_eq!(hex(t.rgb_color()), "#FF0000");
    }

    #[test]
    fn relative_mode_wraps_both_ways() {
        assert_eq!(Mode::Grayscale.relative(1), Mode::Rgb);
        assert_eq!(Mode::Grayscale.relative(-1), Mode::Motion);
        assert_eq!(Mode::Motion.relative(1), Mode::Grayscale);
        assert_eq!(Mode::Pattern.relative(-1), Mode::Gradient);
    }

    #[test]
    fn bytes_round_half_to_even_and_clamp() {
        assert_eq!(to_byte(127.5), 128);
        assert_eq!(to_byte(126.5), 126);
        assert_eq!(to_byte(-3.0), 0);
        assert_eq!(to_byte(300.0), 255);
        // The label rounds half away from zero, as `{0:0}` does.
        assert_eq!(format_value(126.5), "127");
        assert_eq!(format_value(537.4), "537");
    }

    #[test]
    fn hex_drops_alpha() {
        assert_eq!(hex([255, 0, 16, 255]), "#FF0010");
        assert_eq!(hex([1, 2, 3, 0]), "#010203");
    }

    #[test]
    fn solid_colors_follow_the_mode() {
        let mut t = MonitorTest { gray: 127.5, ..Default::default() };
        assert_eq!(t.solid_color(), Some([128, 128, 128, 255]));
        t.mode = Mode::Rgb;
        t.set_rgb_color([10, 20, 30, 40]);
        assert_eq!(t.solid_color(), Some([10, 20, 30, 255]));
        t.mode = Mode::Gradient;
        assert_eq!(t.solid_color(), None);
    }

    #[test]
    fn motion_advances_by_time_and_clamped_speed() {
        assert_eq!(advance_motion(0.0, 0.5, 500.0), 250.0);
        assert_eq!(advance_motion(10.0, 0.5, 5000.0), 1010.0);
        assert_eq!(advance_motion(0.0, 1.0, 1.0), 100.0);
    }

    #[test]
    fn the_wheel_steps_speed_by_its_sign() {
        assert_eq!(wheel_speed(500.0, 120.0), 550.0);
        assert_eq!(wheel_speed(500.0, -0.1), 450.0);
        assert_eq!(wheel_speed(500.0, 0.0), 500.0);
        assert_eq!(wheel_speed(1990.0, 1.0), 2000.0);
        assert_eq!(wheel_speed(120.0, -1.0), 100.0);
    }

    #[test]
    fn motion_bars_start_half_a_period_back() {
        assert_eq!(motion_bar_starts(0.0, 250.0), vec![-50.0, 50.0, 150.0]);
        assert_eq!(motion_bar_starts(130.0, 200.0), vec![-20.0, 80.0, 180.0]);
        assert!(motion_bar_starts(0.0, -60.0).is_empty());
    }

    #[test]
    fn pattern_cells_are_whole_pixels() {
        assert_eq!(pattern_cell(2.5), 2.0);
        assert_eq!(pattern_cell(0.2), 1.0);
        assert_eq!(pattern_cell_pixels(5.0, 1.0), 5);
        assert_eq!(pattern_cell_pixels(1.0, 1.5), 2);
        assert_eq!(pattern_cell_pixels(3.0, 1.25), 4);
    }

    #[test]
    fn horizontal_lines_are_black_on_top_of_each_tile() {
        let img = render_pattern(Pattern::HorizontalLines, 2, 5, 8);
        for x in 0..5 {
            assert_eq!([pixel(&img, x, 0), pixel(&img, x, 1), pixel(&img, x, 2), pixel(&img, x, 3), pixel(&img, x, 4)], [BLACK, BLACK, WHITE, WHITE, BLACK]);
        }
    }

    #[test]
    fn vertical_lines_are_black_on_the_left_of_each_tile() {
        let img = render_pattern(Pattern::VerticalLines, 1, 4, 3);
        for y in 0..3 {
            assert_eq!([pixel(&img, 0, y), pixel(&img, 1, y), pixel(&img, 2, y), pixel(&img, 3, y)], [BLACK, WHITE, BLACK, WHITE]);
        }
    }

    #[test]
    fn empty_images_render() {
        assert_eq!(render_pattern(Pattern::Checkerboard, 2, 0, 4).dimensions(), (0, 4));
        assert_eq!(render_gradient(WHITE, BLACK, GradientDirection::ForwardDiagonal, 4, 0).dimensions(), (4, 0));
    }

    #[test]
    fn checkerboard_starts_black_in_the_corner() {
        let img = render_pattern(Pattern::Checkerboard, 2, 8, 8);
        assert_eq!(pixel(&img, 0, 0), BLACK);
        assert_eq!(pixel(&img, 1, 1), BLACK);
        assert_eq!(pixel(&img, 2, 0), WHITE);
        assert_eq!(pixel(&img, 0, 2), WHITE);
        assert_eq!(pixel(&img, 2, 2), BLACK);
        assert_eq!(pixel(&img, 7, 5), WHITE);
    }

    #[test]
    fn gradients_run_between_their_points() {
        // Vertical (the default): white at the top, black at the bottom, one color per row. Over 255 rows each row's
        // center is half a step past a whole value (254.5 at the top), which rounds up.
        let img = render_gradient(WHITE, BLACK, GradientDirection::Vertical, 3, 255);
        assert_eq!(pixel(&img, 0, 0), [255, 255, 255, 255]);
        assert_eq!(pixel(&img, 2, 0), [255, 255, 255, 255]);
        assert_eq!(pixel(&img, 1, 1), [254, 254, 254, 255]);
        assert_eq!(pixel(&img, 1, 127), [128, 128, 128, 255]);
        assert_eq!(pixel(&img, 0, 254), [1, 1, 1, 255]);

        let img = render_gradient(BLACK, WHITE, GradientDirection::Horizontal, 255, 2);
        assert_eq!(pixel(&img, 0, 1), [1, 1, 1, 255]);
        assert_eq!(pixel(&img, 0, 0), pixel(&img, 0, 1));
        assert_eq!(pixel(&img, 253, 0), [254, 254, 254, 255]);
        assert_eq!(pixel(&img, 254, 0), [255, 255, 255, 255]);

        // Diagonals: from the top-left (forward) or top-right (backward) corner; the middle is half way.
        let img = render_gradient(BLACK, WHITE, GradientDirection::ForwardDiagonal, 100, 50);
        assert!(pixel(&img, 0, 0)[0] < 3);
        assert!(pixel(&img, 99, 49)[0] > 252);
        assert!((pixel(&img, 50, 25)[0] as i32 - 128).abs() <= 2);
        let img = render_gradient(BLACK, WHITE, GradientDirection::BackwardDiagonal, 100, 50);
        assert!(pixel(&img, 99, 0)[0] < 3);
        assert!(pixel(&img, 0, 49)[0] > 252);
        // The lines of equal color are at right angles to the line from (100, 0) to (0, 50), so they run along (1, 2):
        // (40, 20) and (50, 40) are on the same line.
        let a = pixel(&img, 40, 20)[0] as i32;
        let b = pixel(&img, 50, 40)[0] as i32;
        assert!((a - b).abs() <= 1, "{a} vs {b}");
    }

    #[test]
    fn translucent_gradient_colors_are_laid_over_black() {
        let img = render_gradient([255, 255, 255, 128], [255, 255, 255, 128], GradientDirection::Vertical, 1, 1);
        assert_eq!(pixel(&img, 0, 0), [128, 128, 128, 255]);
    }

    #[test]
    fn image_keys_follow_the_mode_and_scale() {
        let mut t = MonitorTest::default();
        assert_eq!(t.image_key(1.0), None);
        t.mode = Mode::Pattern;
        t.pattern_size = 3.0;
        assert_eq!(t.image_key(1.5), Some(ImageKey::Pattern { pattern: Pattern::HorizontalLines, cell: 5 }));
        t.mode = Mode::Gradient;
        assert_eq!(t.image_key(1.0), Some(ImageKey::Gradient { start: WHITE, end: BLACK, direction: GradientDirection::Vertical }));
        let img = t.image_key(1.0).unwrap().render(4, 2);
        assert_eq!(img.dimensions(), (4, 2));
        t.mode = Mode::Motion;
        assert_eq!(t.image_key(1.0), None);
    }
}
