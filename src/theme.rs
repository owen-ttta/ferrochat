use eframe::egui::{self, vec2, Align2, Color32, CornerRadius, FontId, Frame, Margin, Rect, Sense, Shadow, Stroke};
use ferrochat::protocol::Status;
pub use lucide_icons::Icon;

const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color32 {
    Color32::from_rgba_premultiplied(
        ((r as u16 * a as u16 + 127) / 255) as u8,
        ((g as u16 * a as u16 + 127) / 255) as u8,
        ((b as u16 * a as u16 + 127) / 255) as u8,
        a,
    )
}

// Real macOS Liquid Glass palette (ultra-clear frosted translucency)
pub const BG_CANVAS: Color32 = Color32::from_rgb(0x09, 0x0D, 0x18);
pub const BG_SERVERS: Color32 = rgba(16, 20, 32, 68);
pub const BG_SIDEBAR: Color32 = rgba(18, 22, 36, 56);
pub const BG_CHAT: Color32 = rgba(12, 16, 28, 36);
pub const BG_INPUT: Color32 = rgba(255, 255, 255, 26);
pub const BG_USERBAR: Color32 = rgba(14, 18, 30, 82);
pub const BG_HOVER: Color32 = rgba(255, 255, 255, 22);
pub const BG_SELECTED: Color32 = rgba(255, 255, 255, 42);
pub const BG_FLOAT: Color32 = rgba(18, 22, 36, 172);
pub const BG_CODE: Color32 = rgba(10, 14, 24, 130);
pub const GLASS_RING: Color32 = Color32::from_rgb(0x18, 0x20, 0x32);
pub const GLASS_BORDER: Color32 = rgba(255, 255, 255, 46);
pub const GLASS_BORDER_STRONG: Color32 = rgba(255, 255, 255, 82);
pub const GLASS_SCRIM: Color32 = rgba(6, 10, 20, 96);

pub const TEXT: Color32 = Color32::from_rgb(0xF1, 0xF5, 0xF9);
pub const TEXT_BRIGHT: Color32 = Color32::from_rgb(0xFF, 0xFF, 0xFF);
pub const MUTED: Color32 = Color32::from_rgb(0xCB, 0xD5, 0xE1);
pub const ACCENT: Color32 = Color32::from_rgb(0x5E, 0x8B, 0xFF); // luminous glass blue-indigo
pub const GREEN: Color32 = Color32::from_rgb(0x34, 0xD3, 0x99);
pub const YELLOW: Color32 = Color32::from_rgb(0xFB, 0xBF, 0x24);
pub const RED: Color32 = Color32::from_rgb(0xF8, 0x71, 0x71);
pub const LINK: Color32 = Color32::from_rgb(0x7D, 0xC4, 0xFF);
pub const MENTION_BG: Color32 = rgba(251, 191, 36, 38);
pub const MENTION_BAR: Color32 = Color32::from_rgb(0xFB, 0xBF, 0x24);

/// Scale a translucent glass fill by the user's glass opacity setting.
pub fn glass_tint(c: Color32, opacity: f32) -> Color32 {
    c.gamma_multiply(opacity.clamp(0.25, 1.8))
}

pub const PROFILE_COLORS: [u32; 10] =
    [0x5E8BFF, 0xF472B6, 0x34D399, 0xFBBF24, 0xF87171, 0x2DD4BF, 0xA78BFA, 0xFB923C, 0x60A5FA, 0xE879F9];

pub const ACCENT_PRESETS: [(&str, u32); 6] = [
    ("น้ำเงินแก้ว", 0x5E8BFF),
    ("ม่วงออโรรา", 0x8B5CF6),
    ("เขียวมรกต", 0x10B981),
    ("ชมพูโรส", 0xEC4899),
    ("ส้มคอรัล", 0xF97316),
    ("ฟ้าไซแอน", 0x0EA5E9),
];

/// Paint window backdrop: on macOS native desktop keep it completely transparent so real
/// NSGlassEffectView / NSVisualEffectView Liquid Glass shines right through!
/// On non-macOS or headless tests, paint a soft ambient aurora canvas fallback.
pub fn paint_glass_backdrop_with(p: &egui::Painter, rect: Rect, intensity: f32, accent: Color32) {
    if cfg!(target_os = "macos") && !cfg!(test) {
        // Ultra-subtle ambient tint only (real macOS Liquid Glass blurs the desktop behind!)
        let k = ((intensity - 0.3).max(0.0) * 0.08).min(0.14);
        if k > 0.005 {
            p.rect_filled(rect, 0.0, Color32::from_rgba_unmultiplied(12, 16, 28, (k * 255.0) as u8));
        }
        return;
    }
    p.rect_filled(rect, 0.0, BG_CANVAS);
    let k = intensity.clamp(0.2, 1.8);
    let glows = [
        ((0.14, 0.18), 0.56, accent, 0.26_f32 * k),
        ((0.86, 0.84), 0.60, Color32::from_rgb(0x38, 0xBD, 0xF8), 0.20_f32 * k),
        ((0.78, 0.14), 0.44, Color32::from_rgb(0xA8, 0x55, 0xF7), 0.18_f32 * k),
        ((0.24, 0.86), 0.46, Color32::from_rgb(0x2D, 0xD4, 0xBF), 0.14_f32 * k),
    ];
    let scale = rect.width().max(rect.height());
    let segments: u32 = 48;
    for (pos, r, color, alpha) in glows {
        let center = rect.lerp_inside(vec2(pos.0, pos.1));
        let radius = scale * r;
        let center_col = color.gamma_multiply(alpha.min(0.65));
        let mut mesh = egui::Mesh::default();
        mesh.colored_vertex(center, center_col);
        for i in 0..segments {
            let ang = (i as f32 / segments as f32) * std::f32::consts::TAU;
            let pt = center + vec2(ang.cos() * radius, ang.sin() * radius);
            mesh.colored_vertex(pt, Color32::TRANSPARENT);
        }
        for i in 0..segments {
            let next = if i + 1 == segments { 1 } else { i + 2 };
            mesh.add_triangle(0, i + 1, next);
        }
        p.add(egui::Shape::mesh(mesh));
    }
}

pub fn glass_frame(fill: Color32, radius: u8, margin: Margin) -> Frame {
    Frame::new()
        .fill(fill)
        .corner_radius(CornerRadius::same(radius))
        .inner_margin(margin)
        .stroke(Stroke::new(1.0_f32, GLASS_BORDER))
}

pub fn glass_float_frame(radius: u8, margin: Margin) -> Frame {
    Frame::new()
        .fill(BG_FLOAT)
        .corner_radius(CornerRadius::same(radius))
        .inner_margin(margin)
        .stroke(Stroke::new(1.0_f32, GLASS_BORDER_STRONG))
        .shadow(Shadow { offset: [0, 10], blur: 28, spread: 2, color: Color32::from_black_alpha(135) })
}

/// Bold font family (Thonburi-Bold on macOS).
pub fn bold() -> egui::FontFamily {
    egui::FontFamily::Name("bold".into())
}

/// Lucide vector icon font family.
pub fn icon_font() -> egui::FontFamily {
    egui::FontFamily::Name("lucide".into())
}

/// Render a Lucide icon as RichText with explicit size and color.
pub fn icon_rt(icon: Icon, size: f32, color: Color32) -> egui::RichText {
    egui::RichText::new(icon.unicode().to_string()).font(FontId::new(size, icon_font())).color(color)
}

/// Format a Lucide icon inline (rendered via fallback font).
pub fn ic(icon: Icon) -> String {
    icon.unicode().to_string()
}

pub fn rgb(c: u32) -> Color32 {
    if c == 0 {
        return ACCENT;
    }
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

pub fn status_color(s: Status) -> Color32 {
    match s {
        Status::Online => GREEN,
        Status::Idle => YELLOW,
        Status::Dnd => RED,
        Status::Invisible | Status::Offline => MUTED,
    }
}

pub struct AvatarOpts {
    pub status: Option<Status>,
    pub speaking: bool,
    pub ring_bg: Color32,
}

pub fn avatar(ui: &mut egui::Ui, name: &str, color: u32, size: f32, opts: AvatarOpts) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    paint_avatar(ui.painter(), rect, name, color, opts);
    resp
}

pub fn paint_avatar(p: &egui::Painter, rect: egui::Rect, name: &str, color: u32, opts: AvatarOpts) {
    let size = rect.width();
    p.circle_filled(rect.center(), size / 2.0, rgb(color));
    p.circle_stroke(rect.center(), size / 2.0, Stroke::new(1.0_f32, GLASS_BORDER_STRONG));
    let letter: String = name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
    p.text(rect.center(), Align2::CENTER_CENTER, letter, FontId::proportional(size * 0.45), Color32::WHITE);
    if opts.speaking {
        p.circle_stroke(rect.center(), size / 2.0 + 1.5, Stroke::new(2.0_f32, GREEN));
    }
    if let Some(s) = opts.status {
        let r = (size * 0.18).max(5.0);
        let c = rect.right_bottom() - vec2(r * 0.9, r * 0.9);
        p.circle_filled(c, r + 2.5, opts.ring_bg);
        p.circle_filled(c, r, status_color(s));
        if matches!(s, Status::Offline | Status::Invisible) {
            p.circle_filled(c, r * 0.5, opts.ring_bg);
        } else if s == Status::Dnd {
            p.rect_filled(egui::Rect::from_center_size(c, vec2(r * 1.2, r * 0.4)), 1.0, opts.ring_bg);
        } else if s == Status::Idle {
            p.circle_filled(c - vec2(r * 0.45, r * 0.45), r * 0.65, opts.ring_bg);
        }
    }
}

pub fn initials(name: &str) -> String {
    let words: Vec<&str> = name.split_whitespace().collect();
    match words.len() {
        0 => "?".into(),
        1 => words[0].chars().take(1).collect::<String>().to_uppercase(),
        _ => words.iter().take(3).filter_map(|w| w.chars().next()).collect::<String>().to_uppercase(),
    }
}

pub fn thai_date(d: chrono::NaiveDate) -> String {
    use chrono::Datelike;
    let month = match d.month() {
        1 => "มกราคม",
        2 => "กุมภาพันธ์",
        3 => "มีนาคม",
        4 => "เมษายน",
        5 => "พฤษภาคม",
        6 => "มิถุนายน",
        7 => "กรกฎาคม",
        8 => "สิงหาคม",
        9 => "กันยายน",
        10 => "ตุลาคม",
        11 => "พฤศจิกายน",
        _ => "ธันวาคม",
    };
    format!("{} {} {}", d.day(), month, d.year() + 543)
}

pub fn format_time_with(ts: i64, use_24h: bool) -> String {
    use chrono::{Local, TimeZone};
    let Some(t) = Local.timestamp_opt(ts, 0).single() else { return String::new() };
    let today = Local::now().date_naive();
    let clock = if use_24h { t.format("%H:%M") } else { t.format("%I:%M %p") };
    if t.date_naive() == today {
        format!("วันนี้ เวลา {clock}")
    } else if Some(t.date_naive()) == today.pred_opt() {
        format!("เมื่อวาน เวลา {clock}")
    } else {
        format!("{} {clock}", thai_date(t.date_naive()))
    }
}

pub fn short_time_with(ts: i64, use_24h: bool) -> String {
    use chrono::{Local, TimeZone};
    Local
        .timestamp_opt(ts, 0)
        .single()
        .map(|t| if use_24h { t.format("%H:%M").to_string() } else { t.format("%I:%M %p").to_string() })
        .unwrap_or_default()
}

pub fn human_size(n: i64) -> String {
    let n = n as f64;
    if n < 1024.0 {
        format!("{n} ไบต์")
    } else if n < 1024.0 * 1024.0 {
        format!("{:.1} KB", n / 1024.0)
    } else {
        format!("{:.1} MB", n / 1024.0 / 1024.0)
    }
}
