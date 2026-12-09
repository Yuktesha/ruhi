//! 純 CPU 系統字型目錄與字形向量輪廓算繪模組（零 Win32 GDI 相依）

use std::collections::HashMap;
use std::sync::Arc;
use tiny_skia::{Color, FillRule, Paint, Path, PathBuilder, Pixmap, Transform};

/// 字型樣式分類
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FontKind {
    Regular,
    Bold,
    Mono,
}

/// 文字水平對齊方式
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

struct FontSlot {
    data: Arc<Vec<u8>>,
    face_index: u32,
    units_per_em: f32,
}

/// 主執行緒單次載入、跨工作執行緒唯讀共享之系統字型目錄
pub struct FontCatalog {
    regular: Vec<FontSlot>,
    bold: Vec<FontSlot>,
    mono: Vec<FontSlot>,
}

impl FontCatalog {
    pub fn new() -> Self {
        let mut db = fontdb::Database::new();
        db.load_system_fonts();

        let mut data_cache: HashMap<fontdb::ID, Arc<Vec<u8>>> = HashMap::new();
        let regular_fams = [
            "Microsoft JhengHei",
            "Microsoft JhengHei UI",
            "Segoe UI",
            "Segoe UI Symbol",
            "Arial",
            "MingLiU",
        ];
        let mono_fams = [
            "Cascadia Mono",
            "Consolas",
            "Microsoft JhengHei",
            "Segoe UI",
            "Segoe UI Symbol",
            "Arial",
        ];

        let regular = Self::collect_slots(&db, &mut data_cache, &regular_fams, 400);
        let bold = Self::collect_slots(&db, &mut data_cache, &regular_fams, 700);
        let mono = Self::collect_slots(&db, &mut data_cache, &mono_fams, 400);

        Self {
            regular,
            bold,
            mono,
        }
    }

    fn collect_slots(
        db: &fontdb::Database,
        cache: &mut HashMap<fontdb::ID, Arc<Vec<u8>>>,
        families: &[&str],
        preferred_weight: u16,
    ) -> Vec<FontSlot> {
        let mut slots = Vec::new();
        for &fam in families {
            let weights = if preferred_weight >= 700 {
                [700u16, 400]
            } else {
                [400u16, 700]
            };
            let mut found = None;
            for w in weights {
                let query = fontdb::Query {
                    families: &[fontdb::Family::Name(fam)],
                    weight: fontdb::Weight(w),
                    stretch: fontdb::Stretch::Normal,
                    style: fontdb::Style::Normal,
                };
                if let Some(id) = db.query(&query) {
                    found = Some(id);
                    break;
                }
            }
            if let Some(id) = found {
                if let Some(face_info) = db.face(id) {
                    let face_index = face_info.index;
                    let arc_bytes = if let Some(existing) = cache.get(&id) {
                        Some(Arc::clone(existing))
                    } else {
                        let loaded = db.with_face_data(id, |bytes, _| Arc::new(bytes.to_vec()));
                        if let Some(ref arc) = loaded {
                            cache.insert(id, Arc::clone(arc));
                        }
                        loaded
                    };
                    if let Some(data) = arc_bytes {
                        if let Ok(face) = ttf_parser::Face::parse(&data, face_index) {
                            let upem = face.units_per_em().max(1) as f32;
                            slots.push(FontSlot {
                                data,
                                face_index,
                                units_per_em: upem,
                            });
                        }
                    }
                }
            }
        }
        slots
    }

    fn slots_for(&self, kind: FontKind) -> &[FontSlot] {
        match kind {
            FontKind::Regular => &self.regular,
            FontKind::Bold => &self.bold,
            FontKind::Mono => &self.mono,
        }
    }
}

struct CachedGlyph {
    path: Option<Path>,
    advance_em: f32,
}

/// 每條常駐工作執行緒專屬之字形向量路徑快取
pub struct GlyphCache {
    entries: HashMap<(FontKind, char), CachedGlyph>,
}

impl GlyphCache {
    pub fn new() -> Self {
        Self {
            entries: HashMap::with_capacity(2048),
        }
    }

    fn get_or_build(&mut self, catalog: &FontCatalog, kind: FontKind, ch: char) -> &CachedGlyph {
        if !self.entries.contains_key(&(kind, ch)) {
            let built = Self::build_glyph(catalog, kind, ch);
            self.entries.insert((kind, ch), built);
        }
        &self.entries[&(kind, ch)]
    }

    fn build_glyph(catalog: &FontCatalog, kind: FontKind, ch: char) -> CachedGlyph {
        if ch == ' ' {
            return CachedGlyph {
                path: None,
                advance_em: 0.30,
            };
        }
        if ch == '\u{3000}' {
            return CachedGlyph {
                path: None,
                advance_em: 1.0,
            };
        }
        if ch == '\t' {
            return CachedGlyph {
                path: None,
                advance_em: 1.2,
            };
        }

        for slot in catalog.slots_for(kind) {
            if let Ok(face) = ttf_parser::Face::parse(&slot.data, slot.face_index) {
                if let Some(gid) = face.glyph_index(ch) {
                    let inv_upem = 1.0 / slot.units_per_em;
                    let adv = face
                        .glyph_hor_advance(gid)
                        .map(|a| a as f32 * inv_upem)
                        .unwrap_or(if ch.is_ascii() { 0.52 } else { 1.0 });
                    let mut builder = EmOutlineBuilder {
                        inv_upem,
                        pb: PathBuilder::new(),
                    };
                    let _ = face.outline_glyph(gid, &mut builder);
                    let path = builder.pb.finish();
                    return CachedGlyph {
                        path,
                        advance_em: adv,
                    };
                }
            }
        }

        // 若找不到特定符號字元，回退合理空白步進以免崩潰或異常寬度
        CachedGlyph {
            path: None,
            advance_em: if ch.is_ascii() { 0.52 } else { 1.0 },
        }
    }
}

struct EmOutlineBuilder {
    inv_upem: f32,
    pb: PathBuilder,
}

impl EmOutlineBuilder {
    #[inline]
    fn xy(&self, x: f32, y: f32) -> (f32, f32) {
        (x * self.inv_upem, -y * self.inv_upem)
    }
}

impl ttf_parser::OutlineBuilder for EmOutlineBuilder {
    fn move_to(&mut self, x: f32, y: f32) {
        let (px, py) = self.xy(x, y);
        self.pb.move_to(px, py);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let (px, py) = self.xy(x, y);
        self.pb.line_to(px, py);
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (cx, cy) = self.xy(x1, y1);
        let (px, py) = self.xy(x, y);
        self.pb.quad_to(cx, cy, px, py);
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (c1x, c1y) = self.xy(x1, y1);
        let (c2x, c2y) = self.xy(x2, y2);
        let (px, py) = self.xy(x, y);
        self.pb.cubic_to(c1x, c1y, c2x, c2y, px, py);
    }

    fn close(&mut self) {
        self.pb.close();
    }
}

/// 量測字串於指定字級（px）之水平寬度
pub fn measure_text(
    cache: &mut GlyphCache,
    catalog: &FontCatalog,
    kind: FontKind,
    size_px: f32,
    text: &str,
) -> f32 {
    let mut adv_em = 0.0f32;
    for ch in text.chars() {
        adv_em += cache.get_or_build(catalog, kind, ch).advance_em;
    }
    adv_em * size_px
}

/// 以純 CPU 向量光柵化繪製單行文字（`x, baseline_y` 為實際像素座標）
#[allow(clippy::too_many_arguments)]
pub fn draw_text(
    pm: &mut Pixmap,
    cache: &mut GlyphCache,
    catalog: &FontCatalog,
    kind: FontKind,
    size_px: f32,
    x: f32,
    baseline_y: f32,
    text: &str,
    color: Color,
    align: TextAlign,
) {
    if text.is_empty() || size_px <= 0.5 || color.alpha() <= 0.002 {
        return;
    }
    let total_w = match align {
        TextAlign::Left => 0.0,
        TextAlign::Center => measure_text(cache, catalog, kind, size_px, text),
        TextAlign::Right => measure_text(cache, catalog, kind, size_px, text),
    };
    let mut pen_x = match align {
        TextAlign::Left => x,
        TextAlign::Center => x - total_w * 0.5,
        TextAlign::Right => x - total_w,
    };

    let mut paint = Paint::default();
    paint.set_color(color);
    paint.anti_alias = true;

    for ch in text.chars() {
        let (adv, has_path) = {
            let g = cache.get_or_build(catalog, kind, ch);
            (g.advance_em * size_px, g.path.is_some())
        };
        if has_path {
            let g = cache.get_or_build(catalog, kind, ch);
            if let Some(ref path) = g.path {
                let xf = Transform::from_scale(size_px, size_px).post_translate(pen_x, baseline_y);
                pm.fill_path(path, &paint, FillRule::Winding, xf, None);
            }
        }
        pen_x += adv;
    }
}
