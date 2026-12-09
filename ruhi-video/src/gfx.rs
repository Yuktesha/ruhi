//! 4K 向量繪圖原語、品牌標誌算繪與 RuhI 浮動輸入座介面元件 (`gfx`)

use crate::text::{draw_text, measure_text, FontCatalog, FontKind, GlyphCache, TextAlign};
use tiny_skia::{
    BlendMode, Color, FillRule, FilterQuality, GradientStop, IntSize, LineCap, Paint, Path,
    PathBuilder, Pixmap, PixmapPaint, Point, RadialGradient, SpreadMode, Stroke, StrokeDash,
    Transform,
};

pub const VIRT_W: f32 = 3840.0;
#[allow(dead_code)]
pub const VIRT_H: f32 = 2160.0;

const STUDIO_LOGO_RLE3: &[u8] = include_bytes!("../../assets/studio_logo_640x100.rle3");

// ── 色彩常數與工具 ───────────────────────────────────────────────────────────────────────────

#[inline]
pub fn rgba(r: u8, g: u8, b: u8, a: f32) -> Color {
    Color::from_rgba(
        r as f32 / 255.0,
        g as f32 / 255.0,
        b as f32 / 255.0,
        a.clamp(0.0, 1.0),
    )
    .unwrap_or(Color::TRANSPARENT)
}

#[inline]
pub fn clamp01(t: f32) -> f32 {
    t.clamp(0.0, 1.0)
}

#[inline]
pub fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = clamp01((x - edge0) / (edge1 - edge0).max(1e-6));
    t * t * (3.0 - 2.0 * t)
}

#[inline]
pub fn ease_out_cubic(t: f32) -> f32 {
    let u = 1.0 - clamp01(t);
    1.0 - u * u * u
}

#[inline]
pub fn ease_in_out_cubic(t: f32) -> f32 {
    let x = clamp01(t);
    if x < 0.5 {
        4.0 * x * x * x
    } else {
        let p = -2.0 * x + 2.0;
        1.0 - (p * p * p) * 0.5
    }
}

/// 計算幕內淡入／淡出透明度
#[inline]
pub fn fade_in_out(local_t: f32, dur: f32, fade_in: f32, fade_out: f32) -> f32 {
    let a_in = smoothstep(0.0, fade_in, local_t);
    let a_out = 1.0 - smoothstep((dur - fade_out).max(0.0), dur, local_t);
    (a_in * a_out).clamp(0.0, 1.0)
}

// ── 基本向量幾何原語（實際畫素座標） ──────────────────────────────────────────────────────────

pub fn build_round_rect_path(x: f32, y: f32, w: f32, h: f32, radius: f32) -> Option<Path> {
    if w <= 0.5 || h <= 0.5 {
        return None;
    }
    let r = radius.min(w * 0.5).min(h * 0.5).max(0.0);
    if r <= 0.25 {
        let mut pb = PathBuilder::new();
        pb.move_to(x, y);
        pb.line_to(x + w, y);
        pb.line_to(x + w, y + h);
        pb.line_to(x, y + h);
        pb.close();
        return pb.finish();
    }
    // 三次貝茲圓角近似常數 k = 4*(sqrt(2)-1)/3
    let k = 0.552_284_8 * r;
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.cubic_to(
        x + w,
        y + h - r + k,
        x + w - r + k,
        y + h,
        x + w - r,
        y + h,
    );
    pb.line_to(x + r, y + h);
    pb.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    pb.close();
    pb.finish()
}

pub fn fill_round_rect(pm: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, r: f32, color: Color) {
    if color.alpha() <= 0.002 {
        return;
    }
    if let Some(path) = build_round_rect_path(x, y, w, h, r) {
        let mut paint = Paint::default();
        paint.set_color(color);
        paint.anti_alias = true;
        pm.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    }
}

pub fn stroke_round_rect(
    pm: &mut Pixmap,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    stroke_w: f32,
    color: Color,
) {
    if color.alpha() <= 0.002 || stroke_w <= 0.05 {
        return;
    }
    if let Some(path) = build_round_rect_path(x, y, w, h, r) {
        let mut paint = Paint::default();
        paint.set_color(color);
        paint.anti_alias = true;
        let stroke = Stroke {
            width: stroke_w,
            ..Stroke::default()
        };
        pm.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
    }
}

pub fn fill_circle(pm: &mut Pixmap, cx: f32, cy: f32, r: f32, color: Color) {
    if r <= 0.2 || color.alpha() <= 0.002 {
        return;
    }
    if let Some(path) = PathBuilder::from_circle(cx, cy, r) {
        let mut paint = Paint::default();
        paint.set_color(color);
        paint.anti_alias = true;
        pm.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    }
}

pub fn stroke_circle(pm: &mut Pixmap, cx: f32, cy: f32, r: f32, stroke_w: f32, color: Color) {
    if r <= 0.2 || stroke_w <= 0.05 || color.alpha() <= 0.002 {
        return;
    }
    if let Some(path) = PathBuilder::from_circle(cx, cy, r) {
        let mut paint = Paint::default();
        paint.set_color(color);
        paint.anti_alias = true;
        let stroke = Stroke {
            width: stroke_w,
            ..Stroke::default()
        };
        pm.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
    }
}

pub fn stroke_line(
    pm: &mut Pixmap,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    width: f32,
    color: Color,
) {
    if color.alpha() <= 0.002 || width <= 0.05 {
        return;
    }
    let mut pb = PathBuilder::new();
    pb.move_to(x0, y0);
    pb.line_to(x1, y1);
    if let Some(path) = pb.finish() {
        let mut paint = Paint::default();
        paint.set_color(color);
        paint.anti_alias = true;
        let stroke = Stroke {
            width,
            line_cap: LineCap::Round,
            ..Stroke::default()
        };
        pm.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
    }
}

#[allow(clippy::too_many_arguments)]
pub fn stroke_dashed_line(
    pm: &mut Pixmap,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    width: f32,
    dash_on: f32,
    dash_off: f32,
    color: Color,
) {
    if color.alpha() <= 0.002 || width <= 0.05 {
        return;
    }
    let mut pb = PathBuilder::new();
    pb.move_to(x0, y0);
    pb.line_to(x1, y1);
    if let Some(path) = pb.finish() {
        let mut paint = Paint::default();
        paint.set_color(color);
        paint.anti_alias = true;
        let stroke = Stroke {
            width,
            line_cap: LineCap::Round,
            dash: StrokeDash::new(vec![dash_on.max(1.0), dash_off.max(1.0)], 0.0),
            ..Stroke::default()
        };
        pm.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
    }
}

pub fn fill_radial_glow(pm: &mut Pixmap, cx: f32, cy: f32, r: f32, inner: Color, outer: Color) {
    if r <= 1.0 || inner.alpha() <= 0.002 {
        return;
    }
    let center = Point::from_xy(cx, cy);
    let stops = vec![GradientStop::new(0.0, inner), GradientStop::new(1.0, outer)];
    if let Some(shader) = RadialGradient::new(
        center,
        center,
        r,
        stops,
        SpreadMode::Pad,
        Transform::identity(),
    ) {
        if let Some(path) = PathBuilder::from_circle(cx, cy, r) {
            let paint = Paint {
                shader,
                anti_alias: true,
                ..Paint::default()
            };
            pm.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
        }
    }
}

// ── 靜態工作室背景畫布（每執行緒預繪一次） ──────────────────────────────────────────────────

pub fn render_static_studio_backdrop(w: u32, h: u32) -> Pixmap {
    let mut pm = Pixmap::new(w.max(1), h.max(1)).expect("allocate studio backdrop pixmap");
    pm.fill(rgba(7, 11, 17, 1.0)); // #070B11 深邃玄黑背景

    let wf = w as f32;
    let hf = h as f32;
    let s = wf / VIRT_W;

    // 柔和工作室光暈（左上方微翡翠光韻、右下角低調青藍光韻）
    fill_radial_glow(
        &mut pm,
        wf * 0.50,
        hf * 0.44,
        wf * 0.48,
        rgba(14, 34, 46, 0.45),
        rgba(7, 11, 17, 0.0),
    );
    fill_radial_glow(
        &mut pm,
        wf * 0.22,
        hf * 0.24,
        wf * 0.30,
        rgba(5, 80, 62, 0.14),
        rgba(7, 11, 17, 0.0),
    );

    // 精密製圖網格（120 px @ 4K 尺度）
    let step = (120.0 * s).max(8.0);
    let grid_col = rgba(96, 165, 250, 0.045);
    let mut gx = step;
    while gx < wf - 1.0 {
        stroke_line(&mut pm, gx, 0.0, gx, hf, (1.2 * s).max(0.6), grid_col);
        gx += step;
    }
    let mut gy = step;
    while gy < hf - 1.0 {
        stroke_line(&mut pm, 0.0, gy, wf, gy, (1.2 * s).max(0.6), grid_col);
        gy += step;
    }

    // 中央基準十字細線（承襲 ruDraw 工程語彙）
    let axis_col = rgba(52, 211, 153, 0.08);
    stroke_line(&mut pm, wf * 0.5, 0.0, wf * 0.5, hf, (1.5 * s).max(0.8), axis_col);
    stroke_line(&mut pm, 0.0, hf * 0.5, wf, hf * 0.5, (1.5 * s).max(0.8), axis_col);

    pm
}

// ── 品牌標誌資產（LOGO.svg 純向量 ＋ A Solid GUI Studio RLE3） ────────────────────────────────

/// 由新版 `LOGO.svg` (`viewBox 0 0 120000 120000`, `evenOdd`) 歸一化至 `[0.0..1.0]` 之向量路徑
pub fn build_ruhi_logo_path() -> Path {
    let inv = 1.0 / 120_000.0;
    let mut pb = PathBuilder::new();
    // 子路徑 1：外廓圓弧「R/如」主體
    let x0 = 39_996.74 * inv;
    let y0 = 3.26 * inv;
    pb.move_to(x0, y0);
    pb.cubic_to(
        (39_996.74 + 22_091.39) * inv,
        3.26 * inv,
        (39_996.74 + 40_000.0) * inv,
        (3.26 + 17_908.61) * inv,
        (39_996.74 + 40_000.0) * inv,
        (3.26 + 40_000.0) * inv,
    );
    pb.line_to(79_996.74 * inv, 3.26 * inv);
    pb.line_to(119_996.74 * inv, 3.26 * inv);
    pb.line_to(119_996.74 * inv, 120_003.26 * inv);
    pb.line_to(79_996.74 * inv, 120_003.26 * inv);
    pb.line_to(-3.26 * inv, 120_003.26 * inv);
    pb.line_to(-3.26 * inv, 40_003.26 * inv);
    pb.cubic_to(
        -3.26 * inv,
        (40_003.26 - 22_091.39) * inv,
        (-3.26 + 17_908.61) * inv,
        3.26 * inv,
        39_996.74 * inv,
        3.26 * inv,
    );
    pb.close();

    // 子路徑 2：內鏤空圓弧與直角切口
    pb.move_to(79_996.74 * inv, 40_003.26 * inv);
    pb.cubic_to(
        79_996.74 * inv,
        (40_003.26 + 22_091.39) * inv,
        (79_996.74 - 17_908.61) * inv,
        80_003.26 * inv,
        39_996.74 * inv,
        80_003.26 * inv,
    );
    pb.line_to(79_996.74 * inv, 120_003.26 * inv);
    pb.line_to(79_996.74 * inv, 40_003.26 * inv);
    pb.close();

    pb.finish().expect("valid RuhI LOGO.svg vector path")
}

/// 於中心 `(cx, cy)` 繪製 `#F58634` 純向量品牌標誌與柔光外暈
pub fn draw_ruhi_logo(pm: &mut Pixmap, logo_path: &Path, cx: f32, cy: f32, size: f32, alpha: f32) {
    if alpha <= 0.002 || size <= 2.0 {
        return;
    }
    fill_radial_glow(
        pm,
        cx,
        cy,
        size * 0.92,
        rgba(245, 134, 52, 0.22 * alpha),
        rgba(245, 134, 52, 0.0),
    );
    let mut paint = Paint::default();
    paint.set_color(rgba(245, 134, 52, alpha)); // #F58634 品牌活力橘
    paint.anti_alias = true;
    let xf = Transform::from_scale(size, size).post_translate(cx - size * 0.5, cy - size * 0.5);
    pm.fill_path(logo_path, &paint, FillRule::EvenOdd, xf, None);
}

/// 解碼 `RLGO` 緊湊 RLE Alpha 資源，回傳深色主題之 `A Solid GUI Studio` 預乘 RGBA `Pixmap` (`640×100`)
pub fn build_studio_logo_pixmap() -> Option<Pixmap> {
    let data = STUDIO_LOGO_RLE3;
    if data.len() < 10 || &data[0..4] != b"RLGO" {
        return None;
    }
    let w = u16::from_le_bytes([data[4], data[5]]) as u32;
    let h = u16::from_le_bytes([data[6], data[7]]) as u32;
    let layer_count = data[8] as usize;
    if w == 0 || h == 0 || layer_count != 3 {
        return None;
    }
    let expected = (w as usize).checked_mul(h as usize)?;
    let mut cursor = 10usize;
    let mut layers = Vec::with_capacity(3);
    for _ in 0..3 {
        let mut alphas = Vec::with_capacity(expected);
        while alphas.len() < expected {
            if cursor + 1 >= data.len() {
                return None;
            }
            let run_len = data[cursor] as usize;
            let alpha = data[cursor + 1];
            cursor += 2;
            if run_len == 0 || alphas.len() + run_len > expected {
                return None;
            }
            alphas.resize(alphas.len() + run_len, alpha);
        }
        layers.push(alphas);
    }

    let palette: [([u8; 3], &Vec<u8>); 3] = [
        ([0x00, 0xA2, 0xE9], &layers[0]), // Cyan
        ([0xE4, 0x00, 0x82], &layers[1]), // Magenta
        ([0xE8, 0xEE, 0xF8], &layers[2]), // Soft Ice White ink on dark canvas
    ];
    let mut out = vec![0u8; expected * 4];
    for (rgb, alphas) in palette {
        let (r, g, b) = (rgb[0] as u32, rgb[1] as u32, rgb[2] as u32);
        for i in 0..expected {
            let sa = alphas[i] as u32;
            if sa == 0 {
                continue;
            }
            let off = i * 4;
            let sr = (r * sa + 127) / 255;
            let sg = (g * sa + 127) / 255;
            let sb = (b * sa + 127) / 255;
            let inv = 255 - sa;
            out[off] = (sr + (out[off] as u32 * inv + 127) / 255).min(255) as u8;
            out[off + 1] = (sg + (out[off + 1] as u32 * inv + 127) / 255).min(255) as u8;
            out[off + 2] = (sb + (out[off + 2] as u32 * inv + 127) / 255).min(255) as u8;
            out[off + 3] = (sa + (out[off + 3] as u32 * inv + 127) / 255).min(255) as u8;
        }
    }
    let size = IntSize::from_wh(w, h)?;
    Pixmap::from_vec(out, size)
}

pub fn draw_studio_logo(pm: &mut Pixmap, studio_pm: &Pixmap, cx: f32, cy: f32, target_h: f32, alpha: f32) {
    if alpha <= 0.002 || target_h <= 1.0 {
        return;
    }
    let sw = studio_pm.width() as f32;
    let sh = studio_pm.height() as f32;
    let scale = target_h / sh.max(1.0);
    let target_w = sw * scale;
    let xf = Transform::from_scale(scale, scale).post_translate(cx - target_w * 0.5, cy - target_h * 0.5);
    let paint = PixmapPaint {
        opacity: alpha.clamp(0.0, 1.0),
        blend_mode: BlendMode::SourceOver,
        quality: FilterQuality::Bilinear,
    };
    pm.draw_pixmap(0, 0, studio_pm.as_ref(), &paint, xf, None);
}

// ── RuhI 浮動輸入座擬真元件 ─────────────────────────────────────────────────────────────────

pub struct InputDeskSpec<'a> {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub scale: f32,
    pub alpha: f32,
    pub badge: &'a str,
    pub badge_color: Color,
    pub sub_label: &'a str,
    pub composed: &'a str,
    pub preedit: &'a str,
    pub candidates: &'a [&'a str],
    pub selected_cand: usize,
    pub cursor_blink: bool,
}

#[allow(clippy::too_many_arguments)]
pub fn draw_ruhi_input_desk(
    pm: &mut Pixmap,
    cache: &mut GlyphCache,
    catalog: &FontCatalog,
    spec: &InputDeskSpec<'_>,
) {
    if spec.alpha <= 0.002 {
        return;
    }
    let s = spec.scale;
    let a = spec.alpha;
    let row_comp_h = 98.0 * s;
    let has_cands = !spec.candidates.is_empty();
    let row_cand_h = if has_cands { 78.0 * s } else { 0.0 };
    let total_h = row_comp_h + row_cand_h;
    let rad = 20.0 * s;

    // 外框柔光＋陰影感底板 (#1E1E22)
    fill_round_rect(
        pm,
        spec.x - 4.0 * s,
        spec.y - 4.0 * s,
        spec.w + 8.0 * s,
        total_h + 12.0 * s,
        rad + 4.0 * s,
        rgba(0, 0, 0, 0.45 * a),
    );
    fill_round_rect(pm, spec.x, spec.y, spec.w, total_h, rad, rgba(30, 30, 34, 0.96 * a));

    // 組字列底色 (#252530)
    fill_round_rect(
        pm,
        spec.x + 6.0 * s,
        spec.y + 6.0 * s,
        spec.w - 12.0 * s,
        row_comp_h - 10.0 * s,
        14.0 * s,
        rgba(37, 37, 48, 0.98 * a),
    );

    // 候選列底色 (#1A1A1E)
    if has_cands {
        fill_round_rect(
            pm,
            spec.x + 6.0 * s,
            spec.y + row_comp_h,
            spec.w - 12.0 * s,
            row_cand_h - 6.0 * s,
            14.0 * s,
            rgba(26, 26, 30, 0.98 * a),
        );
    }

    // 徽章圓角方塊
    let badge_w = 64.0 * s;
    let badge_h = 56.0 * s;
    let bx = spec.x + 22.0 * s;
    let by = spec.y + (row_comp_h - badge_h) * 0.5;
    fill_round_rect(pm, bx, by, badge_w, badge_h, 12.0 * s, spec.badge_color);
    draw_text(
        pm,
        cache,
        catalog,
        FontKind::Bold,
        34.0 * s,
        bx + badge_w * 0.5,
        by + 40.0 * s,
        spec.badge,
        rgba(255, 255, 255, a),
        TextAlign::Center,
    );

    // 「半 | 模式」狀態字樣
    let sub_x = bx + badge_w + 18.0 * s;
    draw_text(
        pm,
        cache,
        catalog,
        FontKind::Regular,
        28.0 * s,
        sub_x,
        spec.y + 60.0 * s,
        spec.sub_label,
        rgba(176, 176, 184, a),
        TextAlign::Left,
    );
    let sub_w = measure_text(cache, catalog, FontKind::Regular, 28.0 * s, spec.sub_label);

    // 分隔線
    let sep_x = sub_x + sub_w + 20.0 * s;
    stroke_line(
        pm,
        sep_x,
        spec.y + 22.0 * s,
        sep_x,
        spec.y + row_comp_h - 22.0 * s,
        2.0 * s,
        rgba(70, 72, 86, a),
    );

    // 組字翡翠綠正文 (#34D399) + 未定注音／拼音橘色預編輯碼
    let text_x = sep_x + 24.0 * s;
    let baseline_y = spec.y + 64.0 * s;
    draw_text(
        pm,
        cache,
        catalog,
        FontKind::Bold,
        44.0 * s,
        text_x,
        baseline_y,
        spec.composed,
        rgba(52, 211, 153, a),
        TextAlign::Left,
    );
    let comp_w = measure_text(cache, catalog, FontKind::Bold, 44.0 * s, spec.composed);

    let mut caret_x = text_x + comp_w;
    if !spec.preedit.is_empty() {
        let pre_x = caret_x + 8.0 * s;
        draw_text(
            pm,
            cache,
            catalog,
            FontKind::Mono,
            34.0 * s,
            pre_x,
            baseline_y - 2.0 * s,
            spec.preedit,
            rgba(251, 191, 36, a),
            TextAlign::Left,
        );
        caret_x = pre_x + measure_text(cache, catalog, FontKind::Mono, 34.0 * s, spec.preedit);
    }

    if spec.cursor_blink {
        stroke_line(
            pm,
            caret_x + 5.0 * s,
            spec.y + 24.0 * s,
            caret_x + 5.0 * s,
            spec.y + row_comp_h - 24.0 * s,
            3.5 * s,
            rgba(96, 165, 250, 0.95 * a),
        );
    }

    // 候選詞列
    if has_cands {
        let mut cx = spec.x + 26.0 * s;
        let cy_base = spec.y + row_comp_h + 48.0 * s;
        for (idx, cand) in spec.candidates.iter().enumerate() {
            let num_str = format!("{}.", idx + 1);
            let num_w = measure_text(cache, catalog, FontKind::Mono, 28.0 * s, &num_str);
            let cand_w = measure_text(cache, catalog, FontKind::Regular, 34.0 * s, cand);
            let item_w = num_w + cand_w + 34.0 * s;
            let is_sel = idx == spec.selected_cand;
            if is_sel {
                fill_round_rect(
                    pm,
                    cx - 10.0 * s,
                    spec.y + row_comp_h + 10.0 * s,
                    item_w,
                    row_cand_h - 24.0 * s,
                    10.0 * s,
                    rgba(37, 99, 235, 0.90 * a),
                );
            }
            draw_text(
                pm,
                cache,
                catalog,
                FontKind::Mono,
                28.0 * s,
                cx,
                cy_base,
                &num_str,
                if is_sel {
                    rgba(255, 255, 255, a)
                } else {
                    rgba(129, 140, 248, a)
                },
                TextAlign::Left,
            );
            draw_text(
                pm,
                cache,
                catalog,
                FontKind::Regular,
                34.0 * s,
                cx + num_w + 8.0 * s,
                cy_base,
                cand,
                if is_sel {
                    rgba(255, 255, 255, a)
                } else {
                    rgba(232, 232, 236, a)
                },
                TextAlign::Left,
            );
            cx += item_w + 18.0 * s;
        }
    }

    // 外框描邊 (#3A3A42)
    stroke_round_rect(
        pm,
        spec.x,
        spec.y,
        spec.w,
        total_h,
        rad,
        2.5 * s,
        rgba(58, 58, 66, a),
    );
}
