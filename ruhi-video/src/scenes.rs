//! RuhI (如喜) 六幕 16:9 4K 介紹影片分鏡腳本與向量算繪 (`scenes`)
//!
//! 總長 48 秒（共 6 幕），於虛擬 3840×2160 設計空間中佈局並等比例縮放至任意解析度。

use crate::gfx::{
    build_ruhi_logo_path, build_studio_logo_pixmap, clamp01, draw_ruhi_logo, draw_ruhi_input_desk,
    draw_studio_logo, ease_in_out_cubic, ease_out_cubic, fade_in_out, fill_circle,
    fill_radial_glow, fill_round_rect, render_static_studio_backdrop, rgba, smoothstep,
    stroke_circle, stroke_dashed_line, stroke_line, stroke_round_rect, InputDeskSpec, VIRT_W,
};
use crate::text::{draw_text, measure_text, FontCatalog, FontKind, GlyphCache, TextAlign};
use tiny_skia::{Color, Path, Pixmap};

pub const DEFAULT_DURATION_SEC: f64 = 48.0;

#[derive(Debug, Clone, Copy)]
struct ActSpec {
    start: f32,
    end: f32,
    caption: &'static str,
}

const ACTS: [ActSpec; 6] = [
    ActSpec {
        start: 0.0,
        end: 6.5,
        caption: "第一幕  |  品牌揭幕：如雲行水流自在歡喜",
    },
    ActSpec {
        start: 6.5,
        end: 15.0,
        caption: "第二幕  |  十一種正式輸入模式 × 漢語／通用拼音混打",
    },
    ActSpec {
        start: 15.0,
        end: 24.5,
        caption: "第三幕  |  形式語言學構式引擎與詞網格消歧",
    },
    ActSpec {
        start: 24.5,
        end: 33.5,
        caption: "第四幕  |  龍龕形音：免背字根的形音合流創新",
    },
    ActSpec {
        start: 33.5,
        end: 41.5,
        caption: "第五幕  |  純 CPU 雙向神經重排與實證評測基準",
    },
    ActSpec {
        start: 41.5,
        end: 48.0,
        caption: "第六幕  |  跨平台開源生態與設計出品",
    },
];

/// 每條常駐工作執行緒專屬之重複利用畫布與資產快取（嚴格禁止每幀重新配置大畫布）
pub struct RenderScratch {
    pub width: u32,
    pub height: u32,
    pub bg_pm: Pixmap,
    pub work_pm: Pixmap,
    pub glyph_cache: GlyphCache,
    pub ruhi_logo_path: Path,
    pub studio_logo_pm: Option<Pixmap>,
}

impl RenderScratch {
    pub fn new(width: u32, height: u32) -> Self {
        let w = width.max(1);
        let h = height.max(1);
        Self {
            width: w,
            height: h,
            bg_pm: render_static_studio_backdrop(w, h),
            work_pm: Pixmap::new(w, h).expect("allocate worker Pixmap"),
            glyph_cache: GlyphCache::new(),
            ruhi_logo_path: build_ruhi_logo_path(),
            studio_logo_pm: build_studio_logo_pixmap(),
        }
    }
}

/// 依 `frame_idx / total_frames` 算繪單幀至預先配置之 `out_rgba`（嚴格重用 `RenderScratch`）
pub fn render_intro_frame_into(
    frame_idx: usize,
    total_frames: usize,
    duration_sec: f64,
    show_hud: bool,
    catalog: &FontCatalog,
    scratch: &mut RenderScratch,
    out_rgba: &mut [u8],
) {
    let expected_len = (scratch.width as usize) * (scratch.height as usize) * 4;
    debug_assert_eq!(out_rgba.len(), expected_len);

    // 1. 直接複製靜態工作室網格底圖至 work_pm，零額外堆積配置
    scratch
        .work_pm
        .data_mut()
        .copy_from_slice(scratch.bg_pm.data());

    let progress = if total_frames <= 1 {
        0.0
    } else {
        frame_idx as f32 / (total_frames - 1) as f32
    };
    let t = (progress * duration_sec as f32 * (DEFAULT_DURATION_SEC as f32 / duration_sec as f32))
        .clamp(0.0, DEFAULT_DURATION_SEC as f32);
    let s = scratch.width as f32 / VIRT_W;

    // 2. 分發至目前所屬幕次
    let act_idx = if t < ACTS[0].end {
        0
    } else if t < ACTS[1].end {
        1
    } else if t < ACTS[2].end {
        2
    } else if t < ACTS[3].end {
        3
    } else if t < ACTS[4].end {
        4
    } else {
        5
    };
    let act = ACTS[act_idx];
    let local_t = (t - act.start).max(0.0);
    let act_dur = (act.end - act.start).max(0.1);
    let master_alpha = fade_in_out(local_t, act_dur, 0.45, 0.45);

    match act_idx {
        0 => render_act1_opening(scratch, catalog, s, local_t, act_dur, master_alpha),
        1 => render_act2_eleven_modes(scratch, catalog, s, local_t, act_dur, master_alpha),
        2 => render_act3_constructions(scratch, catalog, s, local_t, act_dur, master_alpha),
        3 => render_act4_longkan(scratch, catalog, s, local_t, act_dur, master_alpha),
        4 => render_act5_benchmark(scratch, catalog, s, local_t, act_dur, master_alpha),
        _ => render_act6_ecosystem(scratch, catalog, s, local_t, act_dur, master_alpha),
    }

    // 3. 常駐角落 HUD 與章節進度條
    if show_hud {
        render_hud_chrome(scratch, catalog, s, act_idx, local_t, act_dur, t);
    }

    // 4. 輸出（tiny-skia 內部已為預乘 RGBA，不透明底圖上預乘值與直通 RGBA 等價；
    //    為保證標準 RGBA8 語義，仍強制置 alpha = 255）
    let src = scratch.work_pm.data();
    out_rgba.copy_from_slice(src);
    for px in out_rgba.chunks_exact_mut(4) {
        px[3] = 255;
    }
}

// ── 常駐 HUD 與進度條 ───────────────────────────────────────────────────────────────────────

fn render_hud_chrome(
    sc: &mut RenderScratch,
    cat: &FontCatalog,
    s: f32,
    act_idx: usize,
    local_t: f32,
    act_dur: f32,
    global_t: f32,
) {
    let pm = &mut sc.work_pm;
    let cache = &mut sc.glyph_cache;

    // 左上角品牌膠囊
    let hud_text = "RuhI (如喜)  |  v0.9.9.12.6  ·  Pure Rust 通用智慧型輸入法";
    let hud_sz = 30.0 * s;
    let hud_w = measure_text(cache, cat, FontKind::Regular, hud_sz, hud_text) + 72.0 * s;
    let hx = 88.0 * s;
    let hy = 52.0 * s;
    let hh = 64.0 * s;
    fill_round_rect(pm, hx, hy, hud_w, hh, 16.0 * s, rgba(16, 22, 32, 0.88));
    stroke_round_rect(pm, hx, hy, hud_w, hh, 16.0 * s, 1.8 * s, rgba(58, 74, 96, 0.75));
    draw_text(
        pm,
        cache,
        cat,
        FontKind::Regular,
        hud_sz,
        hx + 36.0 * s,
        hy + 43.0 * s,
        hud_text,
        rgba(226, 232, 240, 0.94),
        TextAlign::Left,
    );

    // 右下角幕次膠囊（嚴格於換幕前淡出、換幕後淡入，杜絕重疊）
    let cap_alpha = fade_in_out(local_t, act_dur, 0.35, 0.35);
    if cap_alpha > 0.01 {
        let cap_text = ACTS[act_idx].caption;
        let cap_sz = 30.0 * s;
        let cap_w = measure_text(cache, cat, FontKind::Regular, cap_sz, cap_text) + 72.0 * s;
        let cx = (VIRT_W - 88.0) * s - cap_w;
        let cy = 2004.0 * s;
        let ch = 64.0 * s;
        fill_round_rect(
            pm,
            cx,
            cy,
            cap_w,
            ch,
            16.0 * s,
            rgba(16, 22, 32, 0.88 * cap_alpha),
        );
        stroke_round_rect(
            pm,
            cx,
            cy,
            cap_w,
            ch,
            16.0 * s,
            1.8 * s,
            rgba(52, 211, 153, 0.45 * cap_alpha),
        );
        draw_text(
            pm,
            cache,
            cat,
            FontKind::Regular,
            cap_sz,
            cx + 36.0 * s,
            cy + 43.0 * s,
            cap_text,
            rgba(226, 232, 240, 0.95 * cap_alpha),
            TextAlign::Left,
        );
    }

    // 底部細緻六段進度軌
    let track_x0 = 88.0 * s;
    let track_w = (VIRT_W - 176.0) * s;
    let track_y = 2114.0 * s;
    let track_h = 6.0 * s;
    let gap = 14.0 * s;
    let total_dur = DEFAULT_DURATION_SEC as f32;
    for a in ACTS {
        let seg_x = track_x0 + (a.start / total_dur) * track_w;
        let seg_w = ((a.end - a.start) / total_dur) * track_w - gap;
        fill_round_rect(pm, seg_x, track_y, seg_w, track_h, 3.0 * s, rgba(35, 45, 62, 0.85));
        let seg_prog = clamp01((global_t - a.start) / (a.end - a.start));
        if seg_prog > 0.001 {
            fill_round_rect(
                pm,
                seg_x,
                track_y,
                seg_w * seg_prog,
                track_h,
                3.0 * s,
                rgba(52, 211, 153, 0.90),
            );
        }
    }
}

// ── 第一幕：品牌揭幕 (0.0s – 6.5s) ──────────────────────────────────────────────────────────

fn render_act1_opening(
    sc: &mut RenderScratch,
    cat: &FontCatalog,
    s: f32,
    t: f32,
    _dur: f32,
    alpha: f32,
) {
    let cx = 1920.0 * s;
    let logo_cy = 670.0 * s;
    let ring_p = ease_out_cubic(t / 1.4);
    let logo_p = ease_out_cubic(t / 1.0);

    // 幾何同心裝飾光環
    let r_outer = (320.0 + 40.0 * ring_p) * s;
    let r_inner = (245.0 + 18.0 * ring_p) * s;
    stroke_circle(
        &mut sc.work_pm,
        cx,
        logo_cy,
        r_outer,
        2.0 * s,
        rgba(245, 134, 52, 0.18 * alpha * ring_p),
    );
    stroke_circle(
        &mut sc.work_pm,
        cx,
        logo_cy,
        r_inner,
        2.4 * s,
        rgba(52, 211, 153, 0.28 * alpha * ring_p),
    );
    // 軌道衛星節點
    let angle = t * 0.55;
    let orb_x = cx + r_outer * angle.cos();
    let orb_y = logo_cy + r_outer * angle.sin();
    fill_circle(
        &mut sc.work_pm,
        orb_x,
        orb_y,
        8.5 * s,
        rgba(52, 211, 153, 0.85 * alpha * ring_p),
    );

    // #F58634 向量如喜標誌
    let logo_size = (290.0 * (0.72 + 0.28 * logo_p)) * s;
    let logo_path = sc.ruhi_logo_path.clone();
    draw_ruhi_logo(&mut sc.work_pm, &logo_path, cx, logo_cy, logo_size, alpha * logo_p);

    // 主標題與副標題
    let title_p = ease_out_cubic((t - 0.35) / 0.85);
    let dy = (36.0 * (1.0 - title_p)) * s;
    draw_text(
        &mut sc.work_pm,
        &mut sc.glyph_cache,
        cat,
        FontKind::Bold,
        118.0 * s,
        cx,
        1180.0 * s + dy,
        "如喜（RuhI）通用智慧型輸入法",
        rgba(241, 245, 249, alpha * title_p),
        TextAlign::Center,
    );

    let sub_p = ease_out_cubic((t - 0.70) / 0.80);
    draw_text(
        &mut sc.work_pm,
        &mut sc.glyph_cache,
        cat,
        FontKind::Mono,
        42.0 * s,
        cx,
        1278.0 * s,
        "Responsive Universal Human Input  ·  v0.9.9.12.6",
        rgba(148, 163, 184, alpha * sub_p),
        TextAlign::Center,
    );

    let motto_p = ease_out_cubic((t - 1.15) / 0.85);
    draw_text(
        &mut sc.work_pm,
        &mut sc.glyph_cache,
        cat,
        FontKind::Bold,
        50.0 * s,
        cx,
        1420.0 * s,
        "「如雲行水流自在歡喜 — 思緒暢行無阻，選字貼合心意」",
        rgba(52, 211, 153, alpha * motto_p),
        TextAlign::Center,
    );

    // 底部三枚技術規格徽章
    let badges = [
        ("100% Pure Rust", rgba(245, 134, 52, 0.90)),
        ("Windows TSF 原生核心", rgba(52, 211, 153, 0.90)),
        ("Apache-2.0 跨平台開源", rgba(96, 165, 250, 0.90)),
    ];
    let badge_p = ease_out_cubic((t - 1.55) / 0.85);
    let chip_w = 500.0 * s;
    let chip_h = 82.0 * s;
    let chip_gap = 56.0 * s;
    let start_x = cx - (chip_w * 1.5 + chip_gap);
    let chip_y = 1600.0 * s;
    for (idx, (lbl, accent)) in badges.iter().enumerate() {
        let bx = start_x + idx as f32 * (chip_w + chip_gap);
        fill_round_rect(
            &mut sc.work_pm,
            bx,
            chip_y,
            chip_w,
            chip_h,
            20.0 * s,
            rgba(22, 29, 41, 0.92 * alpha * badge_p),
        );
        stroke_round_rect(
            &mut sc.work_pm,
            bx,
            chip_y,
            chip_w,
            chip_h,
            20.0 * s,
            2.2 * s,
            rgba(
                (accent.red() * 255.0) as u8,
                (accent.green() * 255.0) as u8,
                (accent.blue() * 255.0) as u8,
                0.55 * alpha * badge_p,
            ),
        );
        draw_text(
            &mut sc.work_pm,
            &mut sc.glyph_cache,
            cat,
            FontKind::Bold,
            34.0 * s,
            bx + chip_w * 0.5,
            chip_y + 53.0 * s,
            lbl,
            rgba(232, 238, 246, alpha * badge_p),
            TextAlign::Center,
        );
    }
}

// ── 第二幕：十一種正式輸入模式 × 漢語／通用拼音 (6.5s – 15.0s) ─────────────────────────────

fn render_act2_eleven_modes(
    sc: &mut RenderScratch,
    cat: &FontCatalog,
    s: f32,
    t: f32,
    _dur: f32,
    alpha: f32,
) {
    let cx = 1920.0 * s;
    let hdr_p = ease_out_cubic(t / 0.7);
    draw_text(
        &mut sc.work_pm,
        &mut sc.glyph_cache,
        cat,
        FontKind::Bold,
        74.0 * s,
        cx,
        245.0 * s,
        "十一種正式輸入模式 · 同座無縫協作",
        rgba(241, 245, 249, alpha * hdr_p),
        TextAlign::Center,
    );
    draw_text(
        &mut sc.work_pm,
        &mut sc.glyph_cache,
        cat,
        FontKind::Regular,
        34.0 * s,
        cx,
        318.0 * s,
        "注音雙拼、漢語／通用拼音混打、形音拆字與日韓歐文整合於單一輸入座",
        rgba(148, 163, 184, alpha * hdr_p),
        TextAlign::Center,
    );

    struct ModeCard {
        badge: &'static str,
        name: &'static str,
        sub: &'static str,
        col: Color,
        is_new: bool,
    }
    let row1 = [
        ModeCard { badge: "許", name: "許氏雙拼", sub: "標準預設雙拼", col: rgba(5, 150, 105, 1.0), is_new: false },
        ModeCard { badge: "標", name: "標準大千", sub: "傳統 41 鍵注音", col: rgba(5, 150, 105, 1.0), is_new: false },
        ModeCard { badge: "倚", name: "倚天 26 鍵", sub: "26 鍵精簡排列", col: rgba(5, 150, 105, 1.0), is_new: false },
        ModeCard { badge: "拼", name: "漢語／通用拼音", sub: "免切換雙軌混打", col: rgba(245, 134, 52, 1.0), is_new: true },
        ModeCard { badge: "歐", name: "泛歐／羅馬字", sub: "英法德西義荷梵", col: rgba(37, 99, 235, 1.0), is_new: false },
    ];
    let row2 = [
        ModeCard { badge: "龍", name: "龍龕形音", sub: "形聲外型免背字根", col: rgba(13, 148, 136, 1.0), is_new: false },
        ModeCard { badge: "四", name: "智慧四角號碼", sub: "九宮格數字取碼", col: rgba(13, 148, 136, 1.0), is_new: false },
        ModeCard { badge: "行", name: "行列 30", sub: "筆形座標音形檢字", col: rgba(13, 148, 136, 1.0), is_new: false },
        ModeCard { badge: "倉", name: "倉頡五代", sub: "支援 * / ? 速成", col: rgba(13, 148, 136, 1.0), is_new: false },
        ModeCard { badge: "日", name: "日文羅馬字", sub: "假名漢字即時轉換", col: rgba(219, 63, 94, 1.0), is_new: false },
        ModeCard { badge: "韓", name: "韓文 RR／兩式", sub: "KS X 5002＋漢字詞", col: rgba(219, 63, 94, 1.0), is_new: false },
    ];

    let draw_row = |sc: &mut RenderScratch, cards: &[ModeCard], y: f32, delay_base: f32| {
        let n = cards.len() as f32;
        let card_w = if cards.len() == 5 { 640.0 * s } else { 525.0 * s };
        let card_h = 280.0 * s;
        let gap = 40.0 * s;
        let total_w = n * card_w + (n - 1.0) * gap;
        let x0 = cx - total_w * 0.5;
        for (i, c) in cards.iter().enumerate() {
            let p = ease_out_cubic((t - (delay_base + i as f32 * 0.12)) / 0.55);
            let card_x = x0 + i as f32 * (card_w + gap);
            let card_y = y + (28.0 * (1.0 - p)) * s;
            let a = alpha * p;
            let bg = if c.is_new {
                rgba(38, 28, 24, 0.94 * a)
            } else {
                rgba(22, 28, 38, 0.92 * a)
            };
            let border = if c.is_new {
                let pulse = 0.65 + 0.35 * (t * 4.2).sin();
                rgba(245, 134, 52, pulse * a)
            } else {
                rgba(58, 70, 90, 0.80 * a)
            };
            fill_round_rect(&mut sc.work_pm, card_x, card_y, card_w, card_h, 22.0 * s, bg);
            stroke_round_rect(
                &mut sc.work_pm,
                card_x,
                card_y,
                card_w,
                card_h,
                22.0 * s,
                if c.is_new { 3.5 * s } else { 2.0 * s },
                border,
            );

            // 徽章圓角方塊
            let bw = 82.0 * s;
            let bh = 82.0 * s;
            let bx = card_x + 34.0 * s;
            let by = card_y + 38.0 * s;
            fill_round_rect(
                &mut sc.work_pm,
                bx,
                by,
                bw,
                bh,
                16.0 * s,
                rgba(
                    (c.col.red() * 255.0) as u8,
                    (c.col.green() * 255.0) as u8,
                    (c.col.blue() * 255.0) as u8,
                    a,
                ),
            );
            draw_text(
                &mut sc.work_pm,
                &mut sc.glyph_cache,
                cat,
                FontKind::Bold,
                44.0 * s,
                bx + bw * 0.5,
                by + 56.0 * s,
                c.badge,
                rgba(255, 255, 255, a),
                TextAlign::Center,
            );

            if c.is_new {
                let tag_w = 186.0 * s;
                let tag_h = 40.0 * s;
                let tx = card_x + card_w - tag_w - 28.0 * s;
                let ty = card_y + 34.0 * s;
                fill_round_rect(&mut sc.work_pm, tx, ty, tag_w, tag_h, 10.0 * s, rgba(245, 134, 52, 0.22 * a));
                stroke_round_rect(&mut sc.work_pm, tx, ty, tag_w, tag_h, 10.0 * s, 1.5 * s, rgba(245, 134, 52, 0.85 * a));
                draw_text(
                    &mut sc.work_pm,
                    &mut sc.glyph_cache,
                    cat,
                    FontKind::Mono,
                    22.0 * s,
                    tx + tag_w * 0.5,
                    ty + 28.0 * s,
                    "v0.9.9.12.6 NEW",
                    rgba(251, 191, 36, a),
                    TextAlign::Center,
                );
            }

            draw_text(
                &mut sc.work_pm,
                &mut sc.glyph_cache,
                cat,
                FontKind::Bold,
                40.0 * s,
                card_x + 34.0 * s,
                card_y + 186.0 * s,
                c.name,
                rgba(241, 245, 249, a),
                TextAlign::Left,
            );
            draw_text(
                &mut sc.work_pm,
                &mut sc.glyph_cache,
                cat,
                FontKind::Regular,
                28.0 * s,
                card_x + 34.0 * s,
                card_y + 238.0 * s,
                c.sub,
                rgba(148, 163, 184, a),
                TextAlign::Left,
            );
        }
    };

    draw_row(sc, &row1, 410.0 * s, 0.25);
    draw_row(sc, &row2, 745.0 * s, 0.85);

    // 下方「漢語／通用拼音」免切換雙軌混打即時示範卡
    let panel_p = ease_out_cubic((t - 1.8) / 0.8);
    let pa = alpha * panel_p;
    let px = 220.0 * s;
    let py = 1130.0 * s;
    let pw = 3400.0 * s;
    let ph = 690.0 * s;
    fill_round_rect(&mut sc.work_pm, px, py, pw, ph, 26.0 * s, rgba(16, 22, 32, 0.94 * pa));
    stroke_round_rect(&mut sc.work_pm, px, py, pw, ph, 26.0 * s, 2.5 * s, rgba(245, 134, 52, 0.45 * pa));

    draw_text(
        &mut sc.work_pm,
        &mut sc.glyph_cache,
        cat,
        FontKind::Bold,
        42.0 * s,
        px + 60.0 * s,
        py + 82.0 * s,
        "全新第十一模式示範：[拼] 漢語拼音 ＋ 通用拼音免切換混打",
        rgba(245, 134, 52, pa),
        TextAlign::Left,
    );
    draw_text(
        &mut sc.work_pm,
        &mut sc.glyph_cache,
        cat,
        FontKind::Regular,
        30.0 * s,
        px + 60.0 * s,
        py + 140.0 * s,
        "單一詞網格同時相容漢語與通用拼式（僅 si / ci 跨軌重疊交由構式與三元語境自動消歧，零 COM ABI 變動）",
        rgba(186, 198, 214, pa),
        TextAlign::Left,
    );

    // 動態示範拼音輸入座（每 2.4 秒輪播雙軌範例）
    let stage = ((t - 2.0).max(0.0) / 2.2) as usize % 3;
    let (composed, preedit, cands): (&str, &str, &[&str]) = match stage {
        0 => ("中文系統", "zhongwen + jhongwun", &["中文", "忠誠", "鐘聲"]),
        1 => ("喜歡探索", "sihuan (通用 ㄒㄧˇ) →", &["喜歡", "思念", "循環"]),
        _ => ("深入思考", "sikao (漢語 ㄙ) →", &["思考", "死守", "私下"]),
    };
    let blink = ((t * 2.5) as usize) % 2 == 0;
    draw_ruhi_input_desk(
        &mut sc.work_pm,
        &mut sc.glyph_cache,
        cat,
        &InputDeskSpec {
            x: px + 60.0 * s,
            y: py + 205.0 * s,
            w: 1920.0 * s,
            scale: s * 1.12,
            alpha: pa,
            badge: "拼",
            badge_color: rgba(245, 134, 52, pa),
            sub_label: "半 | 漢語／通用混打",
            composed,
            preedit,
            candidates: cands,
            selected_cand: 0,
            cursor_blink: blink,
        },
    );

    // 右側三組快捷切換熱鍵提示卡片
    let shortcuts = [
        ("Caps Lock", "最後兩種輸入模式一鍵對切（一主二輔）"),
        ("~ (波浪鍵)", "雙向暫切第二輔助輸入法／連按 ~~ 數字快打"),
        ("` (重音鍵)", "自訂詞庫頭碼與動態範本即時檢索展開"),
    ];
    for (idx, (k, desc)) in shortcuts.iter().enumerate() {
        let sx = px + 2260.0 * s;
        let sy = py + 205.0 * s + idx as f32 * 145.0 * s;
        let sw = 1070.0 * s;
        let sh = 120.0 * s;
        fill_round_rect(&mut sc.work_pm, sx, sy, sw, sh, 16.0 * s, rgba(26, 34, 48, 0.92 * pa));
        stroke_round_rect(&mut sc.work_pm, sx, sy, sw, sh, 16.0 * s, 1.8 * s, rgba(66, 82, 108, 0.85 * pa));
        fill_round_rect(&mut sc.work_pm, sx + 22.0 * s, sy + 26.0 * s, 210.0 * s, 68.0 * s, 12.0 * s, rgba(37, 99, 235, 0.25 * pa));
        draw_text(
            &mut sc.work_pm,
            &mut sc.glyph_cache,
            cat,
            FontKind::Mono,
            28.0 * s,
            sx + 127.0 * s,
            sy + 71.0 * s,
            k,
            rgba(96, 165, 250, pa),
            TextAlign::Center,
        );
        draw_text(
            &mut sc.work_pm,
            &mut sc.glyph_cache,
            cat,
            FontKind::Regular,
            28.0 * s,
            sx + 258.0 * s,
            sy + 71.0 * s,
            desc,
            rgba(226, 232, 240, pa),
            TextAlign::Left,
        );
    }
}

// ── 第三幕：計算語言學構式引擎 (15.0s – 24.5s) ──────────────────────────────────────────────

fn render_act3_constructions(
    sc: &mut RenderScratch,
    cat: &FontCatalog,
    s: f32,
    t: f32,
    _dur: f32,
    alpha: f32,
) {
    let cx = 1920.0 * s;
    let hdr_p = ease_out_cubic(t / 0.7);
    draw_text(
        &mut sc.work_pm,
        &mut sc.glyph_cache,
        cat,
        FontKind::Bold,
        74.0 * s,
        cx,
        245.0 * s,
        "形式語言學構式引擎 · 拒絕單字權重打地鼠",
        rgba(241, 245, 249, alpha * hdr_p),
        TextAlign::Center,
    );
    draw_text(
        &mut sc.work_pm,
        &mut sc.glyph_cache,
        cat,
        FontKind::Regular,
        34.0 * s,
        cx,
        318.0 * s,
        "結合九大句法拓撲構式與 256 位元詞素本體論（|score| ≤ 35.0），毫秒級確定性詞網格解碼",
        rgba(148, 163, 184, alpha * hdr_p),
        TextAlign::Center,
    );

    // 逐字展開實戰長句：「已完工，並換了新LOGO以對齊目前開發的其他APP。」
    let chars_full = [
        "已", "完", "工", "，", "並", "換", "了", "新", "L", "O", "G", "O", "以", "對", "齊", "目",
        "前", "開", "發", "的", "其", "他", "A", "P", "P", "。",
    ];
    let n_show = ((clamp01((t - 0.5) / 4.2) * chars_full.len() as f32).ceil() as usize)
        .min(chars_full.len());
    let composed_now: String = chars_full[..n_show].concat();
    let desk_p = ease_out_cubic((t - 0.25) / 0.65);
    let blink = ((t * 3.0) as usize) % 2 == 0;

    draw_ruhi_input_desk(
        &mut sc.work_pm,
        &mut sc.glyph_cache,
        cat,
        &InputDeskSpec {
            x: 340.0 * s,
            y: 390.0 * s,
            w: 3160.0 * s,
            scale: s * 1.15,
            alpha: alpha * desk_p,
            badge: "許",
            badge_color: rgba(5, 150, 105, alpha * desk_p),
            sub_label: "半 | 許氏雙拼 · 構式語意啟動",
            composed: &composed_now,
            preedit: if n_show < chars_full.len() { "˙ㄌㄜ / ㄉㄨㄟˋ..." } else { "" },
            candidates: &["並換了新", "以對齊", "目前開發"],
            selected_cand: 0,
            cursor_blink: blink,
        },
    );

    // 四個構式消歧亮點卡（隨時間依序亮起，雙行排版避免寬度溢位）
    let callouts = [
        (1.4, "並換了 ≠ 病患了", "「並＋換＋了(˙ㄌㄜ)」體標記分流", "同步護欄：病患需要／病患了解"),
        (2.4, "換了新 ≠ 換了心", "替換動詞於中英名詞斷詞選「新」", "同步護欄：變了心／傷了心／死了心"),
        (3.4, "以對齊 ≠ 已對其", "目的連詞 × 對齊論元（|score| ≤ 35）", "同步護欄：對其進行／已對齊完畢"),
        (4.4, "APP。≠ APP.", "英文縮寫後按 . 自動轉全形句號", "完整維持 1.5／v0.9／C++／UTF-8 半形"),
    ];
    let cw = 770.0 * s;
    let ch = 186.0 * s;
    let cgap = 40.0 * s;
    let cx0 = cx - (2.0 * cw + 1.5 * cgap);
    for (idx, (unlock_t, title, line1, line2)) in callouts.iter().enumerate() {
        let p = ease_out_cubic((t - unlock_t) / 0.65);
        let a = alpha * (0.25 + 0.75 * p);
        let x = cx0 + idx as f32 * (cw + cgap);
        let y = 655.0 * s;
        fill_round_rect(&mut sc.work_pm, x, y, cw, ch, 18.0 * s, rgba(20, 29, 41, 0.94 * a));
        stroke_round_rect(&mut sc.work_pm, x, y, cw, ch, 18.0 * s, 2.2 * s, rgba(52, 211, 153, (0.2 + 0.65 * p) * alpha));
        draw_text(
            &mut sc.work_pm,
            &mut sc.glyph_cache,
            cat,
            FontKind::Bold,
            34.0 * s,
            x + 28.0 * s,
            y + 54.0 * s,
            title,
            rgba(52, 211, 153, a),
            TextAlign::Left,
        );
        draw_text(
            &mut sc.work_pm,
            &mut sc.glyph_cache,
            cat,
            FontKind::Regular,
            24.0 * s,
            x + 28.0 * s,
            y + 106.0 * s,
            line1,
            rgba(210, 220, 234, a),
            TextAlign::Left,
        );
        draw_text(
            &mut sc.work_pm,
            &mut sc.glyph_cache,
            cat,
            FontKind::Regular,
            24.0 * s,
            x + 28.0 * s,
            y + 148.0 * s,
            line2,
            rgba(148, 163, 184, a),
            TextAlign::Left,
        );
    }

    // 下方 Viterbi 詞網格圖譜可視化卡片
    let dag_p = ease_out_cubic((t - 1.2) / 0.8);
    let da = alpha * dag_p;
    let gx = 240.0 * s;
    let gy = 920.0 * s;
    let gw = 3360.0 * s;
    let gh = 930.0 * s;
    fill_round_rect(&mut sc.work_pm, gx, gy, gw, gh, 26.0 * s, rgba(14, 20, 30, 0.94 * da));
    stroke_round_rect(&mut sc.work_pm, gx, gy, gw, gh, 26.0 * s, 2.2 * s, rgba(54, 72, 98, 0.8 * da));

    draw_text(
        &mut sc.work_pm,
        &mut sc.glyph_cache,
        cat,
        FontKind::Bold,
        38.0 * s,
        gx + 54.0 * s,
        gy + 72.0 * s,
        "Viterbi 動態規劃詞網格路徑消歧（確定性零單字打地鼠架構）",
        rgba(96, 165, 250, da),
        TextAlign::Left,
    );
    draw_text(
        &mut sc.work_pm,
        &mut sc.glyph_cache,
        cat,
        FontKind::Mono,
        28.0 * s,
        gx + gw - 54.0 * s,
        gy + 72.0 * s,
        "48 音節長句實測 25.6 ms (< 55 ms) · 44 筆衝突審計 0 碰撞",
        rgba(52, 211, 153, da),
        TextAlign::Right,
    );

    // 上排（贏家構式路徑）：並 → 換 → 了 → 新 → LOGO → 以 → 對齊 → 目前 → APP。
    // 下排（干擾同音節點）：病患(-32) / 心(-24) / 已(-24) / 對＋其(-22)
    let win_nodes = [
        (240.0, "並", "ㄅㄧㄥˋ"),
        (580.0, "換", "ㄏㄨㄢˋ"),
        (920.0, "了", "˙ㄌㄜ"),
        (1260.0, "新", "ㄒㄧㄣ"),
        (1640.0, "LOGO", "ASCII"),
        (2020.0, "以", "ㄧˇ"),
        (2380.0, "對齊", "ㄉㄨㄟˋ ㄑㄧˊ"),
        (2760.0, "目前", "ㄇㄨˋ ㄑㄧㄢˊ"),
        (3120.0, "APP。", "句末標點"),
    ];
    let lose_nodes = [
        (0usize, 410.0, "病患  -32.0"),
        (2usize, 1260.0, "心  -24.0"),
        (4usize, 2020.0, "已  -24.0"),
        (5usize, 2380.0, "對＋其  -22.0"),
    ];

    let beam = clamp01((t - 2.0) / 5.2);
    let win_y = gy + 315.0 * s;
    let lose_y = gy + 645.0 * s;

    // 先繪製干擾虛線路徑與節點
    for &(parent_idx, nx_v, lbl) in lose_nodes.iter() {
        let nx = gx + nx_v * s;
        let prev_nx = gx + win_nodes[parent_idx].0 * s;
        stroke_dashed_line(
            &mut sc.work_pm,
            prev_nx,
            win_y,
            nx,
            lose_y,
            3.0 * s,
            14.0 * s,
            12.0 * s,
            rgba(239, 68, 68, 0.40 * da),
        );
        let nw = 250.0 * s;
        let nh = 104.0 * s;
        fill_round_rect(
            &mut sc.work_pm,
            nx - nw * 0.5,
            lose_y - nh * 0.5,
            nw,
            nh,
            16.0 * s,
            rgba(45, 22, 26, 0.88 * da),
        );
        stroke_round_rect(
            &mut sc.work_pm,
            nx - nw * 0.5,
            lose_y - nh * 0.5,
            nw,
            nh,
            16.0 * s,
            2.2 * s,
            rgba(239, 68, 68, 0.65 * da),
        );
        draw_text(
            &mut sc.work_pm,
            &mut sc.glyph_cache,
            cat,
            FontKind::Bold,
            30.0 * s,
            nx,
            lose_y + 10.0 * s,
            lbl,
            rgba(252, 165, 165, da),
            TextAlign::Center,
        );
    }

    // 繪製獲勝連線與能量光束
    for i in 0..win_nodes.len() - 1 {
        let x0 = gx + win_nodes[i].0 * s;
        let x1 = gx + win_nodes[i + 1].0 * s;
        let seg_active = clamp01(beam * (win_nodes.len() - 1) as f32 - i as f32);
        stroke_line(
            &mut sc.work_pm,
            x0,
            win_y,
            x1,
            win_y,
            6.0 * s,
            rgba(52, 211, 153, (0.28 + 0.72 * seg_active) * da),
        );
    }

    for (i, &(nx_v, word, bpm)) in win_nodes.iter().enumerate() {
        let nx = gx + nx_v * s;
        let lit = clamp01(beam * win_nodes.len() as f32 - i as f32 + 0.5);
        let nw = if word.chars().count() >= 3 { 270.0 * s } else { 210.0 * s };
        let nh = 148.0 * s;
        fill_radial_glow(
            &mut sc.work_pm,
            nx,
            win_y,
            160.0 * s,
            rgba(52, 211, 153, 0.16 * lit * da),
            rgba(52, 211, 153, 0.0),
        );
        fill_round_rect(
            &mut sc.work_pm,
            nx - nw * 0.5,
            win_y - nh * 0.5,
            nw,
            nh,
            20.0 * s,
            rgba(17, 42, 36, 0.96 * da),
        );
        stroke_round_rect(
            &mut sc.work_pm,
            nx - nw * 0.5,
            win_y - nh * 0.5,
            nw,
            nh,
            20.0 * s,
            3.2 * s,
            rgba(52, 211, 153, (0.55 + 0.45 * lit) * da),
        );
        draw_text(
            &mut sc.work_pm,
            &mut sc.glyph_cache,
            cat,
            FontKind::Bold,
            44.0 * s,
            nx,
            win_y + 4.0 * s,
            word,
            rgba(236, 253, 245, da),
            TextAlign::Center,
        );
        draw_text(
            &mut sc.work_pm,
            &mut sc.glyph_cache,
            cat,
            FontKind::Mono,
            22.0 * s,
            nx,
            win_y + 46.0 * s,
            bpm,
            rgba(110, 231, 183, 0.90 * da),
            TextAlign::Center,
        );
    }

    draw_text(
        &mut sc.work_pm,
        &mut sc.glyph_cache,
        cat,
        FontKind::Regular,
        28.0 * s,
        gx + gw * 0.5,
        gy + gh - 46.0 * s,
        "注：構式張量依左右句法槽位對偶加分，嚴格受 |score| ≤ 35.0 上限與零迴歸品質閘門保護",
        rgba(148, 163, 184, da),
        TextAlign::Center,
    );
}

// ── 第四幕：龍龕形音輸入法 (24.5s – 33.5s) ──────────────────────────────────────────────────

fn render_act4_longkan(
    sc: &mut RenderScratch,
    cat: &FontCatalog,
    s: f32,
    t: f32,
    _dur: f32,
    alpha: f32,
) {
    let cx = 1920.0 * s;
    let hdr_p = ease_out_cubic(t / 0.7);
    draw_text(
        &mut sc.work_pm,
        &mut sc.glyph_cache,
        cat,
        FontKind::Bold,
        74.0 * s,
        cx,
        245.0 * s,
        "龍龕形音輸入法 · 免背字根的形音合流創新",
        rgba(241, 245, 249, alpha * hdr_p),
        TextAlign::Center,
    );
    draw_text(
        &mut sc.work_pm,
        &mut sc.glyph_cache,
        cat,
        FontKind::Regular,
        34.0 * s,
        cx,
        318.0 * s,
        "致敬公元 997 年行均法師《龍龕手鑑》，將視覺字母象形、部件讀音與輸入座事後融合合一",
        rgba(148, 163, 184, alpha * hdr_p),
        TextAlign::Center,
    );

    let cw = 1080.0 * s;
    let ch = 1220.0 * s;
    let gap = 70.0 * s;
    let x0 = cx - (cw * 1.5 + gap);
    let cy = 395.0 * s;

    // 卡片 1：軌跡 A — 視覺象形
    let p1 = ease_out_cubic((t - 0.2) / 0.7);
    let a1 = alpha * p1;
    fill_round_rect(&mut sc.work_pm, x0, cy, cw, ch, 26.0 * s, rgba(16, 24, 34, 0.94 * a1));
    stroke_round_rect(&mut sc.work_pm, x0, cy, cw, ch, 26.0 * s, 2.5 * s, rgba(13, 148, 136, 0.7 * a1));
    draw_text(&mut sc.work_pm, &mut sc.glyph_cache, cat, FontKind::Bold, 40.0 * s, x0 + 50.0 * s, cy + 84.0 * s, "軌跡 A · 英文字母視覺象形", rgba(45, 212, 191, a1), TextAlign::Left);
    draw_text(&mut sc.work_pm, &mut sc.glyph_cache, cat, FontKind::Regular, 28.0 * s, x0 + 50.0 * s, cy + 138.0 * s, "完全不會念中文也能看外型直打漢字", rgba(148, 163, 184, a1), TextAlign::Left);

    let shape_examples = [
        ("O (口) + I (丨)", "oi", "中"),
        ("B (日) + D (月)", "bd", "明"),
        ("T (十) + O (口)", "to", "古"),
        ("C (匚) + OOO", "cooo", "區"),
    ];
    for (idx, (eq, code, res)) in shape_examples.iter().enumerate() {
        let ep = ease_out_cubic((t - (0.6 + idx as f32 * 0.25)) / 0.55);
        let ry = cy + 215.0 * s + idx as f32 * 235.0 * s;
        fill_round_rect(&mut sc.work_pm, x0 + 44.0 * s, ry, cw - 88.0 * s, 195.0 * s, 18.0 * s, rgba(24, 34, 48, 0.92 * a1 * ep));
        draw_text(&mut sc.work_pm, &mut sc.glyph_cache, cat, FontKind::Bold, 34.0 * s, x0 + 78.0 * s, ry + 78.0 * s, eq, rgba(226, 232, 240, a1 * ep), TextAlign::Left);
        draw_text(&mut sc.work_pm, &mut sc.glyph_cache, cat, FontKind::Mono, 28.0 * s, x0 + 78.0 * s, ry + 142.0 * s, &format!("鍵碼：{}  →", code), rgba(251, 191, 36, a1 * ep), TextAlign::Left);
        draw_text(&mut sc.work_pm, &mut sc.glyph_cache, cat, FontKind::Bold, 110.0 * s, x0 + cw - 150.0 * s, ry + 134.0 * s, res, rgba(52, 211, 153, a1 * ep), TextAlign::Center);
    }

    // 卡片 2：軌跡 B — 有邊讀邊、沒邊念中間
    let x1 = x0 + cw + gap;
    let p2 = ease_out_cubic((t - 0.5) / 0.7);
    let a2 = alpha * p2;
    fill_round_rect(&mut sc.work_pm, x1, cy, cw, ch, 26.0 * s, rgba(16, 24, 34, 0.94 * a2));
    stroke_round_rect(&mut sc.work_pm, x1, cy, cw, ch, 26.0 * s, 2.5 * s, rgba(52, 211, 153, 0.7 * a2));
    draw_text(&mut sc.work_pm, &mut sc.glyph_cache, cat, FontKind::Bold, 40.0 * s, x1 + 50.0 * s, cy + 84.0 * s, "軌跡 B · 有邊讀邊部件讀音", rgba(52, 211, 153, a2), TextAlign::Left);
    draw_text(&mut sc.work_pm, &mut sc.glyph_cache, cat, FontKind::Regular, 28.0 * s, x1 + 50.0 * s, cy + 138.0 * s, "並聯許氏雙拼、漢語拼音與台羅入聲", rgba(148, 163, 184, a2), TextAlign::Left);

    let sound_examples = [
        ("金 + 甫", "jnfx / jinfu", "鋪"),
        ("合 + 龍", "hgln / helong", "龕"),
        ("手 + 目", "comx / shoumu", "看"),
        ("言 + 身 + 寸", "emcnam / yanshencun", "謝"),
    ];
    for (idx, (eq, code, res)) in sound_examples.iter().enumerate() {
        let ep = ease_out_cubic((t - (1.0 + idx as f32 * 0.25)) / 0.55);
        let ry = cy + 215.0 * s + idx as f32 * 235.0 * s;
        fill_round_rect(&mut sc.work_pm, x1 + 44.0 * s, ry, cw - 88.0 * s, 195.0 * s, 18.0 * s, rgba(24, 34, 48, 0.92 * a2 * ep));
        draw_text(&mut sc.work_pm, &mut sc.glyph_cache, cat, FontKind::Bold, 34.0 * s, x1 + 78.0 * s, ry + 78.0 * s, eq, rgba(226, 232, 240, a2 * ep), TextAlign::Left);
        draw_text(&mut sc.work_pm, &mut sc.glyph_cache, cat, FontKind::Mono, 24.0 * s, x1 + 78.0 * s, ry + 142.0 * s, code, rgba(96, 165, 250, a2 * ep), TextAlign::Left);
        draw_text(&mut sc.work_pm, &mut sc.glyph_cache, cat, FontKind::Bold, 110.0 * s, x1 + cw - 150.0 * s, ry + 134.0 * s, res, rgba(52, 211, 153, a2 * ep), TextAlign::Center);
    }

    // 卡片 3：軌跡 C & D — 結構代數 × 事後部件融合
    let x2 = x1 + cw + gap;
    let p3 = ease_out_cubic((t - 0.8) / 0.7);
    let a3 = alpha * p3;
    fill_round_rect(&mut sc.work_pm, x2, cy, cw, ch, 26.0 * s, rgba(16, 24, 34, 0.94 * a3));
    stroke_round_rect(&mut sc.work_pm, x2, cy, cw, ch, 26.0 * s, 2.5 * s, rgba(245, 134, 52, 0.7 * a3));
    draw_text(&mut sc.work_pm, &mut sc.glyph_cache, cat, FontKind::Bold, 40.0 * s, x2 + 50.0 * s, cy + 84.0 * s, "軌跡 C/D · 結構代數與事後融合", rgba(245, 134, 52, a3), TextAlign::Left);
    draw_text(&mut sc.work_pm, &mut sc.glyph_cache, cat, FontKind::Regular, 28.0 * s, x2 + 50.0 * s, cy + 138.0 * s, "疊字倍乘與 Shift+← ＋ Tab 即時熔煉", rgba(148, 163, 184, a3), TextAlign::Left);

    let mul_examples = [("木 × 3 (mu3)", "森"), ("口 × 3 (ko3 / ooo)", "品")];
    for (idx, (eq, res)) in mul_examples.iter().enumerate() {
        let ep = ease_out_cubic((t - (1.4 + idx as f32 * 0.25)) / 0.55);
        let ry = cy + 215.0 * s + idx as f32 * 215.0 * s;
        fill_round_rect(&mut sc.work_pm, x2 + 44.0 * s, ry, cw - 88.0 * s, 178.0 * s, 18.0 * s, rgba(24, 34, 48, 0.92 * a3 * ep));
        draw_text(&mut sc.work_pm, &mut sc.glyph_cache, cat, FontKind::Bold, 34.0 * s, x2 + 78.0 * s, ry + 102.0 * s, eq, rgba(226, 232, 240, a3 * ep), TextAlign::Left);
        draw_text(&mut sc.work_pm, &mut sc.glyph_cache, cat, FontKind::Bold, 102.0 * s, x2 + cw - 150.0 * s, ry + 124.0 * s, res, rgba(52, 211, 153, a3 * ep), TextAlign::Center);
    }

    // 事後熔煉動態盒：t 進行中「口天」➔「吳」、「合龍」➔「龕」
    let fuse_phase = ease_in_out_cubic((t - 4.2) / 1.4);
    let fy = cy + 665.0 * s;
    fill_round_rect(&mut sc.work_pm, x2 + 44.0 * s, fy, cw - 88.0 * s, 495.0 * s, 20.0 * s, rgba(32, 26, 22, 0.94 * a3));
    stroke_round_rect(&mut sc.work_pm, x2 + 44.0 * s, fy, cw - 88.0 * s, 495.0 * s, 20.0 * s, 2.4 * s, rgba(245, 134, 52, 0.75 * a3));
    draw_text(&mut sc.work_pm, &mut sc.glyph_cache, cat, FontKind::Bold, 32.0 * s, x2 + 78.0 * s, fy + 64.0 * s, "事後部件融合示範 (免切換模式)", rgba(251, 191, 36, a3), TextAlign::Left);
    draw_text(&mut sc.work_pm, &mut sc.glyph_cache, cat, FontKind::Mono, 26.0 * s, x2 + 78.0 * s, fy + 116.0 * s, "已拆打部件 → 按 Shift+← ＋ Tab", rgba(186, 198, 214, a3), TextAlign::Left);
    let mid_x = x2 + cw * 0.5;
    let before_a = (1.0 - smoothstep(0.35, 0.65, fuse_phase)) * a3;
    let after_a = smoothstep(0.45, 0.85, fuse_phase) * a3;
    if before_a > 0.01 {
        draw_text(&mut sc.work_pm, &mut sc.glyph_cache, cat, FontKind::Bold, 118.0 * s, mid_x, fy + 335.0 * s, "口  天", rgba(96, 165, 250, before_a), TextAlign::Center);
    }
    if after_a > 0.01 {
        fill_radial_glow(&mut sc.work_pm, mid_x, fy + 295.0 * s, 190.0 * s, rgba(52, 211, 153, 0.25 * after_a), rgba(52, 211, 153, 0.0));
        draw_text(&mut sc.work_pm, &mut sc.glyph_cache, cat, FontKind::Bold, 156.0 * s, mid_x, fy + 350.0 * s, "吳", rgba(52, 211, 153, after_a), TextAlign::Center);
    }
    draw_text(&mut sc.work_pm, &mut sc.glyph_cache, cat, FontKind::Regular, 26.0 * s, mid_x, fy + 448.0 * s, "合 ＋ 龍 ➔ 龕  |  日 ＋ 月 ➔ 明", rgba(148, 163, 184, a3), TextAlign::Center);

    // 底部實測規模條
    let bar_y = 1715.0 * s;
    fill_round_rect(&mut sc.work_pm, x0, bar_y, 3380.0 * s, 108.0 * s, 20.0 * s, rgba(16, 24, 34, 0.90 * alpha));
    stroke_round_rect(&mut sc.work_pm, x0, bar_y, 3380.0 * s, 108.0 * s, 20.0 * s, 1.8 * s, rgba(54, 72, 98, 0.75 * alpha));
    draw_text(
        &mut sc.work_pm,
        &mut sc.glyph_cache,
        cat,
        FontKind::Mono,
        32.0 * s,
        cx,
        bar_y + 66.0 * s,
        "356,536 筆碼表 · 187,997 組不重複編碼 · RLKB0001 mmap 載入 0.14 ms · Zenodo DOI 10.5281/zenodo.23751480",
        rgba(110, 231, 183, alpha),
        TextAlign::Center,
    );
}

// ── 第五幕：雙向神經重排與實證評測基準 (33.5s – 41.5s) ──────────────────────────────────────

fn render_act5_benchmark(
    sc: &mut RenderScratch,
    cat: &FontCatalog,
    s: f32,
    t: f32,
    _dur: f32,
    alpha: f32,
) {
    let cx = 1920.0 * s;
    let hdr_p = ease_out_cubic(t / 0.7);
    draw_text(
        &mut sc.work_pm,
        &mut sc.glyph_cache,
        cat,
        FontKind::Bold,
        74.0 * s,
        cx,
        245.0 * s,
        "純 CPU 雙向神經重排與實證評測基準",
        rgba(241, 245, 249, alpha * hdr_p),
        TextAlign::Center,
    );
    draw_text(
        &mut sc.work_pm,
        &mut sc.glyph_cache,
        cat,
        FontKind::Regular,
        34.0 * s,
        cx,
        318.0 * s,
        "選配離線 C6-L2R-32k + C6-R2L-32k INT8 雙向字元重排器（λ = 4.5），無須獨立顯示卡",
        rgba(148, 163, 184, alpha * hdr_p),
        TextAlign::Center,
    );

    // 左欄：CER 長條對照卡
    let lx = 220.0 * s;
    let ly = 405.0 * s;
    let lw = 1880.0 * s;
    let lh = 1360.0 * s;
    fill_round_rect(&mut sc.work_pm, lx, ly, lw, lh, 28.0 * s, rgba(16, 24, 34, 0.94 * alpha));
    stroke_round_rect(&mut sc.work_pm, lx, ly, lw, lh, 28.0 * s, 2.4 * s, rgba(54, 72, 98, 0.85 * alpha));
    draw_text(&mut sc.work_pm, &mut sc.glyph_cache, cat, FontKind::Bold, 40.0 * s, lx + 64.0 * s, ly + 88.0 * s, "各評測集字元錯誤率 (CER) 實測對照 — 越低越精準", rgba(96, 165, 250, alpha), TextAlign::Left);

    struct BarRow {
        label: &'static str,
        val: f32,
        text_val: &'static str,
        col: Color,
    }
    let rows = [
        BarRow { label: "dev.tsv (3,640 句) · 離線構式＋詞三元", val: 3.09, text_val: "3.09% (1,387 錯 · 整句 76.46%)", col: rgba(96, 165, 250, 0.85) },
        BarRow { label: "dev.tsv (3,640 句) · 雙向神經 C6 (λ=4.5)", val: 1.81, text_val: "1.81% (814 錯 · 整句 85.58% · -41.31%)", col: rgba(52, 211, 153, 1.0) },
        BarRow { label: "test.tsv (1,560 句盲測) · 離線基準", val: 4.30, text_val: "4.30% (819 錯 · 整句 68.53%)", col: rgba(148, 163, 184, 0.78) },
        BarRow { label: "test.tsv (1,560 句盲測) · 雙向神經 C6", val: 2.58, text_val: "2.58% (492 錯 · 整句 79.42% · -39.93%)", col: rgba(52, 211, 153, 1.0) },
        BarRow { label: "typing_tw.tsv (4,256 句外部盲測) · 離線基準", val: 9.01, text_val: "9.01% (4,406 錯 · 整句 45.47%)", col: rgba(148, 163, 184, 0.72) },
        BarRow { label: "typing_tw.tsv (4,256 句外部盲測) · 雙向神經 C6", val: 6.10, text_val: "6.10% (2,982 錯 · 整句 58.06% · -32.32%)", col: rgba(245, 134, 52, 0.96) },
    ];
    let max_bar_w = 1040.0 * s;
    for (idx, r) in rows.iter().enumerate() {
        let bp = ease_out_cubic((t - (0.4 + idx as f32 * 0.20)) / 0.85);
        let ry = ly + 175.0 * s + idx as f32 * 188.0 * s;
        draw_text(&mut sc.work_pm, &mut sc.glyph_cache, cat, FontKind::Bold, 28.0 * s, lx + 64.0 * s, ry, r.label, rgba(226, 232, 240, alpha), TextAlign::Left);
        // 底軌
        let bar_y = ry + 26.0 * s;
        let bar_h = 46.0 * s;
        fill_round_rect(&mut sc.work_pm, lx + 64.0 * s, bar_y, max_bar_w, bar_h, 12.0 * s, rgba(26, 34, 48, 0.90 * alpha));
        let fill_w = ((r.val / 10.0) * max_bar_w * bp).max(18.0 * s);
        fill_round_rect(
            &mut sc.work_pm,
            lx + 64.0 * s,
            bar_y,
            fill_w,
            bar_h,
            12.0 * s,
            rgba(
                (r.col.red() * 255.0) as u8,
                (r.col.green() * 255.0) as u8,
                (r.col.blue() * 255.0) as u8,
                alpha * bp,
            ),
        );
        draw_text(
            &mut sc.work_pm,
            &mut sc.glyph_cache,
            cat,
            FontKind::Mono,
            26.0 * s,
            lx + 64.0 * s + max_bar_w + 26.0 * s,
            bar_y + 32.0 * s,
            r.text_val,
            rgba(236, 243, 250, alpha * bp),
            TextAlign::Left,
        );
    }

    // 右欄：4 張端側推論與隱私保障指標卡
    let rx = lx + lw + 60.0 * s;
    let rw = 1460.0 * s;
    let metrics = [
        ("12.55 ms / 31.27 ms", "8 執行緒 INT8 雙向推論實測延遲 (p50 / p95)", "Prefix-KV-Cache 1.26x 加速 · 數學零漂移 (0.00e0)", rgba(52, 211, 153, 1.0)),
        ("35 ms 硬逾時回退機制", "高負載時自動安全退回純構式解碼路徑", "Windows Named Pipe / Unix Socket 非同步逾時隔離", rgba(96, 165, 250, 1.0)),
        ("28.78 MB RLXC0001 mmap", "228,143 筆核心詞條唯讀記憶體映射索引", "大幅降低行程 Dirty RAM 與冷啟動載入時間", rgba(245, 134, 52, 1.0)),
        ("100% 本機推論 · Zero-PII", "所有組字計算皆於本機完成，擊鍵永不離機", "435 項全倉測試與零迴歸品質閘門嚴格把關", rgba(167, 139, 250, 1.0)),
    ];
    for (idx, (big, title, sub, col)) in metrics.iter().enumerate() {
        let mp = ease_out_cubic((t - (0.6 + idx as f32 * 0.25)) / 0.7);
        let a = alpha * mp;
        let my = ly + idx as f32 * 350.0 * s;
        let mh = 310.0 * s;
        fill_round_rect(&mut sc.work_pm, rx, my, rw, mh, 24.0 * s, rgba(16, 24, 34, 0.94 * a));
        stroke_round_rect(
            &mut sc.work_pm,
            rx,
            my,
            rw,
            mh,
            24.0 * s,
            2.4 * s,
            rgba(
                (col.red() * 255.0) as u8,
                (col.green() * 255.0) as u8,
                (col.blue() * 255.0) as u8,
                0.65 * a,
            ),
        );
        draw_text(&mut sc.work_pm, &mut sc.glyph_cache, cat, FontKind::Bold, 60.0 * s, rx + 52.0 * s, my + 104.0 * s, big, rgba((col.red() * 255.0) as u8, (col.green() * 255.0) as u8, (col.blue() * 255.0) as u8, a), TextAlign::Left);
        draw_text(&mut sc.work_pm, &mut sc.glyph_cache, cat, FontKind::Bold, 32.0 * s, rx + 52.0 * s, my + 178.0 * s, title, rgba(241, 245, 249, a), TextAlign::Left);
        draw_text(&mut sc.work_pm, &mut sc.glyph_cache, cat, FontKind::Regular, 26.0 * s, rx + 52.0 * s, my + 242.0 * s, sub, rgba(148, 163, 184, a), TextAlign::Left);
    }
}

// ── 第六幕：跨平台開源生態與品牌落款 (41.5s – 48.0s) ──────────────────────────────────────

fn render_act6_ecosystem(
    sc: &mut RenderScratch,
    cat: &FontCatalog,
    s: f32,
    t: f32,
    _dur: f32,
    alpha: f32,
) {
    let cx = 1920.0 * s;
    let hdr_p = ease_out_cubic(t / 0.65);
    draw_text(
        &mut sc.work_pm,
        &mut sc.glyph_cache,
        cat,
        FontKind::Bold,
        70.0 * s,
        cx,
        245.0 * s,
        "純 Rust 跨平台輸入核心 · 開源共創永續演化",
        rgba(241, 245, 249, alpha * hdr_p),
        TextAlign::Center,
    );

    let platforms = [
        ("Windows 10 / 11", "原生 TSF COM 伺服器 · 深淺色一體化介面", "v0.9.9.12.6 正式釋出 (.exe / .zip)", rgba(52, 211, 153, 1.0)),
        ("Android", "JNI 原生引擎 · 軟硬雙鍵盤組態與摺疊機適配", "內建 7 合 1 查碼與九宮格工具盤", rgba(96, 165, 250, 1.0)),
        ("macOS 12+", "InputMethodKit ＋ SwiftUI 偏好設定視窗", "支援 Apple Silicon + Intel Universal", rgba(245, 134, 52, 1.0)),
        ("Linux", "Fcitx5 原生模組 ＋ Unix Socket 神經側車", "備妥 Arch PKGBUILD / Debian 封裝", rgba(167, 139, 250, 1.0)),
    ];
    let pw = 795.0 * s;
    let ph = 290.0 * s;
    let pgap = 46.0 * s;
    let px0 = cx - (2.0 * pw + 1.5 * pgap);
    let py = 335.0 * s;
    for (i, (os, l1, l2, col)) in platforms.iter().enumerate() {
        let pp = ease_out_cubic((t - (0.15 + i as f32 * 0.14)) / 0.60);
        let a = alpha * pp;
        let x = px0 + i as f32 * (pw + pgap);
        fill_round_rect(&mut sc.work_pm, x, py, pw, ph, 22.0 * s, rgba(16, 24, 34, 0.94 * a));
        stroke_round_rect(
            &mut sc.work_pm,
            x,
            py,
            pw,
            ph,
            22.0 * s,
            2.2 * s,
            rgba(
                (col.red() * 255.0) as u8,
                (col.green() * 255.0) as u8,
                (col.blue() * 255.0) as u8,
                0.65 * a,
            ),
        );
        draw_text(&mut sc.work_pm, &mut sc.glyph_cache, cat, FontKind::Bold, 40.0 * s, x + 38.0 * s, py + 76.0 * s, os, rgba((col.red() * 255.0) as u8, (col.green() * 255.0) as u8, (col.blue() * 255.0) as u8, a), TextAlign::Left);
        draw_text(&mut sc.work_pm, &mut sc.glyph_cache, cat, FontKind::Regular, 26.0 * s, x + 38.0 * s, py + 150.0 * s, l1, rgba(226, 232, 240, a), TextAlign::Left);
        draw_text(&mut sc.work_pm, &mut sc.glyph_cache, cat, FontKind::Mono, 24.0 * s, x + 38.0 * s, py + 220.0 * s, l2, rgba(148, 163, 184, a), TextAlign::Left);
    }

    // 中央新版 LOGO + 專案標題 + GitHub 連結
    let logo_p = ease_out_cubic((t - 0.6) / 0.8);
    let logo_cy = 965.0 * s;
    let logo_path = sc.ruhi_logo_path.clone();
    draw_ruhi_logo(&mut sc.work_pm, &logo_path, cx, logo_cy, 245.0 * s * (0.85 + 0.15 * logo_p), alpha * logo_p);

    draw_text(
        &mut sc.work_pm,
        &mut sc.glyph_cache,
        cat,
        FontKind::Bold,
        74.0 * s,
        cx,
        1225.0 * s,
        "RuhI 如喜通用智慧型輸入法  v0.9.9.12.6",
        rgba(241, 245, 249, alpha * logo_p),
        TextAlign::Center,
    );
    draw_text(
        &mut sc.work_pm,
        &mut sc.glyph_cache,
        cat,
        FontKind::Mono,
        36.0 * s,
        cx,
        1312.0 * s,
        "https://github.com/Yuktesha/ruhi   ·   Apache-2.0 Open Source",
        rgba(52, 211, 153, alpha * logo_p),
        TextAlign::Center,
    );
    draw_text(
        &mut sc.work_pm,
        &mut sc.glyph_cache,
        cat,
        FontKind::Bold,
        38.0 * s,
        cx,
        1420.0 * s,
        "如雲行水流自在歡喜 · 立即下載體驗零 AI 延遲與免切換多輸入協作",
        rgba(203, 213, 225, alpha * logo_p),
        TextAlign::Center,
    );

    // 底部 Studio 品牌標誌（自 studio_logo_640x100.rle3 雙主題合成）
    let st_p = ease_out_cubic((t - 1.1) / 0.8);
    let st_y = 1660.0 * s;
    stroke_line(
        &mut sc.work_pm,
        1120.0 * s,
        1520.0 * s,
        2720.0 * s,
        1520.0 * s,
        2.0 * s,
        rgba(58, 70, 90, 0.7 * alpha * st_p),
    );
    if let Some(studio_pm) = sc.studio_logo_pm.take() {
        draw_studio_logo(&mut sc.work_pm, &studio_pm, cx, st_y, 92.0 * s, alpha * st_p);
        sc.studio_logo_pm = Some(studio_pm);
    }
    draw_text(
        &mut sc.work_pm,
        &mut sc.glyph_cache,
        cat,
        FontKind::Regular,
        28.0 * s,
        cx,
        1778.0 * s,
        "出品團隊：A Solid GUI Studio (Yuktesha Zer)",
        rgba(148, 163, 184, alpha * st_p),
        TextAlign::Center,
    );
}

/// 算繪 16:9 YouTube 高對比專屬影片封面至 `scratch.work_pm`（完全純 CPU 向量光柵化）
pub fn render_youtube_thumbnail_into(cat: &FontCatalog, sc: &mut RenderScratch) {
    sc.work_pm.data_mut().copy_from_slice(sc.bg_pm.data());
    let s = sc.width as f32 / VIRT_W;

    // 1. 工作室雙色背景光暈（右下主視覺安全區外圍）
    fill_radial_glow(
        &mut sc.work_pm,
        2880.0 * s,
        740.0 * s,
        1350.0 * s,
        rgba(245, 134, 52, 0.30),
        rgba(245, 134, 52, 0.0),
    );
    fill_radial_glow(
        &mut sc.work_pm,
        920.0 * s,
        1840.0 * s,
        1180.0 * s,
        rgba(52, 211, 153, 0.14),
        rgba(52, 211, 153, 0.0),
    );

    // 頂部品牌識別色帶
    fill_round_rect(
        &mut sc.work_pm,
        0.0,
        0.0,
        VIRT_W * s * 0.62,
        14.0 * s,
        0.0,
        rgba(245, 134, 52, 1.0),
    );
    fill_round_rect(
        &mut sc.work_pm,
        VIRT_W * s * 0.62,
        0.0,
        VIRT_W * s * 0.38,
        14.0 * s,
        0.0,
        rgba(52, 211, 153, 0.92),
    );

    // 2. 左側主標題與賣點資訊欄 (x = 200..1980)
    // 頂部版本膠囊標籤
    fill_round_rect(
        &mut sc.work_pm,
        200.0 * s,
        196.0 * s,
        1140.0 * s,
        88.0 * s,
        44.0 * s,
        rgba(26, 26, 36, 0.92),
    );
    stroke_round_rect(
        &mut sc.work_pm,
        200.0 * s,
        196.0 * s,
        1140.0 * s,
        88.0 * s,
        44.0 * s,
        3.5 * s,
        rgba(245, 134, 52, 0.92),
    );
    draw_text(
        &mut sc.work_pm,
        &mut sc.glyph_cache,
        cat,
        FontKind::Bold,
        40.0 * s,
        770.0 * s,
        255.0 * s,
        "v0.9.9.12.6  •  100% 純 Rust  •  開源免費",
        rgba(251, 191, 36, 1.0),
        TextAlign::Center,
    );

    // 超大高辨識主標「如喜輸入法」（含柔化陰影增強手機縮圖閱讀性）
    draw_text(
        &mut sc.work_pm,
        &mut sc.glyph_cache,
        cat,
        FontKind::Bold,
        280.0 * s,
        208.0 * s,
        594.0 * s,
        "如喜輸入法",
        rgba(0, 0, 0, 0.55),
        TextAlign::Left,
    );
    draw_text(
        &mut sc.work_pm,
        &mut sc.glyph_cache,
        cat,
        FontKind::Bold,
        280.0 * s,
        200.0 * s,
        584.0 * s,
        "如喜輸入法",
        rgba(255, 255, 255, 1.0),
        TextAlign::Left,
    );

    // 雙色副標題：「RuhI」橘色 + 「通用智慧型輸入法」淺銀白
    let brand_en = "RuhI";
    draw_text(
        &mut sc.work_pm,
        &mut sc.glyph_cache,
        cat,
        FontKind::Bold,
        134.0 * s,
        200.0 * s,
        782.0 * s,
        brand_en,
        rgba(245, 134, 52, 1.0),
        TextAlign::Left,
    );
    let brand_en_w = measure_text(&mut sc.glyph_cache, cat, FontKind::Bold, 134.0 * s, brand_en);
    draw_text(
        &mut sc.work_pm,
        &mut sc.glyph_cache,
        cat,
        FontKind::Bold,
        100.0 * s,
        200.0 * s + brand_en_w + 26.0 * s,
        780.0 * s,
        "通用智慧型輸入法",
        rgba(226, 232, 240, 0.98),
        TextAlign::Left,
    );

    // 核心一句話賣點
    fill_round_rect(
        &mut sc.work_pm,
        200.0 * s,
        948.0 * s,
        14.0 * s,
        102.0 * s,
        7.0 * s,
        rgba(245, 134, 52, 1.0),
    );
    draw_text(
        &mut sc.work_pm,
        &mut sc.glyph_cache,
        cat,
        FontKind::Bold,
        82.0 * s,
        242.0 * s,
        1028.0 * s,
        "十一種輸入模式 × 離線 AI 選字",
        rgba(52, 211, 153, 1.0),
        TextAlign::Left,
    );

    // 三張暗色毛玻璃賣點卡片 (x = 200..1980)
    let draw_card_frame = |pm: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, accent: Color| {
        fill_round_rect(pm, x - 3.0 * s, y + 6.0 * s, w + 6.0 * s, h + 6.0 * s, 24.0 * s, rgba(0, 0, 0, 0.42));
        fill_round_rect(pm, x, y, w, h, 22.0 * s, rgba(26, 28, 38, 0.94));
        stroke_round_rect(pm, x, y, w, h, 22.0 * s, 2.5 * s, rgba(72, 78, 98, 0.72));
        fill_round_rect(pm, x + 16.0 * s, y + 24.0 * s, 10.0 * s, h - 48.0 * s, 5.0 * s, accent);
    };

    // 卡片 1：漢語／通用拼音 混打
    draw_card_frame(&mut sc.work_pm, 200.0 * s, 1185.0 * s, 960.0 * s, 174.0 * s, rgba(245, 134, 52, 1.0));
    draw_text(
        &mut sc.work_pm,
        &mut sc.glyph_cache,
        cat,
        FontKind::Bold,
        52.0 * s,
        250.0 * s,
        1264.0 * s,
        "漢語／通用拼音 混打",
        rgba(255, 255, 255, 1.0),
        TextAlign::Left,
    );
    draw_text(
        &mut sc.work_pm,
        &mut sc.glyph_cache,
        cat,
        FontKind::Regular,
        34.0 * s,
        250.0 * s,
        1326.0 * s,
        "新增第 11 模式・免切換雙軌相容",
        rgba(203, 213, 225, 1.0),
        TextAlign::Left,
    );

    // 卡片 2：龍龕形音 × 構式
    draw_card_frame(&mut sc.work_pm, 1200.0 * s, 1185.0 * s, 780.0 * s, 174.0 * s, rgba(52, 211, 153, 1.0));
    draw_text(
        &mut sc.work_pm,
        &mut sc.glyph_cache,
        cat,
        FontKind::Bold,
        52.0 * s,
        1250.0 * s,
        1264.0 * s,
        "龍龕形音 × 構式",
        rgba(255, 255, 255, 1.0),
        TextAlign::Left,
    );
    draw_text(
        &mut sc.work_pm,
        &mut sc.glyph_cache,
        cat,
        FontKind::Regular,
        34.0 * s,
        1250.0 * s,
        1326.0 * s,
        "免背字根・拒絕打地鼠",
        rgba(203, 213, 225, 1.0),
        TextAlign::Left,
    );

    // 卡片 3：CER 1.81% + 純 CPU 雙向神經重排
    draw_card_frame(&mut sc.work_pm, 200.0 * s, 1398.0 * s, 1780.0 * s, 174.0 * s, rgba(129, 140, 248, 1.0));
    let cer_text = "CER 1.81%";
    draw_text(
        &mut sc.work_pm,
        &mut sc.glyph_cache,
        cat,
        FontKind::Bold,
        78.0 * s,
        252.0 * s,
        1512.0 * s,
        cer_text,
        rgba(251, 191, 36, 1.0),
        TextAlign::Left,
    );
    let cer_w = measure_text(&mut sc.glyph_cache, cat, FontKind::Bold, 78.0 * s, cer_text);
    let copy_x = (252.0 * s + cer_w + 54.0 * s).max(740.0 * s);
    stroke_line(
        &mut sc.work_pm,
        copy_x - 28.0 * s,
        1428.0 * s,
        copy_x - 28.0 * s,
        1542.0 * s,
        2.5 * s,
        rgba(78, 86, 110, 0.75),
    );
    draw_text(
        &mut sc.work_pm,
        &mut sc.glyph_cache,
        cat,
        FontKind::Bold,
        48.0 * s,
        copy_x,
        1472.0 * s,
        "純 CPU 雙向神經重排引擎",
        rgba(255, 255, 255, 1.0),
        TextAlign::Left,
    );
    draw_text(
        &mut sc.work_pm,
        &mut sc.glyph_cache,
        cat,
        FontKind::Regular,
        34.0 * s,
        copy_x,
        1534.0 * s,
        "無須獨立顯卡  •  所有擊鍵永不離機",
        rgba(203, 213, 225, 1.0),
        TextAlign::Left,
    );

    // 左下工作室標誌與釋出狀態（遠離右下角 YouTube 時長角標）
    if let Some(studio_pm) = sc.studio_logo_pm.take() {
        draw_studio_logo(&mut sc.work_pm, &studio_pm, 468.0 * s, 1876.0 * s, 84.0 * s, 0.96);
        sc.studio_logo_pm = Some(studio_pm);
    }
    draw_text(
        &mut sc.work_pm,
        &mut sc.glyph_cache,
        cat,
        FontKind::Regular,
        38.0 * s,
        782.0 * s,
        1890.0 * s,
        "Windows 正式版已釋出  •  Apache-2.0 開源",
        rgba(148, 163, 184, 0.96),
        TextAlign::Left,
    );

    // 3. 右側主視覺欄 (x = 2120..3640，右下 y > 1620 刻意留白避開 YT 時長角標)
    let hero_cx = 2880.0 * s;
    let hero_cy = 655.0 * s;
    fill_circle(&mut sc.work_pm, hero_cx, hero_cy, 392.0 * s, rgba(24, 24, 34, 0.72));
    stroke_circle(&mut sc.work_pm, hero_cx, hero_cy, 412.0 * s, 3.0 * s, rgba(245, 134, 52, 0.42));
    if let Some(orbit_path) = tiny_skia::PathBuilder::from_circle(hero_cx, hero_cy, 474.0 * s) {
        let mut paint = tiny_skia::Paint::default();
        paint.set_color(rgba(52, 211, 153, 0.34));
        paint.anti_alias = true;
        let stroke = tiny_skia::Stroke {
            width: 3.0 * s,
            line_cap: tiny_skia::LineCap::Round,
            dash: tiny_skia::StrokeDash::new(vec![24.0 * s, 18.0 * s], 0.0),
            ..tiny_skia::Stroke::default()
        };
        sc.work_pm.stroke_path(&orbit_path, &paint, &stroke, tiny_skia::Transform::identity(), None);
    }
    let logo_path = sc.ruhi_logo_path.clone();
    draw_ruhi_logo(&mut sc.work_pm, &logo_path, hero_cx, hero_cy, 515.0 * s, 1.0);

    // 浮動擬真 RuhI 輸入座展示（「漢語／通用拼音混打」）
    let cands = ["自在", "自在歡喜", "自栽", "字在"];
    draw_ruhi_input_desk(
        &mut sc.work_pm,
        &mut sc.glyph_cache,
        cat,
        &InputDeskSpec {
            x: 2120.0 * s,
            y: 1185.0 * s,
            w: 1520.0 * s,
            scale: 1.38 * s,
            alpha: 1.0,
            badge: "拼",
            badge_color: rgba(245, 134, 52, 1.0),
            sub_label: "半 | 拼音",
            composed: "如雲行水流",
            preedit: "zizai",
            candidates: &cands,
            selected_cand: 0,
            cursor_blink: true,
        },
    );

    // 十一種正式輸入模式徽章列 (總寬 1520*s)
    let badges = ["注", "許", "拼", "龍", "行", "倉", "角", "歐", "日", "韓", "英"];
    let chip_w = 124.0 * s;
    let chip_h = 84.0 * s;
    let gap = (1520.0 * s - (badges.len() as f32) * chip_w) / ((badges.len() - 1) as f32);
    let strip_y = 1488.0 * s;
    for (idx, &b) in badges.iter().enumerate() {
        let cx_left = 2120.0 * s + (idx as f32) * (chip_w + gap);
        let is_pinyin = b == "拼";
        let is_longkan = b == "龍";
        let bg = if is_pinyin {
            rgba(245, 134, 52, 1.0)
        } else {
            rgba(32, 34, 46, 0.94)
        };
        let border = if is_pinyin {
            rgba(255, 224, 190, 0.95)
        } else if is_longkan {
            rgba(52, 211, 153, 0.85)
        } else {
            rgba(74, 80, 102, 0.8)
        };
        let txt = if is_pinyin {
            rgba(255, 255, 255, 1.0)
        } else if is_longkan {
            rgba(52, 211, 153, 1.0)
        } else {
            rgba(226, 232, 240, 0.96)
        };
        fill_round_rect(&mut sc.work_pm, cx_left, strip_y, chip_w, chip_h, 16.0 * s, bg);
        stroke_round_rect(&mut sc.work_pm, cx_left, strip_y, chip_w, chip_h, 16.0 * s, 2.5 * s, border);
        draw_text(
            &mut sc.work_pm,
            &mut sc.glyph_cache,
            cat,
            FontKind::Bold,
            42.0 * s,
            cx_left + chip_w * 0.5,
            strip_y + 57.0 * s,
            b,
            txt,
            TextAlign::Center,
        );
    }
}
