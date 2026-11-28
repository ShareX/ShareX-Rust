//! The project file, `.sxpixel` (`SaveProject` and `LoadProject` in `Core/SpriteFile.cs`): a ZIP archive holding
//! `sprite.json` (the document) and one PNG per cel image (`cels/<n>.png`, cropped to its content) and per tileset
//! (`tilesets/<n>.png`, the tiles in one row). Files the C# app saved open here with the same document, and files saved
//! here open in the C# app; `scripts/pixel-editor-parity` checks both ways.
//!
//! The JSON is `System.Text.Json`'s: PascalCase names (read case-sensitively, as C# does), enums by name (read without
//! regard to case, or as numbers), properties that are null left out, indented. Version 1 is the only version so far.

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::argb;
use crate::buffer::PixelBuffer;
use crate::codec;
use crate::geometry::{PointI, RectI};
use crate::layers::{BlendMode, Cel, CelImage, CelImageId, FrameInfo, GroupLayer, Layer, LayerId, LayerKind, PixelLayer, Slice, Tag, TagDirection, Tileset};
use crate::sprite::Sprite;
use crate::tilemap;

pub const PROJECT_EXTENSION: &str = ".sxpixel";

/// Whether a path names a project file (by its extension, ignoring case).
pub fn is_project(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case(&PROJECT_EXTENSION[1..]))
}

// ---------------------------------------------------------------- enums as names

fn enum_from_json<T: Copy>(value: &serde_json::Value, all: &[T], name: impl Fn(T) -> &'static str) -> Option<T> {
    match value {
        serde_json::Value::String(s) => all.iter().copied().find(|v| name(*v).eq_ignore_ascii_case(s.trim())),
        serde_json::Value::Number(n) => n.as_u64().and_then(|i| usize::try_from(i).ok()).and_then(|i| all.get(i).copied()),
        _ => None,
    }
}

const DIRECTIONS: [TagDirection; 4] = [TagDirection::Forward, TagDirection::Reverse, TagDirection::PingPong, TagDirection::PingPongReverse];

fn ser_blend<S: Serializer>(value: &BlendMode, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(value.name())
}

fn de_blend<'de, D: Deserializer<'de>>(d: D) -> Result<BlendMode, D::Error> {
    let value = serde_json::Value::deserialize(d)?;
    enum_from_json(&value, &BlendMode::ALL, BlendMode::name).ok_or_else(|| serde::de::Error::custom(format!("unknown blend mode {value}")))
}

fn ser_direction<S: Serializer>(value: &TagDirection, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(value.name())
}

fn de_direction<'de, D: Deserializer<'de>>(d: D) -> Result<TagDirection, D::Error> {
    let value = serde_json::Value::deserialize(d)?;
    enum_from_json(&value, &DIRECTIONS, TagDirection::name).ok_or_else(|| serde::de::Error::custom(format!("unknown tag direction {value}")))
}

// ---------------------------------------------------------------- the JSON, field for field with the C# DTOs

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct ProjectDto {
    version: i32,
    width: i32,
    height: i32,
    frames: Vec<i32>,
    tags: Vec<TagDto>,
    slices: Vec<SliceDto>,
    palette: Vec<String>,
    images: Vec<ImageDto>,
    layers: Vec<LayerDto>,
    active_frame: i32,
}

impl Default for ProjectDto {
    fn default() -> Self {
        Self {
            version: 1,
            width: 0,
            height: 0,
            frames: Vec::new(),
            tags: Vec::new(),
            slices: Vec::new(),
            palette: Vec::new(),
            images: Vec::new(),
            layers: Vec::new(),
            active_frame: 0,
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct TagDto {
    name: String,
    from: i32,
    to: i32,
    color: String,
    #[serde(serialize_with = "ser_direction", deserialize_with = "de_direction")]
    direction: TagDirection,
    repeat: i32,
}

impl Default for TagDto {
    fn default() -> Self {
        Self { name: String::new(), from: 0, to: 0, color: "4A90D9".to_owned(), direction: TagDirection::Forward, repeat: 0 }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct SliceDto {
    name: String,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    color: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    center: Option<Vec<i32>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pivot: Option<Vec<i32>>,
}

impl Default for SliceDto {
    fn default() -> Self {
        Self { name: String::new(), x: 0, y: 0, width: 0, height: 0, color: "3FB950".to_owned(), center: None, pivot: None }
    }
}

#[derive(Serialize, Deserialize, Default)]
#[serde(rename_all = "PascalCase", default)]
struct ImageDto {
    x: i32,
    y: i32,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct CelDto {
    image: i32,
    opacity: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    map: Option<Vec<i32>>,
}

impl Default for CelDto {
    fn default() -> Self {
        Self { image: 0, opacity: 255, map: None }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct LayerDto {
    name: String,
    group: bool,
    visible: bool,
    locked: bool,
    reference: bool,
    collapsed: bool,
    active: bool,
    opacity: i32,
    #[serde(serialize_with = "ser_blend", deserialize_with = "de_blend")]
    blend: BlendMode,
    #[serde(skip_serializing_if = "Option::is_none")]
    cels: Option<Vec<Option<CelDto>>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    children: Option<Vec<LayerDto>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tile_width: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tile_height: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tileset: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tile_count: Option<i32>,
}

impl Default for LayerDto {
    fn default() -> Self {
        Self {
            name: String::new(),
            group: false,
            visible: true,
            locked: false,
            reference: false,
            collapsed: false,
            active: false,
            opacity: 255,
            blend: BlendMode::Normal,
            cels: None,
            children: None,
            tile_width: None,
            tile_height: None,
            tileset: None,
            tile_count: None,
        }
    }
}

// ---------------------------------------------------------------- saving

struct SaveState<'a> {
    sprite: &'a Sprite,
    images: HashMap<CelImageId, i32>,
    pending: Vec<(Arc<PixelBuffer>, RectI)>,
    image_dtos: Vec<ImageDto>,
    tilesets: Vec<PixelBuffer>,
}

impl SaveState<'_> {
    fn convert(&mut self, layer: &Layer) -> LayerDto {
        let mut result = LayerDto {
            name: layer.name.clone(),
            visible: layer.visible,
            locked: layer.locked,
            opacity: layer.opacity,
            blend: layer.blend,
            active: self.sprite.active_layer() == Some(layer.id),
            ..LayerDto::default()
        };
        match &layer.kind {
            LayerKind::Group(group) => {
                result.group = true;
                result.collapsed = group.collapsed;
                result.children = Some(group.children.iter().map(|c| self.convert(c)).collect());
            }
            LayerKind::Pixel(pixels) => {
                result.reference = pixels.is_reference;
                if let Some(set) = &pixels.tileset {
                    result.tile_width = Some(set.tile_width);
                    result.tile_height = Some(set.tile_height);
                    result.tile_count = Some(set.tiles.len() as i32 - 1);
                    result.tileset = Some(self.tilesets.len() as i32);
                    self.tilesets.push(tilemap::render_tileset(set, 1.max(set.tiles.len() as i32 - 1)));
                }
                let mut cels = Vec::new();
                for cel in &pixels.cels {
                    let image = cel.and_then(|c| self.sprite.image(c.image).map(|i| (c, i)));
                    let Some((cel, image)) = image else {
                        cels.push(None);
                        continue;
                    };
                    let Some(bounds) = image.buffer.content_bounds() else {
                        cels.push(None);
                        continue;
                    };
                    let index = *self.images.entry(cel.image).or_insert_with(|| {
                        self.pending.push((image.buffer.clone(), bounds));
                        self.image_dtos.push(ImageDto { x: bounds.left, y: bounds.top });
                        self.pending.len() as i32 - 1
                    });
                    let map = if pixels.tileset.is_some() { image.map.clone() } else { None };
                    cels.push(Some(CelDto { image: index, opacity: cel.opacity, map }));
                }
                result.cels = Some(cels);
            }
        }
        result
    }
}

/// `SpriteFile.SaveProject`: writes the sprite to `path` through a temporary file next to it, which replaces `path`
/// once it is complete.
pub fn save_project(sprite: &Sprite, path: &Path) -> Result<()> {
    let bytes = project_bytes(sprite)?;
    let mut temp = path.as_os_str().to_owned();
    temp.push(".tmp");
    let temp = PathBuf::from(temp);
    std::fs::write(&temp, bytes).with_context(|| format!("writing {}", temp.display()))?;
    std::fs::rename(&temp, path).with_context(|| format!("replacing {}", path.display()))
}

/// The bytes of a project file.
pub fn project_bytes(sprite: &Sprite) -> Result<Vec<u8>> {
    let mut state = SaveState { sprite, images: HashMap::new(), pending: Vec::new(), image_dtos: Vec::new(), tilesets: Vec::new() };
    let layers: Vec<LayerDto> = sprite.root().children.iter().map(|l| state.convert(l)).collect();
    let dto = ProjectDto {
        version: 1,
        width: sprite.width(),
        height: sprite.height(),
        frames: sprite.frames.iter().map(|f| f.duration).collect(),
        tags: sprite
            .tags
            .iter()
            .map(|t| TagDto { name: t.name.clone(), from: t.from, to: t.to, color: argb::to_hex(t.color), direction: t.direction, repeat: t.repeat })
            .collect(),
        slices: sprite
            .slices
            .iter()
            .map(|s| SliceDto {
                name: s.name.clone(),
                x: s.bounds.left,
                y: s.bounds.top,
                width: s.bounds.width(),
                height: s.bounds.height(),
                color: argb::to_hex(s.color),
                center: s.center.map(|c| vec![c.left, c.top, c.width(), c.height()]),
                pivot: s.pivot.map(|p| vec![p.x, p.y]),
            })
            .collect(),
        palette: sprite.palette.iter().map(|&c| argb::to_hex(c)).collect(),
        images: std::mem::take(&mut state.image_dtos),
        layers,
        active_frame: sprite.active_frame(),
    };

    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let deflated = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    // PNG data is already compressed.
    let stored = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    zip.start_file("sprite.json", deflated)?;
    zip.write_all(&serde_json::to_vec_pretty(&dto)?)?;
    for (i, (buffer, bounds)) in state.pending.iter().enumerate() {
        zip.start_file(format!("cels/{i}.png"), stored)?;
        zip.write_all(&codec::encode_png(&buffer.crop(*bounds))?)?;
    }
    for (i, sheet) in state.tilesets.iter().enumerate() {
        zip.start_file(format!("tilesets/{i}.png"), stored)?;
        zip.write_all(&codec::encode_png(sheet)?)?;
    }
    Ok(zip.finish()?.into_inner())
}

// ---------------------------------------------------------------- loading

type Archive = zip::ZipArchive<std::io::Cursor<Vec<u8>>>;

fn entry_bytes(zip: &mut Archive, name: &str) -> Option<Vec<u8>> {
    let mut entry = zip.by_name(name).ok()?;
    let mut bytes = Vec::new();
    entry.read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

/// Reads a tileset saved as one row of tiles; a missing image, or one whose pixels cannot be read, gives a tileset with
/// only the empty tile. Data no codec opens fails the load, as `SKBitmap.Decode` throws for it in C#.
fn load_tileset(zip: &mut Archive, index: i32, tile_width: i32, tile_height: i32, count: i32) -> Result<Tileset> {
    let mut set = Tileset::new(tile_width, tile_height);
    if index < 0 || count <= 0 {
        return Ok(set);
    }
    let Some(bytes) = entry_bytes(zip, &format!("tilesets/{index}.png")) else {
        return Ok(set);
    };
    let Some(strip) = codec::decode_bitmap(&bytes).with_context(|| format!("tileset {index} is damaged"))? else {
        return Ok(set);
    };
    for i in 0..count {
        set.tiles.push(Arc::new(strip.crop(RectI::from_xywh(i * tile_width, 0, tile_width, tile_height))));
    }
    Ok(set)
}

struct LoadState<'a> {
    zip: &'a mut Archive,
    dto_images: &'a [ImageDto],
    width: i32,
    height: i32,
    sprite: Sprite,
    images: HashMap<i32, CelImageId>,
    /// The layers in drawing order as they are built, and which one was marked active (the last).
    built: usize,
    active: Option<usize>,
}

impl LoadState<'_> {
    /// The image a cel names; `None` for an index out of range, a missing entry or pixels that cannot be read (not
    /// remembered, as in C#, so each cel looks again). Data no codec opens fails the load, as `SKBitmap.Decode`
    /// throws for it in C#.
    fn load_image(&mut self, index: i32) -> Result<Option<CelImageId>> {
        if let Some(&image) = self.images.get(&index) {
            return Ok(Some(image));
        }
        if index < 0 || index as usize >= self.dto_images.len() {
            return Ok(None);
        }
        let Some(bytes) = entry_bytes(self.zip, &format!("cels/{index}.png")) else {
            return Ok(None);
        };
        let Some(decoded) = codec::decode_bitmap(&bytes).with_context(|| format!("cel image {index} is damaged"))? else {
            return Ok(None);
        };
        let mut buffer = PixelBuffer::new(self.width, self.height);
        let at = &self.dto_images[index as usize];
        buffer.blit(&decoded, at.x, at.y, false, 255);
        let id = self.sprite.add_image(CelImage::new(buffer));
        self.images.insert(index, id);
        Ok(Some(id))
    }

    fn convert(&mut self, source: &LayerDto) -> Result<Layer> {
        let mut layer = if source.group {
            let mut group = Layer::group(LayerId(0), "");
            let children = source.children.as_deref().unwrap_or(&[]).iter().map(|c| self.convert(c)).collect::<Result<Vec<_>>>()?;
            group.as_group_mut().expect("group").children = children;
            group.as_group_mut().expect("group").collapsed = source.collapsed;
            group
        } else {
            let mut pixels = PixelLayer { is_reference: source.reference, ..PixelLayer::default() };
            if let (Some(tw), Some(th)) = (source.tile_width, source.tile_height)
                && tw > 0
                && th > 0
            {
                pixels.tileset = Some(load_tileset(self.zip, source.tileset.unwrap_or(-1), tw, th, source.tile_count.unwrap_or(0))?);
            }
            for cel in source.cels.as_deref().unwrap_or(&[]) {
                let image = match cel {
                    Some(c) => self.load_image(c.image)?,
                    None => None,
                };
                let (Some(cel), Some(image)) = (cel, image) else {
                    pixels.cels.push(None);
                    continue;
                };
                if let (Some(set), Some(map)) = (&pixels.tileset, &cel.map)
                    && map.len() as i32 == set.columns(self.width) * set.rows(self.height)
                {
                    let count = set.tiles.len() as i32;
                    let target = self.sprite.image_mut(image).expect("image");
                    target.map = Some(map.iter().map(|&t| if t >= 0 && t < count { t } else { 0 }).collect());
                    target.rendered = Some(target.buffer.clone());
                }
                pixels.cels.push(Some(Cel { image, opacity: cel.opacity.clamp(0, 255) }));
            }
            Layer { kind: LayerKind::Pixel(pixels), ..Layer::pixel(LayerId(0), "") }
        };
        layer.name = source.name.clone();
        layer.visible = source.visible;
        layer.locked = source.locked;
        layer.opacity = source.opacity.clamp(0, 255);
        layer.blend = source.blend;
        // Layers are numbered as they are finished, children before their group: drawing order, the order `adopt` gives
        // ids in. C# keeps the last layer marked active it finishes.
        if source.active {
            self.active = Some(self.built);
        }
        self.built += 1;
        Ok(layer)
    }
}

/// `SpriteFile.LoadProject`: opens a project file. The title is the file name without its extension.
pub fn load_project(path: &Path) -> Result<Sprite> {
    let mut bytes = Vec::new();
    File::open(path).and_then(|mut f| f.read_to_end(&mut bytes)).with_context(|| format!("reading {}", path.display()))?;
    let mut sprite = load_project_bytes(bytes)?;
    sprite.title = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    sprite.file_path = Some(path.to_path_buf());
    Ok(sprite)
}

/// [`load_project`] on a file's contents, with no title or path.
pub fn load_project_bytes(bytes: Vec<u8>) -> Result<Sprite> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).context("not a project file")?;
    let json = entry_bytes(&mut zip, "sprite.json").context("the project has no sprite.json")?;
    // System.Text.Json reads a UTF-8 byte order mark at the start of the stream.
    let json = json.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&json);
    let dto: ProjectDto = serde_json::from_slice(json).context("reading sprite.json")?;
    if dto.width < 1 || dto.height < 1 || dto.width > Sprite::MAX_SIZE || dto.height > Sprite::MAX_SIZE {
        bail!("the project's size is out of range");
    }
    let sprite = Sprite::new(dto.width, dto.height);
    let mut state = LoadState { zip: &mut zip, dto_images: &dto.images, width: dto.width, height: dto.height, sprite, images: HashMap::new(), built: 0, active: None };
    let children: Vec<Layer> = dto.layers.iter().map(|l| state.convert(l)).collect::<Result<_>>()?;
    let active = state.active;
    let mut sprite = state.sprite;

    let tags: Vec<Tag> = dto
        .tags
        .iter()
        .map(|t| Tag {
            name: t.name.clone(),
            from: t.from,
            to: t.to,
            color: argb::try_parse_hex(&t.color).unwrap_or(0xFF4A_90D9),
            direction: t.direction,
            repeat: t.repeat,
        })
        .collect();
    let slices: Vec<Slice> = dto
        .slices
        .iter()
        .map(|s| Slice {
            name: s.name.clone(),
            bounds: RectI::from_xywh(s.x, s.y, s.width.max(1), s.height.max(1)),
            color: argb::try_parse_hex(&s.color).unwrap_or(0xFF3F_B950),
            center: s.center.as_deref().filter(|r| r.len() == 4).map(|r| RectI::from_xywh(r[0], r[1], r[2].max(1), r[3].max(1))),
            pivot: s.pivot.as_deref().filter(|p| p.len() == 2).map(|p| PointI::new(p[0], p[1])),
        })
        .collect();
    let frame_count = dto.frames.len().max(1) as i32;
    let tags = tags.into_iter().filter(|t| !(t.from < 0 || t.to >= frame_count || t.to < t.from)).collect();
    let frames = dto.frames.iter().map(|&d| FrameInfo { duration: d.clamp(1, 65535) }).collect();
    sprite.adopt(GroupLayer { children, collapsed: false }, frames, tags, slices);
    sprite.palette = dto.palette.iter().map(|h| argb::try_parse_hex(h).unwrap_or(0)).filter(|&c| c != 0).collect();
    if let Some(index) = active {
        let id = sprite.all_layers().get(index).map(|l| l.id);
        sprite.set_active_layer(id);
    }
    sprite.set_active_frame(dto.active_frame, false);
    Ok(sprite)
}
