use eframe::egui::{self, vec2, Align2, Color32, FontId, Sense};
use ferrochat::protocol::Status;

pub const BG_SERVERS: Color32 = Color32::from_rgb(0x1E, 0x1F, 0x22);
pub const BG_SIDEBAR: Color32 = Color32::from_rgb(0x2B, 0x2D, 0x31);
pub const BG_CHAT: Color32 = Color32::from_rgb(0x31, 0x33, 0x38);
pub const BG_INPUT: Color32 = Color32::from_rgb(0x38, 0x3A, 0x40);
pub const BG_USERBAR: Color32 = Color32::from_rgb(0x23, 0x24, 0x28);
pub const BG_HOVER: Color32 = Color32::from_rgb(0x2E, 0x30, 0x35);
pub const BG_SELECTED: Color32 = Color32::from_rgb(0x40, 0x42, 0x49);
pub const BG_FLOAT: Color32 = Color32::from_rgb(0x11, 0x12, 0x14);
pub const TEXT: Color32 = Color32::from_rgb(0xDB, 0xDE, 0xE1);
pub const TEXT_BRIGHT: Color32 = Color32::from_rgb(0xF2, 0xF3, 0xF5);
pub const MUTED: Color32 = Color32::from_rgb(0x94, 0x9B, 0xA4);
pub const ACCENT: Color32 = Color32::from_rgb(0xE5, 0x6B, 0x2F); // rust orange
pub const GREEN: Color32 = Color32::from_rgb(0x23, 0xA5, 0x5A);
pub const YELLOW: Color32 = Color32::from_rgb(0xF0, 0xB2, 0x32);
pub const RED: Color32 = Color32::from_rgb(0xDA, 0x37, 0x3C);
pub const LINK: Color32 = Color32::from_rgb(0x00, 0xA8, 0xFC);
pub const MENTION_BG: Color32 = Color32::from_rgba_premultiplied(0x3C, 0x34, 0x1C, 0xFF);
pub const MENTION_BAR: Color32 = Color32::from_rgb(0xF0, 0xB2, 0x32);

pub const PROFILE_COLORS: [u32; 10] = [
    0x5865F2, 0xEB459E, 0x3BA55D, 0xFAA61A, 0xED4245, 0x1ABC9C, 0x9B59B6, 0xE67E22, 0x607D8B, 0xE56B2F,
];

/// Bold font family (Thonburi-Bold on macOS).
pub fn bold() -> egui::FontFamily {
    egui::FontFamily::Name("bold".into())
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
    let letter: String = name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
    p.text(rect.center(), Align2::CENTER_CENTER, letter, FontId::proportional(size * 0.45), Color32::WHITE);
    if opts.speaking {
        p.circle_stroke(rect.center(), size / 2.0 + 1.0, egui::Stroke::new(2.0_f32, GREEN));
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

pub fn format_time(ts: i64) -> String {
    use chrono::{Local, TimeZone};
    let Some(t) = Local.timestamp_opt(ts, 0).single() else { return String::new() };
    let today = Local::now().date_naive();
    if t.date_naive() == today {
        format!("Today at {}", t.format("%H:%M"))
    } else if Some(t.date_naive()) == today.pred_opt() {
        format!("Yesterday at {}", t.format("%H:%M"))
    } else {
        t.format("%d/%m/%Y %H:%M").to_string()
    }
}

pub fn short_time(ts: i64) -> String {
    use chrono::{Local, TimeZone};
    Local.timestamp_opt(ts, 0).single().map(|t| t.format("%H:%M").to_string()).unwrap_or_default()
}

pub fn human_size(n: i64) -> String {
    let n = n as f64;
    if n < 1024.0 {
        format!("{n} B")
    } else if n < 1024.0 * 1024.0 {
        format!("{:.1} KB", n / 1024.0)
    } else {
        format!("{:.1} MB", n / 1024.0 / 1024.0)
    }
}
