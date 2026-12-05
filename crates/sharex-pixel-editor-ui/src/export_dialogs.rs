//! The export dialogs (`UI/Dialogs/ExportDialogs.cs` and `TilemapDialogs.cs`) on the form kit: Export, Export Sprite
//! Sheet, Import Sprite Sheet and the tilemap dialogs (New Tilemap Layer, Convert to Tilemap, Export Tilemap). Exports
//! write on a background thread behind the busy layer (`RunBusyAsync`), from a copy of the sprite taken when the dialog
//! opened (nothing can change it while the dialog and the save picker are open).

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui::{Context, IntoElement, ParentElement, SharedString, Styled, Window, div};
use sharex_l10n::{pixel_editor as s, tr};
use sharex_photo_editor_ui::form::FormView;
use sharex_pixel_editor::export::{self, ExportOptions, SheetLayout};
use sharex_pixel_editor::layers::{Layer, LayerId};
use sharex_pixel_editor::sprite::SpriteState;
use sharex_pixel_editor::{Sprite, import, palettes, sprite_ops, tilemap};
use sharex_theme::photo_editor::colors as c;
use sharex_ui::hsla;
use sharex_ui::save_dialog::FileType;

use crate::window::PixelEditorWindow;

/// `Form.Number`'s box: 124 wide with the spinner.
const NUMBER_WIDTH: f32 = 124.0;

/// A command's text without its "...", the title of the dialog it opens.
fn title(key: sharex_l10n::Key) -> String {
    tr(key).replace("...", "")
}

/// `Path.GetFileNameWithoutExtension(sprite.DisplayName)`.
fn display_stem(sprite: &Sprite) -> String {
    export::split_name(Path::new(&sprite.display_name())).0
}

/// A sprite built from a snapshot (for the dialogs' previews and the worker thread).
fn rebuild(state: &SpriteState) -> Sprite {
    let mut sprite = Sprite::new(state.width, state.height);
    sprite.restore(state);
    sprite
}

// ------------------------------------------------------------------------------------------------------------ frames

/// `FrameChoices.For`: all frames, as played (with tags, when asked), the selected frames, the current frame, then each
/// tag; the values are `-1`, `-4`, `-2`, `-3` and the tag's index.
pub(crate) fn frame_choices(sprite: &Sprite, as_played: bool) -> Vec<(String, i32)> {
    let mut items = vec![(tr(s::Export_AllFrames).to_owned(), -1), (tr(s::Export_SelectedFrames).to_owned(), -2), (tr(s::Export_CurrentFrame).to_owned(), -3)];
    if as_played && !sprite.tags.is_empty() {
        items.insert(1, (tr(s::Export_AsPlayed).to_owned(), -4));
    }
    items.extend(sprite.tags.iter().enumerate().map(|(i, t)| (tr(s::Export_Tag).replace("{0}", &t.name), i as i32)));
    items
}

/// `FrameChoices.Frames`: the frames a choice exports, in order.
pub(crate) fn choice_frames(sprite: &Sprite, choice: i32) -> Vec<i32> {
    use sharex_pixel_editor::layers::TagDirection;
    match choice {
        -1 => sprite_ops::frame_sequence(0, sprite.frame_count() - 1, TagDirection::Forward),
        -2 => sprite_ops::frame_sequence(sprite.range_from(), sprite.range_to(), TagDirection::Forward),
        -4 => sprite_ops::animation_sequence(sprite),
        c if c >= 0 && (c as usize) < sprite.tags.len() => {
            let tag = &sprite.tags[c as usize];
            sprite_ops::frame_sequence(tag.from, tag.to, tag.direction)
        }
        _ => vec![sprite.active_frame()],
    }
}

/// `FrameChoices.Default`: the selected frames when more than one is selected, else all.
pub(crate) fn default_choice(sprite: &Sprite) -> i32 {
    if sprite.range_to() > sprite.range_from() { -2 } else { -1 }
}

// ------------------------------------------------------------------------------------------------------------ export

/// `ExportDialog.Kind`, in the order the Format list shows them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Png,
    Gif,
    Apng,
    Sequence,
    WebP,
    Jpeg,
}

const KINDS: [Kind; 6] = [Kind::Png, Kind::Gif, Kind::Apng, Kind::Sequence, Kind::WebP, Kind::Jpeg];

impl Kind {
    /// The format `settings.ExportFormat` remembers.
    pub(crate) fn from_setting(format: &str) -> Self {
        match format {
            ".gif" => Kind::Gif,
            ".apng" => Kind::Apng,
            ".seq" => Kind::Sequence,
            ".webp" => Kind::WebP,
            ".jpg" => Kind::Jpeg,
            _ => Kind::Png,
        }
    }

    pub(crate) fn setting(self) -> &'static str {
        match self {
            Kind::Png => ".png",
            Kind::Gif => ".gif",
            Kind::Apng => ".apng",
            Kind::Sequence => ".seq",
            Kind::WebP => ".webp",
            Kind::Jpeg => ".jpg",
        }
    }

    fn text(self) -> String {
        match self {
            Kind::Png => tr(s::Export_Png).to_owned(),
            Kind::Gif => tr(s::Export_Gif).to_owned(),
            Kind::Apng => tr(s::Export_Apng).to_owned(),
            Kind::Sequence => tr(s::Export_Sequence).to_owned(),
            Kind::WebP => "WebP".to_owned(),
            Kind::Jpeg => "JPEG".to_owned(),
        }
    }

    /// One image, of the current frame.
    fn single(self) -> bool {
        matches!(self, Kind::Png | Kind::WebP | Kind::Jpeg)
    }

    /// The save picker's one type: its name and extensions, the first the one suggested.
    pub(crate) fn file_type(self) -> FileType {
        match self {
            Kind::Gif => FileType::new("GIF", &["gif"]),
            Kind::Apng => FileType::new("Animated PNG", &["png", "apng"]),
            Kind::WebP => FileType::new("WebP", &["webp"]),
            Kind::Jpeg => FileType::new("JPEG", &["jpg", "jpeg"]),
            Kind::Png | Kind::Sequence => FileType::new("PNG", &["png"]),
        }
    }
}

/// One file an export writes: where, which frames, the one layer it shows (with the groups round it) or all, and the
/// frame a still image shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Job {
    pub path: PathBuf,
    pub frames: Vec<i32>,
    pub layer: Option<LayerId>,
    pub frame: i32,
}

/// A layer or tag name as part of a file name: `Path.GetInvalidFileNameChars` (Windows' set, on every system) become
/// `_`.
fn file_name_part(part: &str) -> String {
    part.chars().map(|c| if c < ' ' || matches!(c, '"' | '<' | '>' | '|' | ':' | '*' | '?' | '\\' | '/') { '_' } else { c }).collect()
}

/// `ExportDialog.Jobs`: the files an export writes: one, or one per visible layer (top first, without reference
/// layers) or per tag, named `<name>-<layer or tag><extension>` beside the chosen file.
pub(crate) fn jobs(sprite: &Sprite, path: &Path, split: i32, frames: &[i32], current: i32) -> Vec<Job> {
    let directory = path.parent().map(Path::to_path_buf).unwrap_or_default();
    let (name, extension) = export::split_name(path);
    let named = |part: &str| directory.join(format!("{name}-{}{extension}", file_name_part(part)));
    let mut jobs = Vec::new();
    if split == 1 {
        for id in sprite.pixel_layer_ids().into_iter().rev() {
            let reference = sprite.pixel_layer(id).is_some_and(|p| p.is_reference);
            if sprite.is_effectively_visible(id) && !reference {
                let name = sprite.find_layer(id).map(|l| l.name.clone()).unwrap_or_default();
                jobs.push(Job { path: named(&name), frames: frames.to_vec(), layer: Some(id), frame: current });
            }
        }
    } else if split == 2 {
        for tag in &sprite.tags {
            let frames = sprite_ops::frame_sequence(tag.from, tag.to.min(sprite.frame_count() - 1), tag.direction);
            jobs.push(Job { path: named(&tag.name), frames, layer: None, frame: tag.from });
        }
    }
    if jobs.is_empty() {
        jobs.push(Job { path: path.to_path_buf(), frames: frames.to_vec(), layer: None, frame: current });
    }
    jobs
}

/// The Export dialog's info line: the size, the frames, the note for a still format, and the files a split writes.
fn export_info(sprite: &Sprite, kind: Kind, choice: i32, scale: i32, split: i32) -> String {
    let single = kind.single();
    let frames = choice_frames(sprite, choice);
    let count = if single { 1 } else { frames.len() };
    let mut text = tr(s::Export_Info).replace("{0}", &(sprite.width() * scale).to_string()).replace("{1}", &(sprite.height() * scale).to_string()).replace("{2}", &count.to_string());
    if single && sprite.frame_count() > 1 {
        text += "  ";
        text += tr(s::Export_SingleNote);
    }
    if split != 0 {
        let files = jobs(sprite, Path::new("x.png"), split, &frames, sprite.active_frame()).len();
        text += "  ";
        text += &tr(s::Export_FileCount).replace("{0}", &files.to_string());
    }
    text
}

/// Writes one export job (`SpriteFile.Export*`), reporting progress when asked.
fn write_job(sprite: &Sprite, kind: Kind, job: &Job, scale: i32, smooth: bool, looping: bool, progress: Option<&crate::busy::Progress>) -> anyhow::Result<()> {
    // `l == captured || l is GroupLayer g && captured.IsDescendantOf(g)`.
    let groups: HashSet<LayerId> = match job.layer {
        Some(id) => sprite.all_layers().iter().filter(|l| l.as_group().is_some() && sprite.is_descendant_of(id, l.id)).map(|l| l.id).collect(),
        None => HashSet::new(),
    };
    let filter = |l: &Layer| Some(l.id) == job.layer || groups.contains(&l.id);
    let options = ExportOptions {
        scale,
        smooth_scale: smooth,
        looping,
        frames: &job.frames,
        layer_filter: job.layer.map(|_| &filter as &dyn Fn(&Layer) -> bool),
        ..Default::default()
    };
    let mut report = |v: f32| {
        if let Some(p) = progress {
            p.report(v);
        }
    };
    match kind {
        Kind::Gif => export::export_gif(sprite, &job.path, &options, Some(&mut report)),
        Kind::Apng => export::export_apng(sprite, &job.path, &options, Some(&mut report)),
        Kind::Sequence => export::export_sequence(sprite, &job.path, &options).map(|_| ()),
        _ => export::export_image(sprite, &job.path, job.frame, &options, 95),
    }
}

// ------------------------------------------------------------------------------------------------------------ sheets

/// `EnumNames.SheetLayouts`.
fn sheet_layouts() -> Vec<(SharedString, SheetLayout)> {
    vec![
        (tr(s::Sheet_Horizontal).into(), SheetLayout::Horizontal),
        (tr(s::Sheet_Vertical).into(), SheetLayout::Vertical),
        (tr(s::Sheet_Grid).into(), SheetLayout::Grid),
        (tr(s::Sheet_Packed).into(), SheetLayout::Packed),
    ]
}

/// The Export Sprite Sheet dialog's values.
#[derive(Clone, Copy)]
struct SheetValues {
    layout: SheetLayout,
    columns: i32,
    padding: i32,
    spacing: i32,
    scale: i32,
    smooth: bool,
    trim: bool,
    merge: bool,
    metadata: bool,
}

impl SheetValues {
    fn options<'a>(&self, frames: &'a [i32]) -> ExportOptions<'a> {
        ExportOptions {
            scale: self.scale,
            smooth_scale: self.smooth,
            frames,
            layout: self.layout,
            columns: self.columns,
            padding: self.padding,
            spacing: self.spacing,
            write_metadata: self.metadata,
            trim: self.trim,
            merge_duplicates: self.merge,
            ..Default::default()
        }
    }
}

/// The sheet dialog's info line: the sheet's size, the frames, and how many images they share when fewer.
fn sheet_info(sprite: &Sprite, frames: &[i32], values: SheetValues) -> String {
    match export::plan_sheet(sprite, &values.options(frames)) {
        Ok(plan) => {
            let mut text = tr(s::Sheet_Info).replace("{0}", &plan.width.to_string()).replace("{1}", &plan.height.to_string()).replace("{2}", &frames.len().to_string());
            if plan.images.len() < frames.len() {
                text += "  ";
                text += &tr(s::Sheet_Unique).replace("{0}", &plan.images.len().to_string());
            }
            text
        }
        // `PlanSheet` throws for a sheet too large for a buffer, which the C# dialog doesn't catch; the line says why.
        Err(e) => format!("{e:#}"),
    }
}

/// `SheetDialogs.ImportAsync`'s first guess at the cell size: square frames in a strip, else at most 32.
pub(crate) fn guess_cell(width: i32, height: i32) -> i32 {
    if width % height == 0 {
        height
    } else if height % width == 0 {
        width
    } else {
        32.min(width.min(height))
    }
}

/// The Import Sprite Sheet dialog's info line: the cells across and down, and how many frames that makes at most.
pub(crate) fn import_info(width: i32, height: i32, cell_width: i32, cell_height: i32, padding: i32, spacing: i32) -> String {
    let cols = 0.max((width - padding * 2 + spacing) / (cell_width + spacing).max(1));
    let rows = 0.max((height - padding * 2 + spacing) / (cell_height + spacing).max(1));
    tr(s::Sheet_ImportInfo).replace("{0}", &cols.to_string()).replace("{1}", &rows.to_string()).replace("{2}", &(cols * rows).to_string())
}

/// A dim line of text across the form that follows `text` (the dialogs' info `TextBlock`), wrapped or on one line.
fn info_row(form: &mut FormView, text: Rc<RefCell<String>>, wrap: bool) {
    form.full(move |_, _, _| {
        let line = div().min_w_0().text_color(hsla(c::TEXT_DIM)).child(text.borrow().clone());
        if wrap { line.into_any_element() } else { line.whitespace_nowrap().into_any_element() }
    });
}

impl PixelEditorWindow {
    /// `ExportDialog.ShowAsync`: the format, frames, scale, smoothing, looping and split; Export asks where and writes
    /// the files behind the busy layer. The choices are remembered once a file is chosen.
    pub(crate) fn export_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sprite) = self.editor.sprite() else { return };
        let view_id = self.editor.view().map(|v| v.id());
        let state = sprite.capture();
        let preview = Rc::new(rebuild(&state));
        let name = display_stem(sprite);
        let settings = &self.editor.settings;
        let animated = sprite.frame_count() > 1;
        let mut initial = Kind::from_setting(&settings.export_format);
        if !animated && matches!(initial, Kind::Gif | Kind::Apng | Kind::Sequence) {
            initial = Kind::Png;
        }
        let choices = frame_choices(sprite, true);
        let default = default_choice(sprite);
        let kind = Rc::new(Cell::new(KINDS.iter().position(|&k| k == initial).unwrap_or(0)));
        let frames = Rc::new(Cell::new(choices.iter().position(|(_, v)| *v == default).unwrap_or(0)));
        let scale = Rc::new(Cell::new(settings.export_scale));
        let smooth = Rc::new(Cell::new(settings.export_smooth_scale));
        let looping = Rc::new(Cell::new(true));
        let split = Rc::new(Cell::new(settings.export_split.clamp(0, 2) as usize));
        let values: Vec<i32> = choices.iter().map(|(_, v)| *v).collect();
        let info = Rc::new(RefCell::new(String::new()));
        let update = {
            let (preview, values, kind, frames, scale, split, info) = (preview.clone(), values.clone(), kind.clone(), frames.clone(), scale.clone(), split.clone(), info.clone());
            move || *info.borrow_mut() = export_info(&preview, KINDS[kind.get()], values[frames.get()], scale.get(), split.get() as i32)
        };
        update();
        let (k, f, sc, sm, l, sp, i) = (kind.clone(), frames.clone(), scale.clone(), smooth.clone(), looping.clone(), split.clone(), info.clone());
        let choice_names: Vec<SharedString> = choices.into_iter().map(|(t, _)| t.into()).collect();
        let build = move |form: &mut FormView, window: &mut Window, cx: &mut Context<FormView>| {
            form.combo(tr(s::Export_Format), KINDS.iter().map(|k| k.text().into()).collect(), k);
            form.combo(tr(s::Export_Frames), choice_names, f);
            form.number(tr(s::Export_Scale), 1, 64, sc, 1, NUMBER_WIDTH, true, window, cx);
            form.check(tr(s::Export_SmoothScale), sm);
            form.check(tr(s::Command_Loop), l);
            form.combo(tr(s::Export_Split), vec![tr(s::Export_SplitNone).into(), tr(s::Export_SplitLayers).into(), tr(s::Export_SplitTags).into()], sp);
            info_row(form, i, true);
            form.on_any_change(move |_, _, _| update());
        };
        self.form_dialog(title(s::Command_Export), 420.0, Some(tr(s::Export_Button).to_owned()), build, move |v, window, cx| {
            if v.editor.view().map(|v| v.id()) != view_id {
                return;
            }
            let chosen = KINDS[kind.get()];
            let file_name = format!("{name}.{}", chosen.file_type().extensions[0]);
            v.pick_save_path(tr(s::Command_Export), &file_name, vec![chosen.file_type()], window, cx, move |v, path, window, cx| {
                let Some(path) = path else { return };
                let set = &mut v.editor.settings;
                set.export_format = chosen.setting().to_owned();
                set.export_scale = scale.get();
                set.export_smooth_scale = smooth.get();
                set.export_split = split.get() as i32;
                let frames = choice_frames(&preview, values[frames.get()]);
                let jobs = jobs(&preview, &path, split.get() as i32, &frames, preview.active_frame());
                let (scale, smooth, looping) = (scale.get(), smooth.get(), looping.get());
                let count = jobs.len();
                let first = jobs[0].path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                v.run_busy(
                    tr(s::Status_Exporting).to_owned(),
                    move |progress| {
                        let sprite = rebuild(&state);
                        for job in &jobs {
                            write_job(&sprite, chosen, job, scale, smooth, looping, (count == 1).then_some(&progress))?;
                        }
                        Ok(())
                    },
                    move |v, (), _, _| {
                        let status = if count == 1 { tr(s::Status_Exported).replace("{0}", &first) } else { tr(s::Status_ExportedFiles).replace("{0}", &count.to_string()) };
                        v.set_status(Some(status));
                    },
                    window,
                    cx,
                );
            });
        }, window, cx);
    }

    /// `SheetDialogs.ExportAsync`: the frames, layout, columns, padding, spacing, scale, smoothing, trimming, merging
    /// and the JSON; Export asks where and writes the sheet behind the busy layer. The choices are remembered.
    pub(crate) fn export_sheet_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sprite) = self.editor.sprite() else { return };
        let view_id = self.editor.view().map(|v| v.id());
        let state = sprite.capture();
        let preview = Rc::new(rebuild(&state));
        let name = display_stem(sprite);
        let set = &self.editor.settings;
        let choices = frame_choices(sprite, false);
        let default = default_choice(sprite);
        let values: Vec<i32> = choices.iter().map(|(_, v)| *v).collect();
        let frames = Rc::new(Cell::new(choices.iter().position(|(_, v)| *v == default).unwrap_or(0)));
        let layout = Rc::new(Cell::new(sheet_layouts().iter().position(|(_, l)| *l == set.sheet_layout).unwrap_or(0)));
        let columns = Rc::new(Cell::new(set.sheet_columns));
        let padding = Rc::new(Cell::new(set.sheet_padding));
        let spacing = Rc::new(Cell::new(set.sheet_spacing));
        let scale = Rc::new(Cell::new(set.export_scale));
        let smooth = Rc::new(Cell::new(set.export_smooth_scale));
        let trim = Rc::new(Cell::new(set.sheet_trim));
        let merge = Rc::new(Cell::new(set.sheet_merge_duplicates));
        let metadata = Rc::new(Cell::new(set.sheet_metadata));
        let read = {
            let (layout, columns, padding, spacing, scale, smooth, trim, merge, metadata) =
                (layout.clone(), columns.clone(), padding.clone(), spacing.clone(), scale.clone(), smooth.clone(), trim.clone(), merge.clone(), metadata.clone());
            Rc::new(move || SheetValues {
                layout: sheet_layouts().get(layout.get()).map_or(SheetLayout::Horizontal, |(_, l)| *l),
                columns: columns.get(),
                padding: padding.get(),
                spacing: spacing.get(),
                scale: scale.get(),
                smooth: smooth.get(),
                trim: trim.get(),
                merge: merge.get(),
                metadata: metadata.get(),
            })
        };
        let info = Rc::new(RefCell::new(String::new()));
        let update = {
            let (preview, values, frames, read, info) = (preview.clone(), values.clone(), frames.clone(), read.clone(), info.clone());
            move || *info.borrow_mut() = sheet_info(&preview, &choice_frames(&preview, values[frames.get()]), read())
        };
        update();
        let (f, la, co, pa, spc, sc, sm, tr_, me, md, i) =
            (frames.clone(), layout.clone(), columns.clone(), padding.clone(), spacing.clone(), scale.clone(), smooth.clone(), trim.clone(), merge.clone(), metadata.clone(), info.clone());
        let choice_names: Vec<SharedString> = choices.into_iter().map(|(t, _)| t.into()).collect();
        let build = move |form: &mut FormView, window: &mut Window, cx: &mut Context<FormView>| {
            form.combo(tr(s::Export_Frames), choice_names, f);
            form.combo(tr(s::Sheet_Layout), sheet_layouts().into_iter().map(|(t, _)| t).collect(), la);
            form.number(tr(s::Sheet_Columns), 1, 256, co, 1, NUMBER_WIDTH, true, window, cx);
            form.number(tr(s::Sheet_Padding), 0, 256, pa, 1, NUMBER_WIDTH, true, window, cx);
            form.number(tr(s::Sheet_Spacing), 0, 256, spc, 1, NUMBER_WIDTH, true, window, cx);
            form.number(tr(s::Export_Scale), 1, 64, sc, 1, NUMBER_WIDTH, true, window, cx);
            form.check(tr(s::Export_SmoothScale), sm);
            form.check(tr(s::Sheet_Trim), tr_);
            form.check(tr(s::Sheet_MergeDuplicates), me);
            form.check(tr(s::Sheet_Metadata), md);
            info_row(form, i, false);
            form.on_any_change(move |_, _, _| update());
        };
        self.form_dialog(title(s::Command_ExportSheet), 420.0, Some(tr(s::Export_Button).to_owned()), build, move |v, window, cx| {
            if v.editor.view().map(|v| v.id()) != view_id {
                return;
            }
            let types = vec![FileType::new("PNG", &["png"]), FileType::new("WebP", &["webp"])];
            v.pick_save_path(tr(s::Command_ExportSheet), &format!("{name}-sheet.png"), types, window, cx, move |v, path, window, cx| {
                let Some(path) = path else { return };
                let sheet = read();
                let set = &mut v.editor.settings;
                (set.sheet_layout, set.sheet_columns, set.sheet_padding, set.sheet_spacing, set.sheet_metadata, set.export_scale) =
                    (sheet.layout, sheet.columns, sheet.padding, sheet.spacing, sheet.metadata, sheet.scale);
                (set.sheet_trim, set.sheet_merge_duplicates, set.export_smooth_scale) = (sheet.trim, sheet.merge, sheet.smooth);
                let frames = choice_frames(&preview, values[frames.get()]);
                let file = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                v.run_busy(
                    tr(s::Status_Exporting).to_owned(),
                    move |_| export::export_sheet(&rebuild(&state), &path, &sheet.options(&frames)),
                    move |v, (), _, _| v.set_status(Some(tr(s::Status_Exported).replace("{0}", &file))),
                    window,
                    cx,
                );
            });
        }, window, cx);
    }

    /// `file.importSheet`: picks an image, then `SheetDialogs.ImportAsync`: the cell size (guessed), padding,
    /// spacing, frame duration and whether to skip empty cells; Import opens the frames as a new sprite with the
    /// sheet's colours as its palette when it has 256 or fewer.
    pub(crate) fn import_sheet(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pick_open_paths(s::Command_ImportSheet, false, crate::file_pickers::image_types(), window, cx, |v, paths, window, cx| {
            if let Some(path) = paths.into_iter().next() {
                v.import_sheet_dialog(path, window, cx);
            }
        });
    }

    fn import_sheet_dialog(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let file = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let sheet = match import::load_image(&path) {
            Ok(sheet) => Rc::new(sheet),
            Err(e) => {
                self.show_message(tr(s::Message_CouldNotOpen).replace("{0}", &file).replace("{1}", &format!("{e:#}")), window, cx);
                return;
            }
        };
        let (w, h) = (sheet.width(), sheet.height());
        let guess = guess_cell(w, h);
        let cell_width = Rc::new(Cell::new(guess));
        let cell_height = Rc::new(Cell::new(guess));
        let padding = Rc::new(Cell::new(0));
        let spacing = Rc::new(Cell::new(0));
        let duration = Rc::new(Cell::new(100));
        let skip_empty = Rc::new(Cell::new(true));
        let info = Rc::new(RefCell::new(String::new()));
        let update = {
            let (cw, ch, pa, sp, info) = (cell_width.clone(), cell_height.clone(), padding.clone(), spacing.clone(), info.clone());
            move || *info.borrow_mut() = import_info(w, h, cw.get(), ch.get(), pa.get(), sp.get())
        };
        update();
        let (cw, ch, pa, sp, du, sk, i) = (cell_width.clone(), cell_height.clone(), padding.clone(), spacing.clone(), duration.clone(), skip_empty.clone(), info.clone());
        let build = move |form: &mut FormView, window: &mut Window, cx: &mut Context<FormView>| {
            form.note(tr(s::Sheet_ImportSize).replace("{0}", &w.to_string()).replace("{1}", &h.to_string()));
            form.number(tr(s::Sheet_CellWidth), 1, w, cw, 1, NUMBER_WIDTH, true, window, cx);
            form.number(tr(s::Sheet_CellHeight), 1, h, ch, 1, NUMBER_WIDTH, true, window, cx);
            form.number(tr(s::Sheet_Padding), 0, 256, pa, 1, NUMBER_WIDTH, true, window, cx);
            form.number(tr(s::Sheet_Spacing), 0, 256, sp, 1, NUMBER_WIDTH, true, window, cx);
            form.number(tr(s::Dialog_DurationMs), 1, 65535, du, 10, NUMBER_WIDTH, true, window, cx);
            form.check(tr(s::Sheet_SkipEmpty), sk);
            info_row(form, i, false);
            form.on_any_change(move |_, _, _| update());
        };
        let stem = export::split_name(&path).0;
        self.form_dialog(title(s::Command_ImportSheet), 400.0, Some(tr(s::Sheet_ImportButton).to_owned()), build, move |v, _, cx| {
            let mut sprite = import::from_sheet(&sheet, cell_width.get(), cell_height.get(), padding.get(), spacing.get(), skip_empty.get(), &stem, tr(s::Layer_DefaultName), duration.get());
            let colors = palettes::from_image(&sheet, 257);
            if (1..=256).contains(&colors.len()) {
                sprite.palette = colors;
            }
            v.open_new_sprite(sprite, cx);
        }, window, cx);
    }

    /// Opens a sprite made from files as a new, changed document (`OpenSprite`, `MarkModified`, `RefreshPanels`).
    pub(crate) fn open_new_sprite(&mut self, sprite: Sprite, cx: &mut Context<Self>) {
        self.open_sprite(sprite, None);
        if let Some(sprite) = self.editor.sprite_mut() {
            sprite.history_mut().mark_modified();
        }
        self.after_tool(cx);
    }

    // -------------------------------------------------------------------------------------------------------- tilemaps

    /// `TilemapDialogs.TileSize`: the note and the tile size, from the grid's.
    fn tile_size_dialog(
        &mut self,
        key: sharex_l10n::Key,
        done: impl FnOnce(&mut PixelEditorWindow, i32, i32, &mut Window, &mut Context<PixelEditorWindow>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let set = &self.editor.settings;
        let width = Rc::new(Cell::new(set.grid_width.clamp(1, 512)));
        let height = Rc::new(Cell::new(set.grid_height.clamp(1, 512)));
        let (w, h) = (width.clone(), height.clone());
        let build = move |form: &mut FormView, window: &mut Window, cx: &mut Context<FormView>| {
            form.note(tr(s::Dialog_Tilemap_Note));
            form.number(tr(s::Dialog_TileWidth), 1, 512, w, 1, NUMBER_WIDTH, true, window, cx);
            form.number(tr(s::Dialog_TileHeight), 1, 512, h, 1, NUMBER_WIDTH, true, window, cx);
        };
        self.form_dialog(title(key), 380.0, None, build, move |v, window, cx| done(v, width.get(), height.get(), window, cx), window, cx);
    }

    /// `TilemapDialogs.NewLayerAsync`: a tilemap layer of the size asked, above the active one; the Tiles panel shows.
    pub(crate) fn new_tilemap_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view_id) = self.editor.view().map(|v| v.id()) else { return };
        self.tile_size_dialog(s::Command_NewTilemapLayer, move |v, width, height, _, cx| {
            if v.editor.view().map(|v| v.id()) != Some(view_id) {
                return;
            }
            v.show_panel("tiles", cx);
            sharex_pixel_editor::commands::new_tilemap_layer(&mut v.editor, width, height, &title(s::Command_NewTilemapLayer));
            v.after_tool(cx);
        }, window, cx);
    }

    /// `TilemapDialogs.ConvertAsync`: the active pixel layer is cut into tiles of the size asked; the Tiles panel shows
    /// and the status bar says how many tiles were made.
    pub(crate) fn convert_to_tilemap_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view_id) = self.editor.view().map(|v| v.id()) else { return };
        let Some(sprite) = self.editor.sprite() else { return };
        let Some(layer) = sprite.active_layer().filter(|&l| sprite.pixel_layer(l).is_some_and(|p| p.tileset.is_none())) else { return };
        self.tile_size_dialog(s::Command_ConvertToTilemap, move |v, width, height, _, cx| {
            if v.editor.view().map(|v| v.id()) != Some(view_id) || v.editor.sprite().and_then(|s| s.active_layer()) != Some(layer) {
                return;
            }
            v.show_panel("tiles", cx);
            if let Some(made) = sharex_pixel_editor::commands::convert_to_tilemap(&mut v.editor, width, height, &title(s::Command_ConvertToTilemap)) {
                v.set_status(Some(tr(s::Status_TilesMade).replace("{0}", &made.to_string())));
            }
            v.after_tool(cx);
        }, window, cx);
    }

    /// `TilemapDialogs.ExportAsync`: asks where, then writes the active tilemap layer's tiles as a PNG and its maps as
    /// JSON beside it.
    pub(crate) fn export_tilemap(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view_id) = self.editor.view().map(|v| v.id()) else { return };
        let Some(sprite) = self.editor.sprite() else { return };
        let Some(layer) = sprite.active_layer().filter(|&l| sprite.pixel_layer(l).is_some_and(|p| p.tileset.is_some())) else { return };
        let layer_name = sprite.find_layer(layer).map(|l| l.name.clone()).unwrap_or_default();
        let name = format!("{}-{layer_name}-tiles.png", display_stem(sprite));
        self.pick_save_path(tr(s::Command_ExportTilemap), &name, vec![FileType::new("PNG", &["png"])], window, cx, move |v, path, window, cx| {
            let Some(path) = path else { return };
            let Some(sprite) = v.editor.views().iter().find(|view| Some(view.id()) == Some(view_id)).map(|view| &view.sprite) else { return };
            match tilemap::export_tilemap(sprite, layer, &path) {
                Ok(()) => {
                    let file = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    v.set_status(Some(tr(s::Status_Exported).replace("{0}", &file)));
                    cx.notify();
                }
                Err(e) => v.show_message(format!("{e:#}"), window, cx),
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sharex_pixel_editor::layers::{Tag, TagDirection};

    /// A 4 x 2 sprite of 5 frames with two tags and layers A (bottom), Hidden, Ref (reference) and B (top, in a group).
    fn sprite() -> Sprite {
        let mut sprite = Sprite::create(4, 2, "walk", "A", 0);
        for f in 1..5 {
            sprite.insert_frame(f, None, false);
        }
        let tag = |name: &str, from, to, direction| Tag { name: name.into(), from, to, color: 0, direction, repeat: 1 };
        sprite.tags = vec![tag("run", 1, 2, TagDirection::PingPong), tag("a:b", 3, 9, TagDirection::Reverse)];
        let bottom = sprite.active_layer();
        let mut hidden = sprite.create_pixel_layer("Hidden");
        hidden.visible = false;
        let hidden_id = hidden.id;
        sprite.add_layer(hidden, bottom);
        let mut reference = sprite.create_pixel_layer("Ref");
        reference.as_pixel_mut().unwrap().is_reference = true;
        let reference_id = reference.id;
        sprite.add_layer(reference, Some(hidden_id));
        let group = sprite.create_group("G");
        let group_id = group.id;
        sprite.add_layer(group, Some(reference_id));
        let b = sprite.create_pixel_layer("B");
        sprite.insert_layer(b, group_id, 0);
        sprite
    }

    #[test]
    fn the_frame_choices_are_csharps_in_order() {
        let mut s = sprite();
        let values: Vec<i32> = frame_choices(&s, true).into_iter().map(|(_, v)| v).collect();
        assert_eq!(values, [-1, -4, -2, -3, 0, 1]);
        let names: Vec<String> = frame_choices(&s, false).into_iter().map(|(t, _)| t).collect();
        assert_eq!(names[..3], [tr(s::Export_AllFrames), tr(s::Export_SelectedFrames), tr(s::Export_CurrentFrame)]);
        assert_eq!(names[3], tr(s::Export_Tag).replace("{0}", "run"));
        assert_eq!(choice_frames(&s, -1), [0, 1, 2, 3, 4]);
        assert_eq!(choice_frames(&s, 0), [1, 2]);
        assert_eq!(choice_frames(&s, 1), [9, 8, 7, 6, 5, 4, 3]);
        assert_eq!(default_choice(&s), -1);
        s.set_range(1, 3, 3);
        assert_eq!((default_choice(&s), choice_frames(&s, -2), choice_frames(&s, -3)), (-2, vec![1, 2, 3], vec![3]));
        // No tags: no "as played".
        s.tags.clear();
        assert_eq!(frame_choices(&s, true).len(), 3);
    }

    #[test]
    fn a_split_writes_a_file_per_visible_layer_or_per_tag() {
        let s = sprite();
        let path = Path::new("out/walk.anim.gif");
        let one = jobs(&s, path, 0, &[0, 1], 4);
        assert_eq!(one, [Job { path: path.into(), frames: vec![0, 1], layer: None, frame: 4 }]);
        // Per layer: top first, hidden and reference layers left out.
        let layers: Vec<PathBuf> = jobs(&s, path, 1, &[0], 0).into_iter().map(|j| j.path).collect();
        assert_eq!(layers, [Path::new("out").join("walk.anim-B.gif"), Path::new("out").join("walk.anim-A.gif")]);
        // Per tag: the tag's frames (cut at the last frame) and characters a file name can't hold as `_`.
        let tags = jobs(&s, path, 2, &[0], 0);
        assert_eq!(tags[0].frames, [1, 2]);
        assert_eq!((tags[1].frames.clone(), tags[1].frame), (vec![4, 3], 3));
        assert_eq!(tags[1].path.file_name().unwrap(), "walk.anim-a_b.gif");
    }

    #[test]
    fn the_info_lines_read_as_in_csharp() {
        let s = sprite();
        assert_eq!(export_info(&s, Kind::Gif, -1, 2, 0), tr(s::Export_Info).replace("{0}", "8").replace("{1}", "4").replace("{2}", "5"));
        let still = export_info(&s, Kind::Png, -1, 1, 2);
        assert!(still.contains(tr(s::Export_SingleNote)) && still.ends_with(&tr(s::Export_FileCount).replace("{0}", "2")));
        assert_eq!(guess_cell(64, 16), 16);
        assert_eq!(guess_cell(16, 48), 16);
        assert_eq!(guess_cell(100, 70), 32);
        assert_eq!(guess_cell(20, 30), 20);
        assert_eq!(import_info(64, 16, 16, 16, 0, 0), tr(s::Sheet_ImportInfo).replace("{0}", "4").replace("{1}", "1").replace("{2}", "4"));
        assert_eq!(import_info(10, 10, 4, 4, 1, 2), tr(s::Sheet_ImportInfo).replace("{0}", "1").replace("{1}", "1").replace("{2}", "1"));
        assert_eq!(import_info(4, 4, 4, 4, 9, 0), tr(s::Sheet_ImportInfo).replace("{0}", "0").replace("{1}", "0").replace("{2}", "0"));
    }

    #[test]
    fn a_sheet_too_large_says_why_in_its_info_line() {
        let s = Sprite::new(Sprite::MAX_SIZE, Sprite::MAX_SIZE);
        let values = SheetValues { layout: SheetLayout::Horizontal, columns: 8, padding: 0, spacing: 0, scale: 8, smooth: false, trim: false, merge: false, metadata: true };
        assert!(sheet_info(&s, &[0], values).contains("too large"));
    }

    #[test]
    fn formats_round_trip_through_the_setting() {
        for kind in KINDS {
            assert_eq!(Kind::from_setting(kind.setting()), kind);
        }
        assert_eq!(Kind::from_setting(".bmp"), Kind::Png);
        assert_eq!(Kind::Apng.file_type().extensions, ["png", "apng"]);
    }
}
