//! Right-to-left text in a line GPUI's Windows text system laid out (#1284).
//!
//! GPUI's DirectWrite text system shapes Arabic, Hebrew and Persian correctly (contextual forms, ligatures, marks and
//! mirrored brackets all come from DirectWrite), but its `DrawGlyphRun` callback ignores each run's bidi level and the
//! position DirectWrite gives it: it places every run's glyphs left to right, in the order the runs come, which is
//! logical order. A right-to-left word is drawn back to front, so its joining forms face away from each other and it
//! looks unjoined, and a number in an Arabic sentence lands on the wrong side.
//!
//! [`reorder`] puts such a line in visual order, as GPUI's Linux text system (cosmic-text) already gives it: glyphs left
//! to right in x, consecutive glyphs of one font in one run. The levels come from the Unicode Bidirectional Algorithm
//! (UAX #9) with a left-to-right paragraph, the default reading direction of the DirectWrite text format GPUI shapes
//! with, so the glyphs DirectWrite mirrored are the ones this places right to left. It is also what C# ShareX shows:
//! its windows keep Avalonia's `FlowDirection.LeftToRight`, whose paragraph level is 0.
//!
//! GPUI's layout keeps only glyph positions, not advances. Each cluster (the glyphs of one text position) keeps its
//! width, from where the next cluster starts. Inside a right-to-left cluster, a base glyph followed by marks, each
//! glyph after the first gets its design advance (0 for a mark) and the first one the rest; the cluster is mirrored
//! with those, so a mark DirectWrite offset over its base stays over it. An invisible format character (a zero width
//! non-joiner in Persian, a bidi mark) has no advance but DirectWrite gives its glyph an offset, so its cluster takes no
//! width and the cluster before it ends where the next visible one starts. Where the positions don't add up that way
//! (a cluster would end before it starts, as an emoji sequence's layered glyphs inside right-to-left text do), the
//! line keeps GPUI's layout rather than a wrong one.
//!
//! The order comes from the characters, not the glyphs, so a character DirectWrite draws as nothing (a left-to-right
//! mark between two Hebrew letters) still separates what it separates. GPUI lays out each piece of a line between line
//! or paragraph separators (U+2028, U+2029) on its own, one after the other, and so does this.
//!
//! On Linux GPUI's text system (cosmic-text) already gives visual order, but it takes each paragraph's direction from
//! its first strong character (UAX #9 rules P2 and P3), so an all-Arabic caption is a right-to-left paragraph and its
//! trailing "..." lands on the left (#1294). [`with_left_to_right_paragraphs`] puts a left-to-right mark at the start
//! of each paragraph of such text before it is shaped, and [`without_marks`] takes the marks' glyphs out of the layout
//! after, so Linux lays it out as Windows and C# do.

use crate::bidi::has_right_to_left;
use gpui::{FontId, FontRun, GlyphId, LineLayout, ShapedGlyph, ShapedGlyphs, ShapedRun, point, px};
use unicode_bidi::{BidiClass, BidiInfo, Level, bidi_class};

/// U+200E LEFT-TO-RIGHT MARK: a strong left-to-right character with no glyph and no advance.
const LRM: &str = "\u{200E}";

/// `text` with a left-to-right mark at the start of each paragraph (the text, and the text after each paragraph
/// separator, bidi class B) that isn't empty, and the bytes of `text` the marks go before, in order; `None` when `text`
/// has no right-to-left text, whose paragraphs are left to right as they are. cosmic-text then takes every paragraph
/// as left to right, as DirectWrite's left-to-right reading direction and Avalonia's `FlowDirection.LeftToRight` do.
pub fn with_left_to_right_paragraphs(text: &str) -> Option<(String, Vec<usize>)> {
    if !has_right_to_left(text) {
        return None;
    }
    let mut marked = String::with_capacity(text.len() + LRM.len());
    let mut marks = Vec::new();
    let mut paragraph_start = true;
    for (i, c) in text.char_indices() {
        let separator = bidi_class(c) == BidiClass::B;
        if paragraph_start && !separator {
            marked.push_str(LRM);
            marks.push(i);
            paragraph_start = false;
        }
        marked.push(c);
        paragraph_start |= separator;
    }
    Some((marked, marks))
}

/// `runs` (font runs over a text) over the text [`with_left_to_right_paragraphs`] made of it, the marks before the
/// bytes `marks`: each mark is shaped in the font of the character it stands before.
pub fn runs_with_marks(runs: &[FontRun], marks: &[usize]) -> Vec<FontRun> {
    let mut start = 0;
    runs.iter()
        .map(|run| {
            let end = start + run.len;
            let inside = marks.iter().filter(|&&m| m >= start && m < end).count();
            start = end;
            FontRun { len: run.len + inside * LRM.len(), font_id: run.font_id }
        })
        .collect()
}

/// `layout`, of the text [`with_left_to_right_paragraphs`] made of `text` (the marks before its bytes `marks`), as a
/// layout of `text`: the marks' glyphs dropped and every other glyph's index moved back to its byte in `text`. A mark
/// has no advance, so nothing else moves.
pub fn without_marks(text: &str, marks: &[usize], layout: LineLayout) -> LineLayout {
    // Where each mark starts in the marked text.
    let starts: Vec<usize> = marks.iter().enumerate().map(|(n, &m)| m + n * LRM.len()).collect();
    let runs = layout
        .runs
        .into_iter()
        .filter_map(|run| {
            let glyphs: Vec<ShapedGlyph> = run
                .glyphs
                .into_iter()
                .filter_map(|glyph| {
                    // The marks at or before the glyph's byte; the glyph is a mark's if its byte is in the last.
                    let before = starts.partition_point(|&s| s <= glyph.index);
                    if before > 0 && glyph.index < starts[before - 1] + LRM.len() {
                        return None;
                    }
                    Some(ShapedGlyph { index: glyph.index - before * LRM.len(), ..glyph })
                })
                .collect();
            (!glyphs.is_empty()).then_some(ShapedRun { font_id: run.font_id, glyphs: ShapedGlyphs::from_vec(glyphs) })
        })
        .collect();
    LineLayout { runs, len: text.len(), ..layout }
}

/// One text position's glyphs as GPUI placed them.
struct Cluster {
    index: usize,
    /// Where its first character stands in visual order.
    rank: usize,
    width: f32,
    level: Level,
    /// A default ignorable character: no advance, and its glyph's position isn't where the next cluster starts.
    ignorable: bool,
    /// Each glyph with its font and its x from the cluster's start.
    glyphs: Vec<(FontId, ShapedGlyph, f32)>,
}

/// `layout` (of `text`, as GPUI's Windows text system laid it out) in visual order. `design_advance` gives a glyph's
/// advance in pixels at the layout's size, from the font's metrics.
pub fn reorder(text: &str, layout: LineLayout, design_advance: impl Fn(FontId, GlyphId) -> f32) -> LineLayout {
    if !has_right_to_left(text) {
        return layout;
    }
    let (levels, ranks) = visual_ranks(text);

    let mut clusters: Vec<Cluster> = Vec::new();
    let mut starts: Vec<f32> = Vec::new();
    for run in &layout.runs {
        for glyph in &run.glyphs {
            let x = f32::from(glyph.position.x);
            match clusters.last_mut() {
                Some(cluster) if cluster.index == glyph.index => {
                    let start = starts[starts.len() - 1];
                    cluster.glyphs.push((run.font_id, glyph.clone(), x - start));
                }
                _ => {
                    clusters.push(Cluster {
                        index: glyph.index,
                        rank: ranks.get(glyph.index).copied().unwrap_or(usize::MAX),
                        width: 0.0,
                        level: levels.get(glyph.index).copied().unwrap_or_else(Level::ltr),
                        ignorable: text.get(glyph.index..).and_then(|t| t.chars().next()).is_some_and(default_ignorable),
                        glyphs: vec![(run.font_id, glyph.clone(), 0.0)],
                    });
                    starts.push(x);
                }
            }
        }
    }
    if clusters.iter().all(|c| c.level.is_ltr()) {
        return layout;
    }
    // A cluster ends where the next visible one starts, in the order GPUI placed them.
    let mut end = f32::from(layout.width);
    for (cluster, &start) in clusters.iter_mut().zip(&starts).rev() {
        if cluster.ignorable {
            continue;
        }
        if end < start - 0.01 {
            return layout;
        }
        cluster.width = (end - start).max(0.0);
        end = start;
    }
    clusters.sort_by_key(|c| c.rank);

    let mut runs: Vec<ShapedRun> = Vec::new();
    let mut x = 0.0f32;
    for cluster in &clusters {
        let rtl = cluster.level.is_rtl();
        // Advances inside a right-to-left cluster: the design advance after the first glyph, the rest for the first.
        let rest: f32 = if rtl {
            cluster.glyphs.iter().skip(1).map(|(font, glyph, _)| design_advance(*font, glyph.id)).sum()
        } else {
            0.0
        };
        for (i, (font_id, glyph, offset)) in cluster.glyphs.iter().enumerate() {
            let glyph_x = if rtl {
                let advance = if i == 0 { cluster.width - rest } else { design_advance(*font_id, glyph.id) };
                x + cluster.width - offset - advance
            } else {
                x + offset
            };
            let glyph = ShapedGlyph { position: point(px(glyph_x), glyph.position.y), ..glyph.clone() };
            match runs.last_mut() {
                Some(run) if run.font_id == *font_id => run.glyphs.push(glyph),
                _ => runs.push(ShapedRun { font_id: *font_id, glyphs: ShapedGlyphs::from_vec(vec![glyph]) }),
            }
        }
        x += cluster.width;
    }

    LineLayout { runs, ..layout }
}

/// Unicode's `Default_Ignorable_Code_Point`: characters drawn as nothing, with no advance.
fn default_ignorable(c: char) -> bool {
    matches!(
        c,
        '\u{00AD}'
            | '\u{034F}'
            | '\u{061C}'
            | '\u{115F}'..='\u{1160}'
            | '\u{17B4}'..='\u{17B5}'
            | '\u{180B}'..='\u{180F}'
            | '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{206F}'
            | '\u{3164}'
            | '\u{FE00}'..='\u{FE0F}'
            | '\u{FEFF}'
            | '\u{FFA0}'
            | '\u{FFF0}'..='\u{FFF8}'
            | '\u{1BCA0}'..='\u{1BCA3}'
            | '\u{1D173}'..='\u{1D17A}'
            | '\u{E0000}'..='\u{E0FFF}'
    )
}

/// Each byte's level after rule L1 (trailing white space and separators to the paragraph's level), with a
/// left-to-right paragraph, and the place of the character starting at each byte in visual order (rule L2). Each piece
/// up to one of GPUI's line separators is a paragraph of its own and comes after the one before it, as DirectWrite
/// lays them out.
fn visual_ranks(text: &str) -> (Vec<Level>, Vec<usize>) {
    let mut levels = vec![Level::ltr(); text.len()];
    let mut ranks = vec![usize::MAX; text.len()];
    let mut placed = 0;
    let mut offset = 0;
    for segment in text.split_inclusive(['\u{2028}', '\u{2029}']) {
        let info = BidiInfo::new(segment, Some(Level::ltr()));
        for paragraph in &info.paragraphs {
            let range = paragraph.range.clone();
            let line = info.reordered_levels(paragraph, range.clone());
            levels[offset + range.start..offset + range.end].copy_from_slice(&line[range]);
        }
        let starts: Vec<usize> = segment.char_indices().map(|(i, _)| offset + i).collect();
        let char_levels: Vec<Level> = starts.iter().map(|&i| levels[i]).collect();
        for (rank, logical) in BidiInfo::reorder_visual(&char_levels).into_iter().enumerate() {
            ranks[starts[logical]] = placed + rank;
        }
        placed += starts.len();
        offset += segment.len();
    }
    (levels, ranks)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::Pixels;

    const FONT: FontId = FontId(0);

    /// A layout as GPUI's Windows text system gives it: each glyph `(index, id, x, y)` in one run, in logical order.
    fn layout(glyphs: &[(usize, u32, f32, f32)], width: f32) -> LineLayout {
        LineLayout {
            font_size: px(20.0),
            width: px(width),
            ascent: px(18.0),
            descent: px(5.0),
            runs: vec![ShapedRun {
                font_id: FONT,
                glyphs: glyphs
                    .iter()
                    .map(|&(index, id, x, y)| ShapedGlyph {
                        id: GlyphId(id),
                        position: point(px(x), px(y)),
                        index,
                        is_emoji: false,
                    })
                    .collect(),
            }],
            len: 0,
        }
    }

    /// `(index, x, y)` of each glyph in the order the layout paints them.
    fn placed(layout: &LineLayout) -> Vec<(usize, f32, f32)> {
        layout
            .runs
            .iter()
            .flat_map(|run| run.glyphs.iter())
            .map(|g| (g.index, (f32::from(g.position.x) * 100.0).round() / 100.0, f32::from(g.position.y)))
            .collect()
    }

    fn no_marks(_: FontId, _: GlyphId) -> f32 {
        0.0
    }

    #[test]
    fn left_to_right_lines_are_kept_as_they_are() {
        assert!(!has_right_to_left("Application settings"));
        assert!(!has_right_to_left("Größe 123 ٣"), "Arabic-Indic digits alone stay left to right");
        assert!(has_right_to_left("إعدادات"));
        assert!(has_right_to_left("שלום"));
        assert!(has_right_to_left("a\u{202B}b\u{202C}"));
        let original = || layout(&[(0, 68, 0.0, 0.0), (1, 69, 10.18, 0.0)], 21.0);
        assert_eq!(placed(&reorder("ab", original(), no_marks)), placed(&original()));
    }

    /// "مرحبا" as DirectWrite shapes it in Segoe UI at 20 px, which GPUI places from the left in logical order.
    #[test]
    fn a_right_to_left_word_reads_from_the_right() {
        let marhaba = "مرحبا";
        let original = layout(
            &[(0, 2287, 0.0, 0.0), (2, 2828, 11.70, 0.0), (4, 2256, 20.05, 0.0), (6, 3623, 31.74, 0.0), (8, 2247, 38.42, 0.0)],
            43.43,
        );
        let reordered = reorder(marhaba, original, no_marks);
        assert_eq!(
            placed(&reordered),
            vec![(8, 0.0, 0.0), (6, 5.01, 0.0), (4, 11.69, 0.0), (2, 23.38, 0.0), (0, 31.73, 0.0)]
        );
        assert_eq!(reordered.width, px(43.43));
        assert_eq!(reordered.runs.len(), 1);
    }

    /// "abc مرحبا عالم 123 x": the Arabic words swap and read from the right, and the number, which follows Arabic,
    /// stands to their left and reads left to right, as in C# and on Linux.
    #[test]
    fn numbers_and_latin_around_arabic_take_their_places() {
        let text = "abc مرحبا عالم 123 x";
        let original = layout(
            &[
                (0, 68, 0.0, 0.0),
                (1, 69, 10.0, 0.0),
                (2, 70, 20.0, 0.0),
                (3, 3, 30.0, 0.0),
                (4, 1, 35.0, 0.0),
                (6, 2, 45.0, 0.0),
                (8, 3, 55.0, 0.0),
                (10, 4, 65.0, 0.0),
                (12, 5, 75.0, 0.0),
                (14, 3, 85.0, 0.0),
                (15, 6, 90.0, 0.0),
                (17, 7, 100.0, 0.0),
                (19, 8, 110.0, 0.0),
                (21, 9, 120.0, 0.0),
                (23, 3, 130.0, 0.0),
                (24, 20, 135.0, 0.0),
                (25, 21, 145.0, 0.0),
                (26, 22, 155.0, 0.0),
                (27, 3, 165.0, 0.0),
                (28, 91, 170.0, 0.0),
            ],
            180.0,
        );
        let order: Vec<usize> = placed(&reorder(text, original, no_marks)).iter().map(|g| g.0).collect();
        assert_eq!(order, vec![0, 1, 2, 3, 24, 25, 26, 23, 21, 19, 17, 15, 14, 12, 10, 8, 6, 4, 27, 28]);
    }

    /// "بِسْمِ": each letter carries a mark DirectWrite moved over or under it with a glyph offset. The mark stays on its
    /// letter when the word is mirrored.
    #[test]
    fn marks_stay_on_their_letters() {
        let text = "بِسْمِ";
        let original = layout(
            &[
                (0, 2251, 0.0, 0.0),
                (0, 2353, 6.29, 2.96),
                (4, 3634, 6.68, 0.0),
                (4, 2355, 21.51, 5.58),
                (8, 3671, 23.38, 0.0),
                (8, 2353, 31.67, 0.68),
            ],
            35.07,
        );
        let reordered = reorder(text, original, no_marks);
        assert_eq!(
            placed(&reordered),
            vec![
                (8, 0.0, 0.0),
                (8, 3.4, 0.68),
                (4, 11.69, 0.0),
                (4, 13.56, 5.58),
                (0, 28.39, 0.0),
                (0, 28.78, 2.96),
            ]
        );
    }

    /// "به\u{200C}صورت" as DirectWrite lays it out in Segoe UI at 20 px: the zero width non-joiner after "ه" is a space
    /// glyph with no advance, moved back by a space's width, so "ه" keeps its whole advance and no gap opens.
    #[test]
    fn a_zero_width_non_joiner_takes_no_room() {
        let text = "به\u{200C}صورت";
        let original = layout(
            &[
                (0, 2251, 0.0, 0.0),
                (2, 2291, 6.68, 0.0),
                (4, 3, 11.22, 0.0),
                (7, 2262, 16.70, 0.0),
                (9, 3678, 36.74, 0.0),
                (11, 2327, 46.75, 0.0),
                (13, 2320, 53.43, 0.0),
            ],
            71.80,
        );
        assert_eq!(
            placed(&reorder(text, original, no_marks)),
            vec![(13, 0.0, 0.0), (11, 18.37, 0.0), (9, 25.05, 0.0), (7, 35.06, 0.0), (4, 55.1, 0.0), (2, 55.1, 0.0), (0, 65.12, 0.0)]
        );
    }

    /// A left-to-right mark has no glyph, but it still keeps the Hebrew letters on its two sides apart: "א" stays left,
    /// where DirectWrite puts it.
    #[test]
    fn a_mark_without_a_glyph_still_separates() {
        let text = "א\u{200E}ב";
        let original = layout(&[(0, 2920, 0.0, 0.0), (5, 2921, 12.73, 0.0)], 24.14);
        assert_eq!(placed(&reorder(text, original, no_marks)), vec![(0, 0.0, 0.0), (5, 12.73, 0.0)]);
    }

    /// GPUI lays out the pieces around a line separator one after the other; nothing moves across it.
    #[test]
    fn nothing_moves_across_a_line_separator() {
        let text = "ب\u{2028}ت ث";
        let original = layout(&[(0, 1, 0.0, 0.0), (5, 2, 10.0, 0.0), (7, 3, 20.0, 0.0), (8, 4, 25.0, 0.0)], 35.0);
        let order: Vec<usize> = placed(&reorder(text, original, no_marks)).iter().map(|g| g.0).collect();
        assert_eq!(order, vec![0, 8, 7, 5]);
    }

    /// Positions that don't add up (an emoji sequence's layered glyphs moved back by their offsets inside Hebrew) leave
    /// the line as GPUI laid it out.
    #[test]
    fn positions_that_dont_add_up_keep_the_layout() {
        let text = "א\u{1F469}\u{200D}\u{2764}\u{FE0F}\u{200D}\u{1F469}ב";
        let glyphs = [(0, 2920, 0.0, 0.0), (2, 2013, -14.73, 0.0), (9, 4132, -14.73, 0.0), (9, 2014, 12.73, 0.0), (22, 2921, 40.2, 0.0)];
        let original = || layout(&glyphs, 51.6);
        assert_eq!(placed(&reorder(text, original(), no_marks)), placed(&original()));
    }

    /// A cluster with two glyphs that both advance keeps them side by side, mirrored.
    #[test]
    fn a_cluster_of_two_advancing_glyphs_is_mirrored() {
        let text = "ب";
        let original = layout(&[(0, 1, 0.0, 0.0), (0, 2, 6.0, 0.0)], 10.0);
        let reordered = reorder(text, original, |_, id| if id == GlyphId(2) { 4.0 } else { 6.0 });
        assert_eq!(placed(&reordered), vec![(0, 4.0, 0.0), (0, 0.0, 0.0)]);
    }

    /// Glyphs of the fallback font a run came in keep their own runs, merged where neighbours share a font.
    #[test]
    fn runs_follow_the_fonts_in_visual_order() {
        let text = "ab שלום";
        let glyph = |index, x| ShapedGlyph { id: GlyphId(1), position: point(px(x), Pixels::ZERO), index, is_emoji: false };
        let original = LineLayout {
            font_size: px(20.0),
            width: px(60.0),
            ascent: px(18.0),
            descent: px(5.0),
            runs: vec![
                ShapedRun { font_id: FontId(0), glyphs: ShapedGlyphs::from_vec(vec![glyph(0, 0.0), glyph(1, 10.0), glyph(2, 20.0)]) },
                ShapedRun {
                    font_id: FontId(1),
                    glyphs: ShapedGlyphs::from_vec(vec![glyph(3, 25.0), glyph(5, 35.0), glyph(7, 45.0), glyph(9, 50.0)]),
                },
            ],
            len: text.len(),
        };
        let reordered = reorder(text, original, no_marks);
        let runs: Vec<(FontId, Vec<usize>)> =
            reordered.runs.iter().map(|r| (r.font_id, r.glyphs.iter().map(|g| g.index).collect())).collect();
        assert_eq!(runs, vec![(FontId(0), vec![0, 1, 2]), (FontId(1), vec![9, 7, 5, 3])]);
        assert_eq!(placed(&reordered).iter().map(|g| g.1).collect::<Vec<_>>(), vec![0.0, 10.0, 20.0, 25.0, 35.0, 40.0, 50.0]);
    }

    /// The trailing "..." of an Arabic caption stays to the right in a left-to-right paragraph, as in C#.
    #[test]
    fn trailing_punctuation_follows_the_paragraph() {
        let text = "إعادة...";
        let glyphs: Vec<(usize, u32, f32, f32)> =
            text.char_indices().enumerate().map(|(i, (index, _))| (index, i as u32, i as f32 * 5.0, 0.0)).collect();
        let order: Vec<usize> = placed(&reorder(text, layout(&glyphs, glyphs.len() as f32 * 5.0), no_marks))
            .iter()
            .map(|g| g.0)
            .collect();
        assert_eq!(order, vec![8, 6, 4, 2, 0, 10, 11, 12]);
    }

    #[test]
    fn marks_go_before_each_paragraph_of_right_to_left_text() {
        assert_eq!(with_left_to_right_paragraphs("Application settings..."), None);
        let (marked, marks) = with_left_to_right_paragraphs("إعدادات...").unwrap();
        assert_eq!(marked, "\u{200E}إعدادات...");
        assert_eq!(marks, [0]);
        // After each paragraph separator too, but not after a line separator, between two separators or at the end.
        let text = "a\rب\u{2029}\u{2029}ت\u{2028}ث\r";
        let (marked, marks) = with_left_to_right_paragraphs(text).unwrap();
        assert_eq!(marked, "\u{200E}a\r\u{200E}ب\u{2029}\u{2029}\u{200E}ت\u{2028}ث\r");
        assert_eq!(marks, [0, 2, 10]);
        let runs = [FontRun { len: 2, font_id: FONT }, FontRun { len: text.len() - 2, font_id: FontId(1) }];
        let runs = runs_with_marks(&runs, &marks);
        assert_eq!(runs.iter().map(|r| r.len).collect::<Vec<_>>(), [2 + 3, text.len() - 2 + 6]);
        assert_eq!(runs.iter().map(|r| r.len).sum::<usize>(), marked.len());
    }

    /// cosmic-text gives a mark a glyph with no advance at its byte: it goes, and the other glyphs keep their places,
    /// at their bytes in the text without marks.
    #[test]
    fn the_marks_glyphs_are_taken_out() {
        let text = "ب...\rت";
        let (_, marks) = with_left_to_right_paragraphs(text).unwrap();
        assert_eq!(marks, [0, 6]);
        // Marked: LRM 0..3, ب 3..5, "..." 5..8, \r 8, LRM 9..12, ت 12..14.
        let glyph = |index, x| ShapedGlyph { id: GlyphId(1), position: point(px(x), px(0.0)), index, is_emoji: false };
        let marked = LineLayout {
            font_size: px(20.0),
            width: px(40.0),
            ascent: px(18.0),
            descent: px(5.0),
            runs: vec![
                ShapedRun {
                    font_id: FONT,
                    glyphs: ShapedGlyphs::from_vec(vec![glyph(0, 0.0), glyph(3, 0.0), glyph(5, 8.0), glyph(6, 12.0), glyph(7, 16.0), glyph(8, 20.0)]),
                },
                ShapedRun { font_id: FontId(1), glyphs: ShapedGlyphs::from_vec(vec![glyph(9, 20.0)]) },
                ShapedRun { font_id: FONT, glyphs: ShapedGlyphs::from_vec(vec![glyph(12, 25.0)]) },
            ],
            len: text.len() + 6,
        };
        let layout = without_marks(text, &marks, marked);
        assert_eq!(layout.len, text.len());
        assert_eq!(layout.runs.len(), 2, "a run of marks alone goes");
        assert_eq!(
            placed(&layout),
            vec![(0, 0.0, 0.0), (2, 8.0, 0.0), (3, 12.0, 0.0), (4, 16.0, 0.0), (5, 20.0, 0.0), (6, 25.0, 0.0)]
        );
    }
}
