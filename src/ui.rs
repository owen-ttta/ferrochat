//! All rendering. Layout mirrors a classic chat-app: server bar | sidebar | chat | members.

use crate::app::*;
use crate::markdown::{self, MentionCtx};
use crate::theme::*;
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, CornerRadius, FontId, Frame, Id, Key, Layout, Margin, Modifiers, Rect,
    RichText, ScrollArea, Sense, Shape, Stroke, TextEdit,
};
use ferrochat::protocol::*;
use std::time::Duration;

pub const REACTION_ICONS: [Icon; 24] = [
    Icon::ThumbsUp,
    Icon::ThumbsDown,
    Icon::Heart,
    Icon::Flame,
    Icon::Star,
    Icon::Sparkles,
    Icon::Smile,
    Icon::Laugh,
    Icon::PartyPopper,
    Icon::Check,
    Icon::X,
    Icon::Rocket,
    Icon::Zap,
    Icon::Eye,
    Icon::Trophy,
    Icon::Coffee,
    Icon::Crown,
    Icon::Pin,
    Icon::Bell,
    Icon::Shield,
    Icon::Bookmark,
    Icon::Music,
    Icon::Camera,
    Icon::Lightbulb,
];

fn ring(bg: Color32) -> AvatarOpts {
    AvatarOpts { status: None, speaking: false, ring_bg: bg }
}

fn section_label(ui: &mut egui::Ui, text: impl Into<String>) {
    ui.label(RichText::new(text.into()).size(11.5).family(bold()).color(MUTED));
}

fn icon_button(ui: &mut egui::Ui, icon: Icon, tip: &str, color: Color32) -> egui::Response {
    ui.add(egui::Button::new(icon_rt(icon, 17.0, color)).frame(false)).on_hover_text(tip)
}

fn toggle_switch(ui: &mut egui::Ui, on: &mut bool, accent: Color32) -> egui::Response {
    let desired = vec2(42.0, 22.0);
    let (rect, mut resp) = ui.allocate_exact_size(desired, Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let how_on = ui.ctx().animate_bool_responsive(resp.id, *on);
    let radius = rect.height() * 0.5;
    let bg = if *on { accent } else { BG_INPUT };
    let p = ui.painter();
    p.rect_filled(rect, radius, bg);
    p.rect_stroke(
        rect,
        radius,
        Stroke::new(1.0_f32, if *on { GLASS_BORDER_STRONG } else { GLASS_BORDER }),
        egui::StrokeKind::Inside,
    );
    let knob_x = egui::lerp((rect.left() + radius)..=(rect.right() - radius), how_on);
    p.circle_filled(pos2(knob_x, rect.center().y), radius - 3.0, Color32::WHITE);
    resp
}

fn toggle_row(ui: &mut egui::Ui, title: &str, desc: &str, on: &mut bool, accent: Color32) -> bool {
    let mut changed = false;
    glass_frame(BG_USERBAR, 12, Margin::symmetric(14, 11)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.set_max_width((ui.available_width() - 56.0).max(160.0));
                ui.label(RichText::new(title).family(bold()).size(14.0).color(TEXT_BRIGHT));
                if !desc.is_empty() {
                    ui.label(RichText::new(desc).size(12.0).color(MUTED));
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if toggle_switch(ui, on, accent).changed() {
                    changed = true;
                }
            });
        });
    });
    ui.add_space(6.0);
    changed
}

fn keycap(ui: &mut egui::Ui, label: &str) {
    glass_frame(BG_INPUT, 6, Margin::symmetric(8, 3)).show(ui, |ui| {
        ui.label(RichText::new(label).monospace().size(12.0).color(TEXT_BRIGHT));
    });
}

fn primary_button(ui: &mut egui::Ui, text: &str, color: Color32) -> bool {
    ui.add_sized(
        [ui.available_width(), 40.0],
        egui::Button::new(RichText::new(text).color(Color32::WHITE).family(bold()))
            .fill(color)
            .stroke(Stroke::new(1.0_f32, GLASS_BORDER_STRONG))
            .corner_radius(10),
    )
    .clicked()
}

fn field_label(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).size(12.0).family(bold()).color(MUTED));
    ui.add_space(3.0);
}

fn text_field(ui: &mut egui::Ui, value: &mut String, hint: &str, password: bool) -> egui::Response {
    ui.add(
        TextEdit::singleline(value)
            .desired_width(f32::INFINITY)
            .margin(vec2(12.0, 10.0))
            .password(password)
            .hint_text(hint),
    )
}

fn badge(p: &egui::Painter, center: egui::Pos2, n: u32) {
    let text = if n > 99 { "99+".to_string() } else { n.to_string() };
    let w = 16.0f32.max(8.0 + 7.0 * text.len() as f32);
    let r = Rect::from_center_size(center, vec2(w, 16.0));
    p.rect_filled(r.expand(2.0), 10.0, GLASS_RING);
    p.rect_filled(r, 8.0, RED);
    p.text(r.center(), Align2::CENTER_CENTER, text, FontId::proportional(11.0), Color32::WHITE);
}

/// Dimmed full-screen backdrop + centered frosted glass window. Returns false when dismissed.
fn modal(ctx: &egui::Context, title: &str, width: f32, add: impl FnOnce(&mut egui::Ui)) -> bool {
    let mut open = true;
    egui::Area::new(Id::unique("modal_bg")).fixed_pos(pos2(0.0, 0.0)).order(egui::Order::Middle).show(ctx, |ui| {
        let screen = ctx.content_rect();
        let r = ui.allocate_rect(screen, Sense::click());
        ui.painter().rect_filled(screen, 0.0, GLASS_SCRIM);
        if r.clicked() {
            open = false;
        }
    });
    if ctx.input(|i| i.key_pressed(Key::Escape)) {
        open = false;
    }
    egui::Window::new(RichText::new(title).size(19.0).family(bold()).color(TEXT_BRIGHT))
        .id(Id::unique(("modal", title)))
        .collapsible(false)
        .resizable(false)
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .fixed_size(vec2(width, 0.0))
        .frame(glass_float_frame(16, Margin::same(22)))
        .show(ctx, add);
    open
}

impl App {
    pub fn ui_root(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let accent = self.accent();
        // Sync UI zoom factor from Appearance settings
        let target_zoom = self.settings.zoom_factor.clamp(0.85, 1.25);
        if (ctx.zoom_factor() - target_zoom).abs() > 0.01 {
            ctx.set_zoom_factor(target_zoom);
        }
        // Paint the deep ambient glass backdrop behind all translucent panels
        paint_glass_backdrop_with(
            &ctx.layer_painter(egui::LayerId::background()),
            ctx.content_rect(),
            self.settings.glass_intensity,
            accent,
        );
        self.window_focused = ctx.input(|i| i.focused);
        self.handle_events(&ctx);
        self.tick();

        // Sync Push-to-Talk state & global Discord-style keyboard shortcuts
        if let Some(v) = &self.voice {
            if self.settings.push_to_talk {
                let ptt_key = self.ptt_egui_key();
                let down = ctx.input(|i| i.key_down(ptt_key));
                v.ctl.ptt_pressed.store(down, std::sync::atomic::Ordering::Relaxed);
            }
        }
        if self.screen == Screen::Main && self.settings.enable_shortcuts {
            let open_settings = ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Comma));
            let open_quick_dm = ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::K));
            let toggle_mute = ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::M));
            let toggle_deafen = ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::D));
            if open_settings {
                if matches!(self.modal, Some(Modal::Settings { .. })) {
                    self.modal = None;
                } else {
                    self.open_settings(SettingsTab::Account);
                }
            } else if open_quick_dm {
                self.modal = Some(Modal::NewDm { filter: String::new() });
            } else if toggle_mute {
                self.muted = !self.muted;
                if !self.muted {
                    self.deafened = false;
                }
                self.apply_voice_flags();
            } else if toggle_deafen {
                self.deafened = !self.deafened;
                self.apply_voice_flags();
            }
        }

        // Seamless macOS transparent titlebar drag strip (keeps traffic-light buttons clear of panels)
        if cfg!(target_os = "macos") && !cfg!(test) {
            egui::Panel::top("macos_titlebar").exact_size(28.0).show_separator_line(false).frame(Frame::NONE).show(
                ui,
                |ui| {
                    let rect = ui.max_rect();
                    let resp = ui.interact(rect, Id::unique("titlebar_drag"), Sense::click_and_drag());
                    if resp.drag_started_by(egui::PointerButton::Primary) {
                        ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                    }
                    if resp.double_clicked() {
                        let is_max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
                        ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!is_max));
                    }
                    ui.painter().text(
                        rect.center(),
                        Align2::CENTER_CENTER,
                        "Kora",
                        FontId::new(12.5, bold()),
                        MUTED.gamma_multiply(0.85),
                    );
                },
            );
        }

        match self.screen {
            Screen::Auth => self.auth_screen(ui),
            Screen::Connecting => self.connecting_screen(ui),
            Screen::Main => self.main_screen(ui),
        }
        self.toast_ui(&ctx);
        // keep animations / typing / speaking indicators fresh
        let busy = self.voice_channel.is_some()
            || self.typing.values().any(|t| !t.is_empty())
            || self.toast.is_some()
            || self.auth_pending.is_some();
        ctx.request_repaint_after(Duration::from_millis(if busy { 120 } else { 1000 }));
    }

    // ================================================================ auth

    fn auth_screen(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let pending = self.auth_pending.is_some();
        egui::CentralPanel::default().frame(Frame::NONE).show(ui, |ui| {
            let card_w = 460.0;
            let avail = ui.available_rect_before_wrap();
            let h = match self.auth_mode {
                AuthMode::Login => 415.0,
                AuthMode::Register => 540.0,
                AuthMode::ForgotRequest => 340.0,
                AuthMode::ForgotReset => 560.0,
            };
            let card = Rect::from_center_size(avail.center(), vec2(card_w, h));
            ui.scope_builder(egui::UiBuilder::new().max_rect(card), |ui| {
                glass_float_frame(20, Margin::same(32)).show(ui, |ui| {
                    ui.set_width(card_w - 64.0);
                    ui.vertical_centered(|ui| {
                        let (title, sub) = match self.auth_mode {
                            AuthMode::Login => ("ยินดีต้อนรับกลับมา!", "Kora"),
                            AuthMode::Register => ("สร้างบัญชีใหม่", "Kora"),
                            AuthMode::ForgotRequest => ("ลืมรหัสผ่าน", "กรอกชื่อผู้ใช้หรืออีเมลเพื่อรับรหัส OTP 6 หลัก"),
                            AuthMode::ForgotReset => ("ตั้งรหัสผ่านใหม่", "กรอกรหัส OTP ที่ได้รับทางอีเมล"),
                        };
                        ui.label(RichText::new(title).size(24.0).family(bold()).color(TEXT_BRIGHT));
                        ui.label(RichText::new(sub).color(MUTED));
                    });
                    ui.add_space(18.0);
                    let mut enter = false;
                    ui.add_enabled_ui(!pending, |ui| match self.auth_mode {
                        AuthMode::Login => {
                            field_label(ui, "ชื่อผู้ใช้");
                            let r1 = text_field(ui, &mut self.username, "กรอกชื่อผู้ใช้", false);
                            ui.add_space(10.0);
                            field_label(ui, "รหัสผ่าน");
                            let r2 = text_field(ui, &mut self.password, "กรอกรหัสผ่าน", true);
                            enter = (r1.lost_focus() || r2.lost_focus()) && ui.input(|i| i.key_pressed(Key::Enter));
                            ui.add_space(6.0);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.link(RichText::new("ลืมรหัสผ่าน?").color(LINK).size(13.0)).clicked()
                                {
                                    if self.reset_identifier.is_empty() && !self.username.trim().is_empty() {
                                        self.reset_identifier = self.username.trim().to_string();
                                    }
                                    self.auth_mode = AuthMode::ForgotRequest;
                                    self.auth_error = None;
                                    self.auth_notice = None;
                                }
                            });
                        }
                        AuthMode::Register => {
                            field_label(ui, "ชื่อผู้ใช้");
                            let r1 = text_field(ui, &mut self.username, "กรอกชื่อผู้ใช้", false);
                            ui.add_space(10.0);
                            field_label(ui, "อีเมล (สำหรับกู้คืนรหัสผ่าน)");
                            let r_email = text_field(ui, &mut self.email, "name@example.com", false);
                            ui.add_space(10.0);
                            field_label(ui, "รหัสผ่าน");
                            let r2 = text_field(ui, &mut self.password, "รหัสผ่าน (อย่างน้อย 6 ตัวอักษร)", true);
                            ui.add_space(10.0);
                            field_label(ui, "ยืนยันรหัสผ่าน");
                            let r3 = text_field(ui, &mut self.password2, "กรอกรหัสผ่านอีกครั้ง", true);
                            enter = (r1.lost_focus() || r_email.lost_focus() || r2.lost_focus() || r3.lost_focus())
                                && ui.input(|i| i.key_pressed(Key::Enter));
                        }
                        AuthMode::ForgotRequest => {
                            field_label(ui, "ชื่อผู้ใช้หรืออีเมล");
                            let r = text_field(ui, &mut self.reset_identifier, "กรอกชื่อผู้ใช้หรืออีเมลที่ลงทะเบียนไว้", false);
                            enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                        }
                        AuthMode::ForgotReset => {
                            field_label(ui, "ชื่อผู้ใช้หรืออีเมล");
                            let r1 = text_field(ui, &mut self.reset_identifier, "กรอกชื่อผู้ใช้หรืออีเมล", false);
                            ui.add_space(10.0);
                            field_label(ui, "รหัส OTP 6 หลัก");
                            let r2 = text_field(ui, &mut self.reset_code, "เช่น 123456", false);
                            ui.add_space(10.0);
                            field_label(ui, "รหัสผ่านใหม่");
                            let r3 = text_field(ui, &mut self.password, "รหัสผ่านใหม่ (อย่างน้อย 6 ตัวอักษร)", true);
                            ui.add_space(10.0);
                            field_label(ui, "ยืนยันรหัสผ่านใหม่");
                            let r4 = text_field(ui, &mut self.password2, "กรอกรหัสผ่านใหม่อีกครั้ง", true);
                            enter = (r1.lost_focus() || r2.lost_focus() || r3.lost_focus() || r4.lost_focus())
                                && ui.input(|i| i.key_pressed(Key::Enter));
                        }
                    });
                    ui.add_space(16.0);
                    let label = if pending {
                        "กำลังดำเนินการ…"
                    } else {
                        match self.auth_mode {
                            AuthMode::Login => "เข้าสู่ระบบ",
                            AuthMode::Register => "สมัครสมาชิก",
                            AuthMode::ForgotRequest => "ส่งรหัส OTP ทางอีเมล",
                            AuthMode::ForgotReset => "ตั้งรหัสผ่านใหม่",
                        }
                    };
                    let clicked = ui.add_enabled_ui(!pending, |ui| primary_button(ui, label, ACCENT)).inner;
                    if clicked || (!pending && enter) {
                        self.submit_auth(&ctx);
                    }
                    if let Some(n) = &self.auth_notice {
                        ui.add_space(8.0);
                        ui.colored_label(GREEN, n);
                    }
                    if let Some(e) = &self.auth_error {
                        ui.add_space(8.0);
                        ui.colored_label(RED, e);
                    }
                    ui.add_space(10.0);
                    ui.add_enabled_ui(!pending, |ui| match self.auth_mode {
                        AuthMode::Login => {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("ยังไม่มีบัญชี?").color(MUTED));
                                if ui.link(RichText::new("สมัครสมาชิก").color(LINK)).clicked() {
                                    self.auth_mode = AuthMode::Register;
                                    self.auth_error = None;
                                    self.auth_notice = None;
                                }
                            });
                        }
                        AuthMode::Register => {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("มีบัญชีอยู่แล้ว?").color(MUTED));
                                if ui.link(RichText::new("เข้าสู่ระบบ").color(LINK)).clicked() {
                                    self.auth_mode = AuthMode::Login;
                                    self.auth_error = None;
                                    self.auth_notice = None;
                                }
                            });
                        }
                        AuthMode::ForgotRequest => {
                            ui.horizontal(|ui| {
                                if ui.link(RichText::new("มีรหัส OTP แล้ว").color(LINK)).clicked() {
                                    self.auth_mode = AuthMode::ForgotReset;
                                    self.auth_error = None;
                                }
                                ui.label(RichText::new("·").color(MUTED));
                                if ui.link(RichText::new("กลับไปเข้าสู่ระบบ").color(LINK)).clicked()
                                {
                                    self.auth_mode = AuthMode::Login;
                                    self.auth_error = None;
                                    self.auth_notice = None;
                                }
                            });
                        }
                        AuthMode::ForgotReset => {
                            ui.horizontal(|ui| {
                                if ui.link(RichText::new("ขอรหัส OTP ใหม่").color(LINK)).clicked() {
                                    self.auth_mode = AuthMode::ForgotRequest;
                                    self.auth_error = None;
                                    self.auth_notice = None;
                                }
                                ui.label(RichText::new("·").color(MUTED));
                                if ui.link(RichText::new("กลับไปเข้าสู่ระบบ").color(LINK)).clicked()
                                {
                                    self.auth_mode = AuthMode::Login;
                                    self.auth_error = None;
                                    self.auth_notice = None;
                                }
                            });
                        }
                    });
                });
            });
        });
    }

    fn connecting_screen(&mut self, ui: &mut egui::Ui) {
        egui::CentralPanel::default().frame(Frame::NONE).show(ui, |ui| {
            let avail = ui.available_rect_before_wrap();
            let card = Rect::from_center_size(avail.center(), vec2(320.0, 210.0));
            ui.scope_builder(egui::UiBuilder::new().max_rect(card), |ui| {
                glass_float_frame(20, Margin::same(28)).show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.add_space(8.0);
                        ui.add(egui::Spinner::new().size(40.0).color(ACCENT));
                        ui.add_space(14.0);
                        ui.label(RichText::new("กำลังเชื่อมต่อ…").size(18.0).family(bold()).color(TEXT_BRIGHT));
                        if self.conn_retrying {
                            ui.add_space(6.0);
                            ui.label(RichText::new("กำลังลองเชื่อมต่อใหม่…").color(MUTED).size(12.5));
                        }
                        ui.add_space(14.0);
                        if ui.button("ยกเลิก").clicked() {
                            self.net = None;
                            self.screen = Screen::Auth;
                        }
                    });
                });
            });
        });
    }

    // ================================================================ main layout

    fn main_screen(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();

        // drag & drop upload
        let dropped: Vec<std::path::PathBuf> =
            ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        if let Some(p) = dropped.first() {
            if self.current_channel.is_some() {
                self.attach_path(p);
            }
        }

        let k = self.settings.glass_intensity;
        egui::Panel::left("guilds")
            .exact_size(78.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(glass_frame(glass_tint(BG_SERVERS, k), 16, Margin::symmetric(0, 12)).outer_margin(Margin {
                left: 8,
                right: 4,
                top: 6,
                bottom: 8,
            }))
            .show(ui, |ui| self.guild_bar(ui));

        egui::Panel::left("sidebar")
            .exact_size(248.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(glass_frame(glass_tint(BG_SIDEBAR, k), 16, Margin::same(0)).outer_margin(Margin {
                left: 4,
                right: 4,
                top: 6,
                bottom: 8,
            }))
            .show(ui, |ui| self.sidebar(ui));

        let in_dm = self.current_channel.is_some_and(|c| self.dm(c).is_some());
        let show_right = self.search_results.is_some() || (self.show_members && self.current_channel.is_some());
        if show_right {
            egui::Panel::right("right")
                .exact_size(if self.search_results.is_some() { 368.0 } else { 268.0 })
                .resizable(false)
                .show_separator_line(false)
                .frame(glass_frame(glass_tint(BG_SIDEBAR, k), 16, Margin::symmetric(10, 12)).outer_margin(Margin {
                    left: 4,
                    right: 8,
                    top: 6,
                    bottom: 8,
                }))
                .show(ui, |ui| {
                    if self.search_results.is_some() {
                        self.search_panel(ui);
                    } else if in_dm {
                        self.dm_profile_panel(ui);
                    } else {
                        self.member_list(ui);
                    }
                });
        }

        let right_margin = if show_right { 4 } else { 8 };
        if let Some(ch) = self.current_channel {
            egui::Panel::top("chat_header")
                .exact_size(56.0)
                .show_separator_line(false)
                .frame(glass_frame(glass_tint(BG_SIDEBAR, k), 14, Margin::symmetric(16, 0)).outer_margin(Margin {
                    left: 4,
                    right: right_margin,
                    top: 6,
                    bottom: 4,
                }))
                .show(ui, |ui| self.chat_header(ui, ch));
            egui::Panel::bottom("composer")
                .show_separator_line(false)
                .frame(
                    Frame::NONE.inner_margin(Margin { left: 10, right: 10, top: 4, bottom: 4 }).outer_margin(Margin {
                        left: 4,
                        right: right_margin,
                        top: 0,
                        bottom: 6,
                    }),
                )
                .show(ui, |ui| self.composer(ui, ch));
            egui::CentralPanel::default()
                .frame(glass_frame(glass_tint(BG_CHAT, k), 16, Margin::same(0)).outer_margin(Margin {
                    left: 4,
                    right: right_margin,
                    top: 4,
                    bottom: 4,
                }))
                .show(ui, |ui| self.message_list(ui, ch));
        } else {
            egui::CentralPanel::default()
                .frame(glass_frame(glass_tint(BG_CHAT, k), 16, Margin::same(24)).outer_margin(Margin {
                    left: 4,
                    right: right_margin,
                    top: 6,
                    bottom: 8,
                }))
                .show(ui, |ui| self.people_page(ui));
        }

        if ctx.input(|i| !i.raw.hovered_files.is_empty()) && self.current_channel.is_some() {
            egui::Area::new(Id::unique("drop_overlay")).fixed_pos(pos2(0.0, 0.0)).order(egui::Order::Foreground).show(
                &ctx,
                |ui| {
                    let r = ctx.content_rect();
                    ui.painter().rect_filled(r, 0.0, GLASS_SCRIM);
                    let pill = Rect::from_center_size(r.center(), vec2(340.0, 84.0));
                    ui.painter().rect_filled(pill, 20.0, BG_FLOAT);
                    ui.painter().rect_stroke(
                        pill,
                        20.0,
                        Stroke::new(1.5_f32, GLASS_BORDER_STRONG),
                        egui::StrokeKind::Inside,
                    );
                    ui.painter().text(
                        r.center(),
                        Align2::CENTER_CENTER,
                        format!("{}  วางไฟล์เพื่ออัปโหลด", ic(Icon::Paperclip)),
                        FontId::proportional(22.0),
                        TEXT_BRIGHT,
                    );
                },
            );
        }

        self.popups(&ctx);
        self.modals(&ctx);
    }

    // ================================================================ guild bar

    fn guild_icon(
        ui: &mut egui::Ui,
        icon_opt: Option<Icon>,
        label: &str,
        selected: bool,
        unread: bool,
        mentions: u32,
        fill: Color32,
    ) -> egui::Response {
        let (rect, resp) = ui.allocate_exact_size(vec2(64.0, 48.0), Sense::click());
        let icon = Rect::from_center_size(rect.center(), vec2(46.0, 46.0));
        let hovered = resp.hovered();
        let rounding = if selected || hovered { 15 } else { 23 };
        let p = ui.painter();
        p.rect_filled(icon, CornerRadius::same(rounding), if selected || hovered { fill } else { BG_INPUT });
        p.rect_stroke(
            icon,
            CornerRadius::same(rounding),
            Stroke::new(1.0_f32, if selected || hovered { GLASS_BORDER_STRONG } else { GLASS_BORDER }),
            egui::StrokeKind::Inside,
        );
        if let Some(ic_val) = icon_opt {
            p.text(icon.center(), Align2::CENTER_CENTER, ic(ic_val), FontId::new(20.0, icon_font()), TEXT_BRIGHT);
        } else {
            p.text(icon.center(), Align2::CENTER_CENTER, label, FontId::proportional(16.0), TEXT_BRIGHT);
        }
        let pill_h = if selected {
            34.0
        } else if hovered {
            18.0
        } else if unread {
            8.0
        } else {
            0.0
        };
        if pill_h > 0.0 {
            let pill = Rect::from_center_size(pos2(rect.left() + 2.0, rect.center().y), vec2(5.0, pill_h));
            p.rect_filled(pill, 3.0, TEXT_BRIGHT);
        }
        if mentions > 0 {
            badge(p, icon.right_bottom() - vec2(5.0, 5.0), mentions);
        }
        resp
    }

    fn guild_bar(&mut self, ui: &mut egui::Ui) {
        let accent = self.accent();
        let show_badges = self.settings.show_unread_badges;
        ScrollArea::vertical().scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(
            ui,
            |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                // Home / DMs
                let dm_mentions: u32 = if show_badges {
                    self.dms.iter().map(|d| self.mention_counts.get(&d.channel_id).copied().unwrap_or(0)).sum()
                } else {
                    0
                };
                let r = Self::guild_icon(
                    ui,
                    Some(Icon::MessageCircle),
                    "",
                    self.view == View::Home,
                    false,
                    dm_mentions,
                    accent,
                );
                if r.on_hover_text("ข้อความส่วนตัว").clicked() {
                    self.open_home();
                }
                let (sep, _) = ui.allocate_exact_size(vec2(64.0, 2.0), Sense::hover());
                ui.painter().rect_filled(Rect::from_center_size(sep.center(), vec2(32.0, 1.5)), 1.0, GLASS_BORDER);

                let servers: Vec<(i64, String, bool, u32)> = self
                    .servers
                    .iter()
                    .map(|s| {
                        let unread = show_badges && s.channels.iter().any(|c| self.unread.contains(&c.id));
                        let m = if show_badges {
                            s.channels.iter().map(|c| self.mention_counts.get(&c.id).copied().unwrap_or(0)).sum()
                        } else {
                            0
                        };
                        (s.id, s.name.clone(), unread, m)
                    })
                    .collect();
                for (id, name, unread, mentions) in servers {
                    let r = Self::guild_icon(
                        ui,
                        None,
                        &initials(&name),
                        self.view == View::Server(id),
                        unread,
                        mentions,
                        accent,
                    );
                    if r.on_hover_text(&name).clicked() {
                        self.open_server(id);
                    }
                }
                // add server
                let (rect, resp) = ui.allocate_exact_size(vec2(64.0, 48.0), Sense::click());
                let icon = Rect::from_center_size(rect.center(), vec2(46.0, 46.0));
                let hov = resp.hovered();
                let rnd = CornerRadius::same(if hov { 15 } else { 23 });
                ui.painter().rect_filled(icon, rnd, if hov { GREEN } else { BG_INPUT });
                ui.painter().rect_stroke(
                    icon,
                    rnd,
                    Stroke::new(1.0_f32, if hov { GLASS_BORDER_STRONG } else { GLASS_BORDER }),
                    egui::StrokeKind::Inside,
                );
                ui.painter().text(
                    icon.center(),
                    Align2::CENTER_CENTER,
                    ic(Icon::Plus),
                    FontId::new(22.0, icon_font()),
                    if hov { Color32::WHITE } else { GREEN },
                );
                if resp.on_hover_text("เพิ่มเซิร์ฟเวอร์").clicked() {
                    self.modal = Some(Modal::AddServer);
                }
            },
        );
    }

    // ================================================================ sidebar

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        // bottom: user panel (+ voice panel)
        egui::Panel::bottom("userbar")
            .show_separator_line(false)
            .frame(glass_frame(BG_USERBAR, 12, Margin::symmetric(10, 8)).outer_margin(Margin {
                left: 8,
                right: 8,
                top: 4,
                bottom: 8,
            }))
            .show(ui, |ui| {
                if self.voice_channel.is_some() {
                    self.voice_panel(ui);
                    ui.separator();
                }
                self.user_panel(ui);
            });

        match self.view {
            View::Home => self.dm_sidebar(ui),
            View::Server(sid) => self.server_sidebar(ui, sid),
        }
    }

    fn sidebar_header(&mut self, ui: &mut egui::Ui, title: &str, clickable: bool) -> Option<egui::Response> {
        let (rect, resp) = ui.allocate_exact_size(
            vec2(ui.available_width(), 48.0),
            if clickable { Sense::click() } else { Sense::hover() },
        );
        if clickable && resp.hovered() {
            ui.painter().rect_filled(rect, CornerRadius { nw: 16, ne: 16, sw: 0, se: 0 }, BG_HOVER);
        }
        ui.painter().text(
            pos2(rect.left() + 16.0, rect.center().y),
            Align2::LEFT_CENTER,
            title,
            FontId::proportional(15.5),
            TEXT_BRIGHT,
        );
        if clickable {
            let arrow = if self.server_menu_open { Icon::X } else { Icon::ChevronDown };
            ui.painter().text(
                pos2(rect.right() - 18.0, rect.center().y),
                Align2::CENTER_CENTER,
                ic(arrow),
                FontId::new(16.0, icon_font()),
                TEXT,
            );
        }
        ui.painter().hline(rect.x_range(), rect.bottom(), Stroke::new(1.0_f32, GLASS_BORDER));
        clickable.then_some(resp)
    }

    fn row_bg(ui: &mut egui::Ui, height: f32, selected: bool) -> (Rect, egui::Response) {
        let (row, resp) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
        let inner =
            Rect::from_min_max(pos2(row.left() + 8.0, row.top() + 1.5), pos2(row.right() - 8.0, row.bottom() - 1.5));
        if selected {
            ui.painter().rect_filled(inner, 10.0, BG_SELECTED);
            ui.painter().rect_stroke(inner, 10.0, Stroke::new(1.0_f32, GLASS_BORDER), egui::StrokeKind::Inside);
        } else if resp.hovered() {
            ui.painter().rect_filled(inner, 10.0, BG_HOVER);
        }
        (inner, resp)
    }

    fn dm_sidebar(&mut self, ui: &mut egui::Ui) {
        Frame::new().inner_margin(Margin::symmetric(10, 6)).show(ui, |ui| {
            ui.set_height(42.0);
            ui.centered_and_justified(|ui| {
                if ui
                    .add(
                        egui::Button::new(RichText::new("ค้นหาหรือเริ่มแชทใหม่").color(MUTED).size(13.0))
                            .fill(BG_INPUT)
                            .stroke(Stroke::new(1.0_f32, GLASS_BORDER))
                            .corner_radius(10),
                    )
                    .clicked()
                {
                    self.modal = Some(Modal::NewDm { filter: String::new() });
                }
            });
        });
        let r = ui.max_rect();
        ui.painter().hline(r.x_range(), r.top() + 54.0, Stroke::new(1.0_f32, GLASS_BORDER));
        ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
            ui.add_space(8.0);
            let (row, resp) = Self::row_bg(ui, 40.0, self.current_channel.is_none());
            ui.painter().text(
                pos2(row.left() + 14.0, row.center().y),
                Align2::LEFT_CENTER,
                ic(Icon::Users),
                FontId::new(17.0, icon_font()),
                TEXT,
            );
            ui.painter().text(
                pos2(row.left() + 42.0, row.center().y),
                Align2::LEFT_CENTER,
                "ผู้คน",
                FontId::proportional(15.0),
                TEXT_BRIGHT,
            );
            if resp.clicked() {
                self.current_channel = None;
                self.last_dm = None;
            }
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                ui.add_space(16.0);
                section_label(ui, "ข้อความส่วนตัว");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add_space(12.0);
                    if icon_button(ui, Icon::Plus, "สร้างแชทใหม่", MUTED).clicked() {
                        self.modal = Some(Modal::NewDm { filter: String::new() });
                    }
                });
            });
            ui.add_space(4.0);
            let mut dms: Vec<(i64, UserId)> = self.dms.iter().map(|d| (d.channel_id, self.dm_partner(d))).collect();
            dms.sort_by_key(|(c, _)| -self.dm_last_activity.get(c).copied().unwrap_or(0));
            for (cid, uid) in dms {
                let selected = self.current_channel == Some(cid);
                let unread = self.unread.contains(&cid);
                let (row, resp) = Self::row_bg(ui, 44.0, selected);
                let av = Rect::from_center_size(pos2(row.left() + 22.0, row.center().y), vec2(32.0, 32.0));
                paint_avatar(
                    ui.painter(),
                    av,
                    &self.user_name(uid),
                    self.user_color(uid),
                    AvatarOpts { status: Some(self.status_of(uid)), speaking: false, ring_bg: GLASS_RING },
                );
                let name_col =
                    if selected || (unread && self.settings.show_unread_badges) { TEXT_BRIGHT } else { MUTED };
                let cs = if self.settings.show_member_status {
                    self.users.get(&uid).map(|u| u.custom_status.clone()).unwrap_or_default()
                } else {
                    String::new()
                };
                let y = if cs.is_empty() { row.center().y } else { row.center().y - 8.0 };
                ui.painter().text(
                    pos2(row.left() + 46.0, y),
                    Align2::LEFT_CENTER,
                    self.user_name(uid),
                    FontId::proportional(15.0),
                    name_col,
                );
                if !cs.is_empty() {
                    ui.painter().text(
                        pos2(row.left() + 46.0, row.center().y + 9.0),
                        Align2::LEFT_CENTER,
                        cs,
                        FontId::proportional(11.5),
                        MUTED,
                    );
                }
                if self.settings.show_unread_badges {
                    if let Some(n) = self.mention_counts.get(&cid).copied().filter(|n| *n > 0) {
                        badge(ui.painter(), pos2(row.right() - 16.0, row.center().y), n);
                    }
                }
                if resp.clicked() {
                    self.open_channel(cid);
                }
            }
        });
    }

    fn server_sidebar(&mut self, ui: &mut egui::Ui, sid: i64) {
        let Some(server) = self.server(sid).cloned() else { return };
        let role = self.my_role(sid).unwrap_or(Role::Member);
        if let Some(r) = self.sidebar_header(ui, &server.name, true) {
            if r.clicked() {
                self.server_menu_open = !self.server_menu_open;
            }
        }
        if self.server_menu_open {
            glass_float_frame(12, Margin::same(6)).outer_margin(Margin::same(8)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                let item = |ui: &mut egui::Ui, icon: Icon, text: &str, color: Color32| {
                    ui.add_sized(
                        [ui.available_width(), 32.0],
                        egui::Button::new(RichText::new(format!("{}  {text}", ic(icon))).color(color)).frame(false),
                    )
                    .clicked()
                };
                if item(ui, Icon::UserPlus, "ชวนเพื่อน", LINK) {
                    self.modal = Some(Modal::Invite { server_id: sid, code: None });
                    self.send(ClientMsg::CreateInvite { server_id: sid });
                    self.server_menu_open = false;
                }
                if role >= Role::Admin {
                    if item(ui, Icon::Settings, "ตั้งค่าเซิร์ฟเวอร์", TEXT) {
                        self.modal = Some(Modal::ServerSettings { server_id: sid, name: server.name.clone() });
                        self.server_menu_open = false;
                    }
                    if item(ui, Icon::Hash, "สร้างห้อง", TEXT) {
                        self.modal = Some(Modal::CreateChannel {
                            server_id: sid,
                            name: String::new(),
                            topic: String::new(),
                            kind: ChannelKind::Text,
                        });
                        self.server_menu_open = false;
                    }
                }
                if role == Role::Owner {
                    if item(ui, Icon::Trash2, "ลบเซิร์ฟเวอร์", RED) {
                        self.modal = Some(Modal::Confirm {
                            title: format!("ลบเซิร์ฟเวอร์ '{}'", server.name),
                            body: "ลบเซิร์ฟเวอร์นี้ถาวร ข้อความทั้งหมดจะหายไป และไม่สามารถกู้คืนได้".into(),
                            action: ClientMsg::DeleteServer { server_id: sid },
                        });
                        self.server_menu_open = false;
                    }
                } else if item(ui, Icon::LogOut, "ออกจากเซิร์ฟเวอร์", RED) {
                    self.modal = Some(Modal::Confirm {
                        title: format!("ออกจากเซิร์ฟเวอร์ '{}'", server.name),
                        body: "คุณจะออกจากเซิร์ฟเวอร์นี้ (สามารถกลับเข้ามาได้ด้วยโค้ดเชิญ)".into(),
                        action: ClientMsg::LeaveServer { server_id: sid },
                    });
                    self.server_menu_open = false;
                }
            });
        }

        ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
            for kind in [ChannelKind::Text, ChannelKind::Voice] {
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    ui.add_space(16.0);
                    section_label(
                        ui,
                        if kind == ChannelKind::Text {
                            "ห้องข้อความ"
                        } else {
                            "ห้องเสียง"
                        },
                    );
                    if role >= Role::Admin {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.add_space(12.0);
                            if icon_button(ui, Icon::Plus, "สร้างห้อง", MUTED).clicked() {
                                self.modal = Some(Modal::CreateChannel {
                                    server_id: sid,
                                    name: String::new(),
                                    topic: String::new(),
                                    kind,
                                });
                            }
                        });
                    }
                });
                ui.add_space(4.0);
                for ch in server.channels.iter().filter(|c| c.kind == kind) {
                    let selected = self.current_channel == Some(ch.id)
                        || (kind == ChannelKind::Voice && self.voice_channel == Some(ch.id));
                    let unread = self.unread.contains(&ch.id);
                    let (row, resp) = Self::row_bg(ui, 36.0, selected);
                    let p = ui.painter();
                    let icon = if kind == ChannelKind::Text { Icon::Hash } else { Icon::Volume2 };
                    p.text(
                        pos2(row.left() + 12.0, row.center().y),
                        Align2::LEFT_CENTER,
                        ic(icon),
                        FontId::new(15.5, icon_font()),
                        MUTED,
                    );
                    let col =
                        if selected || (unread && self.settings.show_unread_badges) { TEXT_BRIGHT } else { MUTED };
                    p.text(
                        pos2(row.left() + 34.0, row.center().y),
                        Align2::LEFT_CENTER,
                        &ch.name,
                        FontId::proportional(15.0),
                        col,
                    );
                    if self.settings.show_unread_badges {
                        if unread && !selected {
                            p.rect_filled(
                                Rect::from_center_size(pos2(row.left() - 6.0, row.center().y), vec2(6.0, 6.0)),
                                3.0,
                                TEXT_BRIGHT,
                            );
                        }
                        if let Some(n) = self.mention_counts.get(&ch.id).copied().filter(|n| *n > 0) {
                            badge(p, pos2(row.right() - 16.0, row.center().y), n);
                        }
                    }
                    if resp.clicked() {
                        self.open_channel(ch.id);
                    }
                    if role >= Role::Admin {
                        let ch2 = ch.clone();
                        resp.context_menu(|ui| {
                            if ui.button(format!("{}  แก้ไขห้อง", ic(Icon::Pencil))).clicked() {
                                self.modal = Some(Modal::EditChannel {
                                    channel_id: ch2.id,
                                    name: ch2.name.clone(),
                                    topic: ch2.topic.clone(),
                                });
                                ui.close();
                            }
                            if ui.button(RichText::new(format!("{}  ลบห้อง", ic(Icon::Trash2))).color(RED)).clicked()
                            {
                                self.modal = Some(Modal::Confirm {
                                    title: format!("ลบห้อง '{}'", ch2.name),
                                    body: "ลบห้องนี้และข้อความทั้งหมดถาวร?".into(),
                                    action: ClientMsg::DeleteChannel { channel_id: ch2.id },
                                });
                                ui.close();
                            }
                        });
                    }
                    // voice participants
                    if kind == ChannelKind::Voice {
                        let members = self.voice_states.get(&ch.id).cloned().unwrap_or_default();
                        for vm in members {
                            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
                            let av = Rect::from_center_size(pos2(r.left() + 48.0, r.center().y), vec2(22.0, 22.0));
                            let speaking = self.is_speaking(vm.user_id) && !vm.muted;
                            paint_avatar(
                                ui.painter(),
                                av,
                                &self.user_name(vm.user_id),
                                self.user_color(vm.user_id),
                                AvatarOpts { status: None, speaking, ring_bg: GLASS_RING },
                            );
                            ui.painter().text(
                                pos2(r.left() + 66.0, r.center().y),
                                Align2::LEFT_CENTER,
                                self.user_name(vm.user_id),
                                FontId::proportional(14.0),
                                if speaking { TEXT_BRIGHT } else { MUTED },
                            );
                            let mut x = r.right() - 18.0;
                            if vm.deafened {
                                ui.painter().text(
                                    pos2(x, r.center().y),
                                    Align2::CENTER_CENTER,
                                    ic(Icon::HeadphoneOff),
                                    FontId::new(13.0, icon_font()),
                                    RED,
                                );
                                x -= 18.0;
                            }
                            if vm.muted {
                                ui.painter().text(
                                    pos2(x, r.center().y),
                                    Align2::CENTER_CENTER,
                                    ic(Icon::MicOff),
                                    FontId::new(13.0, icon_font()),
                                    RED,
                                );
                            }
                            if resp.clicked() {
                                self.profile_popup = Some((vm.user_id, r.left_center() + vec2(200.0, 0.0)));
                            }
                        }
                    }
                }
            }
            ui.add_space(12.0);
        });
    }

    fn voice_panel(&mut self, ui: &mut egui::Ui) {
        let Some(vc) = self.voice_channel else { return };
        let (cname, sname) = match self.channel(vc) {
            Some(c) => {
                (c.name.clone(), c.server_id.and_then(|s| self.server(s)).map(|s| s.name.clone()).unwrap_or_default())
            }
            None => ("?".into(), String::new()),
        };
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                let level = self.voice.as_ref().map(|v| v.ctl.level()).unwrap_or(0.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    ui.label(icon_rt(Icon::Volume2, 13.0, GREEN));
                    ui.label(RichText::new("เชื่อมต่อห้องเสียงแล้ว").color(GREEN).family(bold()).size(13.0));
                });
                ui.label(RichText::new(format!("{cname} / {sname}")).color(MUTED).size(12.0));
                // tiny mic meter
                let (r, _) = ui.allocate_exact_size(vec2(120.0, 3.0), Sense::hover());
                ui.painter().rect_filled(r, 1.5, BG_INPUT);
                let w = (level * 8.0).clamp(0.0, 1.0) * r.width();
                ui.painter().rect_filled(
                    Rect::from_min_size(r.min, vec2(w, 3.0)),
                    1.5,
                    if self.muted { MUTED } else { GREEN },
                );
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if icon_button(ui, Icon::PhoneOff, "วางสาย", RED).clicked() {
                    self.leave_voice();
                }
            });
        });
    }

    fn user_panel(&mut self, ui: &mut egui::Ui) {
        let Some(me) = self.me.clone() else { return };
        ui.horizontal(|ui| {
            ui.set_height(40.0);
            let r = avatar(
                ui,
                &self.user_name(me.id),
                me.color,
                34.0,
                AvatarOpts {
                    status: Some(self.status_of(me.id)),
                    speaking: self.is_speaking(me.id),
                    ring_bg: GLASS_RING,
                },
            );
            if r.on_hover_text("ตั้งสถานะ").clicked() {
                self.status_menu_open = true;
            }
            ui.vertical(|ui| {
                ui.add_space(2.0);
                ui.label(RichText::new(self.user_name(me.id)).family(bold()).color(TEXT_BRIGHT).size(14.0));
                let sub = if !self.connected {
                    "กำลังเชื่อมต่อใหม่…".to_string()
                } else if !me.custom_status.is_empty() {
                    me.custom_status.clone()
                } else {
                    self.my_status.label().to_string()
                };
                ui.label(RichText::new(sub).small().color(MUTED));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                if icon_button(ui, Icon::Settings, "ตั้งค่าผู้ใช้ (⌘,)", TEXT).clicked() {
                    self.open_settings(SettingsTab::Account);
                }
                if icon_button(
                    ui,
                    if self.deafened { Icon::HeadphoneOff } else { Icon::Headphones },
                    if self.deafened {
                        "เปิดเสียงลำโพง"
                    } else {
                        "ปิดเสียงลำโพง"
                    },
                    if self.deafened { RED } else { TEXT },
                )
                .clicked()
                {
                    self.deafened = !self.deafened;
                    self.apply_voice_flags();
                }
                let mic = if self.muted || self.deafened { Icon::MicOff } else { Icon::Mic };
                if icon_button(
                    ui,
                    mic,
                    if self.muted { "เปิดไมค์" } else { "ปิดไมค์" },
                    if self.muted || self.deafened { RED } else { TEXT },
                )
                .clicked()
                {
                    self.muted = !self.muted;
                    if !self.muted {
                        self.deafened = false;
                    }
                    self.apply_voice_flags();
                }
            });
        });
    }

    // ================================================================ chat

    fn chat_header(&mut self, ui: &mut egui::Ui, ch: i64) {
        let dm_partner = self.dm(ch).map(|d| self.dm_partner(d));
        let topic = self.channel(ch).map(|c| c.topic.clone()).unwrap_or_default();
        ui.horizontal_centered(|ui| {
            match dm_partner {
                Some(uid) => {
                    avatar(
                        ui,
                        &self.user_name(uid),
                        self.user_color(uid),
                        24.0,
                        AvatarOpts { status: Some(self.status_of(uid)), speaking: false, ring_bg: GLASS_RING },
                    );
                    ui.label(RichText::new(self.user_name(uid)).family(bold()).size(16.0).color(TEXT_BRIGHT));
                    let cs = self.users.get(&uid).map(|u| u.custom_status.clone()).unwrap_or_default();
                    if !cs.is_empty() {
                        ui.separator();
                        ui.label(RichText::new(cs).color(MUTED));
                    }
                }
                None => {
                    ui.label(RichText::new("#").size(22.0).color(MUTED));
                    let name = self.channel(ch).map(|c| c.name.clone()).unwrap_or_default();
                    ui.label(RichText::new(name).family(bold()).size(16.0).color(TEXT_BRIGHT));
                    if !topic.is_empty() {
                        ui.separator();
                        ui.add(egui::Label::new(RichText::new(&topic).color(MUTED)).truncate());
                    }
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                // search
                let r = ui.add(
                    TextEdit::singleline(&mut self.search_query)
                        .desired_width(175.0)
                        .hint_text(format!("{}  ค้นหาข้อความ", ic(Icon::Search)))
                        .margin(vec2(8.0, 5.0)),
                );
                if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && !self.search_query.trim().is_empty() {
                    let server_id = self.channel(ch).and_then(|c| c.server_id);
                    self.send(ClientMsg::Search {
                        server_id,
                        channel_id: if server_id.is_none() { Some(ch) } else { None },
                        query: self.search_query.clone(),
                    });
                }
                if icon_button(
                    ui,
                    Icon::Users,
                    if dm_partner.is_some() {
                        "ซ่อน/แสดงโปรไฟล์"
                    } else {
                        "ซ่อน/แสดงรายชื่อสมาชิก"
                    },
                    if self.show_members { TEXT_BRIGHT } else { MUTED },
                )
                .clicked()
                {
                    self.show_members = !self.show_members;
                }
                if icon_button(ui, Icon::Pin, "ข้อความที่ปักหมุด", if self.pins.is_some() { TEXT_BRIGHT } else { MUTED })
                    .clicked()
                {
                    if self.pins.is_some() {
                        self.pins = None;
                    } else {
                        self.send(ClientMsg::FetchPins { channel_id: ch });
                        self.pins = Some((ch, vec![]));
                    }
                }
                if !self.connected {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;
                        ui.label(icon_rt(Icon::WifiOff, 14.0, RED));
                        ui.label(RichText::new("กำลังเชื่อมต่อใหม่…").color(RED));
                    });
                }
            });
        });
    }

    fn can_moderate(&self, ch: i64) -> bool {
        match self.channel(ch).and_then(|c| c.server_id) {
            Some(sid) => self.my_role(sid).is_some_and(|r| r >= Role::Admin),
            None => true, // DMs: both sides may pin
        }
    }

    fn message_list(&mut self, ui: &mut egui::Ui, ch: i64) {
        let me = self.my_id();
        let my_username = self.me.as_ref().map(|m| m.username.clone()).unwrap_or_default();
        let title = self.channel_title(ch);
        let is_dm = self.dm(ch).is_some();
        let can_mod = self.can_moderate(ch);
        let server_id = self.channel(ch).and_then(|c| c.server_id);
        let (msgs, has_more, loading_older, loaded) = match self.messages.get(&ch) {
            Some(cm) => (cm.list.clone(), cm.has_more, cm.loading_older, true),
            None => (vec![], false, false, false),
        };
        let mention_map = self.mention_map();
        let mctx = MentionCtx { users: &mention_map, my_id: me };
        // Keep snapping to the newest message for a few frames, so content that
        // grows right after (e.g. images finishing loading) can't push it off-screen.
        if std::mem::take(&mut self.scroll_to_bottom) {
            self.scroll_frames = 8;
        }
        let stick = self.scroll_frames > 0;
        if stick {
            self.scroll_frames -= 1;
            ui.ctx().request_repaint();
        }

        let sa = ScrollArea::vertical().id_salt(("messages", ch)).auto_shrink([false; 2]).stick_to_bottom(true);
        let mut action: Option<ClientMsg> = None;
        let mut start_edit: Option<(i64, String)> = None;
        let mut cancel_edit = false;
        let mut reply: Option<ChatMessage> = None;
        let mut profile: Option<(UserId, egui::Pos2)> = None;
        let mut react_picker: Option<(i64, egui::Pos2)> = None;
        let mut load_older = false;

        sa.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add_space(16.0);
            if !loaded {
                ui.horizontal(|ui| {
                    ui.add_space(16.0);
                    ui.spinner();
                });
                return;
            }
            if has_more {
                ui.vertical_centered(|ui| {
                    if loading_older {
                        ui.spinner();
                    } else if ui.button(format!("{}  โหลดข้อความเก่ากว่า", ic(Icon::ArrowUp))).clicked()
                    {
                        load_older = true;
                    }
                });
            } else {
                Frame::new().inner_margin(Margin::symmetric(16, 8)).show(ui, |ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(68.0, 68.0), Sense::hover());
                    ui.painter().circle_filled(r.center(), 34.0, BG_INPUT);
                    ui.painter().circle_stroke(r.center(), 34.0, Stroke::new(1.0_f32, GLASS_BORDER_STRONG));
                    ui.painter().text(
                        r.center(),
                        Align2::CENTER_CENTER,
                        if is_dm { "@" } else { "#" },
                        FontId::proportional(40.0),
                        TEXT_BRIGHT,
                    );
                    if is_dm {
                        ui.label(
                            RichText::new(title.trim_start_matches('@')).size(28.0).family(bold()).color(TEXT_BRIGHT),
                        );
                        ui.label(RichText::new(format!("นี่คือจุดเริ่มต้นของแชทส่วนตัวกับ {title}")).color(MUTED));
                    } else {
                        ui.label(
                            RichText::new(format!("ยินดีต้อนรับสู่ {title}!")).size(28.0).family(bold()).color(TEXT_BRIGHT),
                        );
                        ui.label(RichText::new(format!("นี่คือจุดเริ่มต้นของห้อง {title}")).color(MUTED));
                    }
                });
            }
            ui.add_space(8.0);

            let mut prev: Option<&ChatMessage> = None;
            let mut prev_day = None;
            for m in &msgs {
                // date divider
                let day = chrono::DateTime::from_timestamp(m.timestamp, 0)
                    .map(|d| d.with_timezone(&chrono::Local).date_naive());
                if day != prev_day {
                    if let Some(d) = day {
                        ui.add_space(10.0);
                        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
                        ui.painter().hline(
                            (r.left() + 16.0)..=(r.right() - 16.0),
                            r.center().y,
                            Stroke::new(1.0_f32, GLASS_BORDER),
                        );
                        let label = thai_date(d);
                        let g = ui.painter().layout_no_wrap(label.clone(), FontId::proportional(11.5), MUTED);
                        let bg = Rect::from_center_size(r.center(), g.size() + vec2(18.0, 6.0));
                        ui.painter().rect_filled(bg, 10.0, BG_FLOAT);
                        ui.painter().rect_stroke(
                            bg,
                            10.0,
                            Stroke::new(1.0_f32, GLASS_BORDER),
                            egui::StrokeKind::Inside,
                        );
                        ui.painter().text(r.center(), Align2::CENTER_CENTER, label, FontId::proportional(11.5), MUTED);
                    }
                    prev_day = day;
                    prev = None;
                }
                let compact = self.settings.compact_mode;
                let font_size = self.settings.chat_font_size;
                let use_24h = self.settings.use_24h_time;
                let accent = self.accent();
                let grouped = !compact
                    && m.reply_to.is_none()
                    && prev.is_some_and(|p| p.author_id == m.author_id && m.timestamp - p.timestamp < 420);
                if !grouped {
                    ui.add_space(if compact { 3.0 } else { 12.0 });
                }
                let bg_idx = ui.painter().add(Shape::Noop);
                let top = ui.cursor().top();
                let is_mine = m.author_id == me;
                let editing_this = self.editing.as_ref().is_some_and(|(id, _)| *id == m.id);
                let mentioned = markdown::mentions(&m.content, &my_username)
                    || m.reply_to.as_ref().is_some_and(|r| r.author_id == me && m.author_id != me);

                // reply preview line
                if self.settings.show_reply_preview {
                    if let Some(rp) = &m.reply_to {
                        ui.horizontal(|ui| {
                            ui.add_space(if compact { 16.0 } else { 36.0 });
                            ui.label(icon_rt(Icon::Reply, 13.0, MUTED));
                            avatar(
                                ui,
                                &self.user_name(rp.author_id),
                                self.user_color(rp.author_id),
                                16.0,
                                ring(GLASS_RING),
                            );
                            ui.label(
                                RichText::new(format!("@{}", self.user_name(rp.author_id)))
                                    .color(rgb(self.user_color(rp.author_id)))
                                    .size(13.0),
                            );
                            let snippet: String = rp.content.chars().take(80).collect();
                            ui.add(
                                egui::Label::new(
                                    RichText::new(if snippet.is_empty() {
                                        format!("{}  ไฟล์แนบ", ic(Icon::Paperclip))
                                    } else {
                                        snippet
                                    })
                                    .color(MUTED)
                                    .size(13.0),
                                )
                                .truncate(),
                            );
                        });
                    }
                }

                ui.horizontal_top(|ui| {
                    ui.add_space(16.0);
                    if compact {
                        ui.label(RichText::new(short_time_with(m.timestamp, use_24h)).size(11.0).color(MUTED));
                        ui.add_space(6.0);
                    } else if grouped {
                        let (r, _) = ui.allocate_exact_size(vec2(40.0, 20.0), Sense::hover());
                        if ui.rect_contains_pointer(Rect::from_min_max(
                            pos2(ui.max_rect().left(), r.top()),
                            pos2(ui.max_rect().right(), r.bottom() + 4.0),
                        )) {
                            ui.painter().text(
                                r.center(),
                                Align2::CENTER_CENTER,
                                short_time_with(m.timestamp, use_24h),
                                FontId::proportional(10.5),
                                MUTED,
                            );
                        }
                        ui.add_space(14.0);
                    } else {
                        let r = avatar(
                            ui,
                            &self.user_name(m.author_id),
                            self.user_color(m.author_id),
                            40.0,
                            ring(GLASS_RING),
                        );
                        if r.clicked() {
                            profile = Some((m.author_id, r.rect.right_top() + vec2(8.0, 0.0)));
                        }
                        ui.add_space(14.0);
                    }
                    ui.vertical(|ui| {
                        ui.set_max_width(ui.available_width() - 16.0);
                        if !grouped {
                            ui.horizontal(|ui| {
                                let name = self.user_name(m.author_id);
                                let r = ui.add(
                                    egui::Label::new(
                                        RichText::new(&name)
                                            .family(bold())
                                            .size(font_size)
                                            .color(rgb(self.user_color(m.author_id))),
                                    )
                                    .sense(Sense::click()),
                                );
                                if r.clicked() {
                                    profile = Some((m.author_id, r.rect.right_top() + vec2(8.0, 0.0)));
                                }
                                if self.settings.show_role_badges {
                                    if let Some(sid) = server_id {
                                        match self.role_in(sid, m.author_id) {
                                            Some(Role::Owner) => {
                                                ui.label(icon_rt(Icon::Crown, 13.0, YELLOW))
                                                    .on_hover_text("เจ้าของเซิร์ฟเวอร์");
                                            }
                                            Some(Role::Admin) => {
                                                ui.label(
                                                    RichText::new("ผู้ดูแล")
                                                        .size(10.0)
                                                        .family(bold())
                                                        .color(Color32::WHITE)
                                                        .background_color(accent),
                                                );
                                            }
                                            _ => {}
                                        }
                                    }
                                }
                                if !compact {
                                    ui.label(
                                        RichText::new(format_time_with(m.timestamp, use_24h)).size(11.5).color(MUTED),
                                    );
                                }
                                if m.pinned {
                                    ui.label(icon_rt(Icon::Pin, 12.0, MUTED)).on_hover_text("ปักหมุดแล้ว");
                                }
                            });
                        }
                        if editing_this {
                            let (_, buf) = self.editing.as_mut().unwrap();
                            let r = ui.add(TextEdit::multiline(buf).desired_rows(1).desired_width(f32::INFINITY));
                            r.request_focus();
                            ui.label(RichText::new("กด Esc เพื่อยกเลิก • กด Enter เพื่อบันทึก").size(11.0).color(MUTED));
                            if ui.input(|i| i.key_pressed(Key::Escape)) {
                                cancel_edit = true;
                            } else if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
                                action =
                                    Some(ClientMsg::EditMessage { message_id: m.id, content: buf.trim().to_string() });
                                cancel_edit = true;
                            }
                        } else if !m.content.is_empty() {
                            if let Some(uid) = markdown::render(ui, &m.content, &mctx, font_size) {
                                profile = Some((uid, ui.ctx().pointer_latest_pos().unwrap_or_default()));
                            }
                            if m.edited {
                                ui.label(RichText::new("(แก้ไขแล้ว)").size(10.5).color(MUTED));
                            }
                        }
                        if let Some(a) = &m.attachment {
                            self.attachment_ui(ui, a);
                        }
                        if !m.reactions.is_empty() {
                            ui.add_space(2.0);
                            ui.horizontal_wrapped(|ui| {
                                for r in &m.reactions {
                                    let mine = r.user_ids.contains(&me);
                                    let names: Vec<String> = r.user_ids.iter().map(|u| self.user_name(*u)).collect();
                                    let btn = egui::Button::new(
                                        RichText::new(format!("{} {}", r.emoji, r.user_ids.len()))
                                            .size(14.0)
                                            .color(if mine { TEXT_BRIGHT } else { TEXT }),
                                    )
                                    .fill(if mine { accent.gamma_multiply(0.32) } else { BG_INPUT })
                                    .stroke(Stroke::new(1.0_f32, if mine { accent } else { GLASS_BORDER }))
                                    .corner_radius(10);
                                    if ui.add(btn).on_hover_text(names.join(", ")).clicked() {
                                        action = Some(ClientMsg::React { message_id: m.id, emoji: r.emoji.clone() });
                                    }
                                }
                                let r = ui.add(
                                    egui::Button::new(icon_rt(Icon::SmilePlus, 14.0, MUTED))
                                        .fill(BG_INPUT)
                                        .stroke(Stroke::new(1.0_f32, GLASS_BORDER))
                                        .corner_radius(10),
                                );
                                if r.clicked() {
                                    react_picker = Some((m.id, r.rect.left_top()));
                                }
                            });
                        }
                    });
                });
                ui.add_space(2.0);

                let full = Rect::from_min_max(
                    pos2(ui.max_rect().left() + 6.0, top - 2.0),
                    pos2(ui.max_rect().right() - 6.0, ui.cursor().top()),
                );
                let hovered = ui.rect_contains_pointer(full) && !editing_this;
                if mentioned {
                    ui.painter().set(
                        bg_idx,
                        Shape::Vec(vec![
                            Shape::rect_filled(full, 8.0, MENTION_BG),
                            Shape::rect_filled(
                                Rect::from_min_size(full.min, vec2(3.0, full.height())),
                                2.0,
                                MENTION_BAR,
                            ),
                        ]),
                    );
                } else if hovered {
                    ui.painter().set(bg_idx, Shape::rect_filled(full, 8.0, BG_HOVER));
                }
                if hovered {
                    // floating glass action bar
                    #[derive(Clone, Copy, PartialEq)]
                    enum MsgAct {
                        React,
                        Reply,
                        Edit,
                        Pin,
                        Delete,
                    }
                    let mut buttons: Vec<(Icon, &str, MsgAct)> =
                        vec![(Icon::SmilePlus, "เพิ่มรีแอคชัน", MsgAct::React), (Icon::Reply, "ตอบกลับ", MsgAct::Reply)];
                    if is_mine {
                        buttons.push((Icon::Pencil, "แก้ไข", MsgAct::Edit));
                    }
                    if can_mod {
                        buttons.push((
                            if m.pinned { Icon::PinOff } else { Icon::Pin },
                            if m.pinned { "ถอดหมุด" } else { "ปักหมุด" },
                            MsgAct::Pin,
                        ));
                    }
                    if is_mine || (can_mod && !is_dm) {
                        buttons.push((Icon::Trash2, "ลบ", MsgAct::Delete));
                    }
                    let w = 34.0 * buttons.len() as f32 + 8.0;
                    let bar = Rect::from_min_size(pos2(full.right() - w - 16.0, full.top() - 14.0), vec2(w, 32.0));
                    ui.painter().rect_filled(bar, 10.0, BG_FLOAT);
                    ui.painter().rect_stroke(
                        bar,
                        10.0,
                        Stroke::new(1.0_f32, GLASS_BORDER_STRONG),
                        egui::StrokeKind::Inside,
                    );
                    for (i, (icon, tip, act)) in buttons.iter().enumerate() {
                        let br = Rect::from_min_size(
                            pos2(bar.left() + 4.0 + 34.0 * i as f32, bar.top() + 3.0),
                            vec2(32.0, 26.0),
                        );
                        let resp = ui.interact(br, Id::unique(("msgbtn", m.id, i)), Sense::click());
                        if resp.hovered() {
                            ui.painter().rect_filled(br, 6.0, BG_SELECTED);
                        }
                        let col = if *act == MsgAct::Delete { RED } else { TEXT };
                        ui.painter().text(
                            br.center(),
                            Align2::CENTER_CENTER,
                            ic(*icon),
                            FontId::new(15.5, icon_font()),
                            col,
                        );
                        let resp = resp.on_hover_text(*tip);
                        if resp.clicked() {
                            match act {
                                MsgAct::React => react_picker = Some((m.id, br.left_bottom())),
                                MsgAct::Reply => reply = Some(m.clone()),
                                MsgAct::Edit => start_edit = Some((m.id, m.content.clone())),
                                MsgAct::Pin => {
                                    action = Some(ClientMsg::SetPinned { message_id: m.id, pinned: !m.pinned })
                                }
                                MsgAct::Delete => action = Some(ClientMsg::DeleteMessage { message_id: m.id }),
                            }
                        }
                    }
                }
                prev = Some(m);
            }
            ui.add_space(16.0);
            if stick {
                ui.scroll_to_cursor(Some(Align::BOTTOM));
            }
        });

        if load_older {
            self.load_older(ch);
        }
        if let Some(a) = action {
            self.send(a);
        }
        if cancel_edit {
            self.editing = None;
            self.focus_input = true;
        }
        if start_edit.is_some() {
            self.editing = start_edit;
        }
        if let Some(r) = reply {
            self.reply_to = Some(r);
            self.focus_input = true;
        }
        if let Some(p) = profile {
            self.profile_popup = Some(p);
        }
        if let Some((id, pos)) = react_picker {
            self.emoji_picker = Some(EmojiTarget::Reaction(id));
            self.emoji_pos = pos;
        }
    }

    fn attachment_ui(&self, ui: &mut egui::Ui, a: &Attachment) {
        let url = a.url(&self.http_base);
        if a.is_image() && self.settings.auto_render_images {
            let img =
                egui::Image::new(url.clone()).max_size(vec2(420.0, 320.0)).corner_radius(12).sense(Sense::click());
            let r = ui.add(img).on_hover_text(format!("{} — คลิกเพื่อเปิด", a.filename));
            if r.clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(url));
            }
        } else {
            glass_frame(BG_SIDEBAR, 12, Margin::same(10)).show(ui, |ui| {
                ui.set_max_width(400.0);
                ui.horizontal(|ui| {
                    ui.label(icon_rt(Icon::FileText, 24.0, LINK));
                    ui.vertical(|ui| {
                        ui.hyperlink_to(RichText::new(&a.filename).color(LINK).size(15.0), &url);
                        ui.label(RichText::new(human_size(a.size)).color(MUTED).size(12.0));
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if icon_button(ui, Icon::Download, "ดาวน์โหลด", TEXT).clicked() {
                            ui.ctx().open_url(egui::OpenUrl::new_tab(url.clone()));
                        }
                    });
                });
            });
        }
    }

    fn composer(&mut self, ui: &mut egui::Ui, ch: i64) {
        let title = self.channel_title(ch);
        let input_id = Id::unique("chat_input");
        let has_focus = ui.memory(|m| m.has_focus(input_id));
        let send_now = has_focus
            && self.editing.is_none()
            && if self.settings.enter_to_send {
                ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter))
            } else {
                ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter))
            };

        // ↑ on empty input edits your last message
        if has_focus && self.input.is_empty() && ui.input(|i| i.key_pressed(Key::ArrowUp)) {
            let me = self.my_id();
            if let Some(m) = self.messages.get(&ch).and_then(|cm| cm.list.iter().rev().find(|m| m.author_id == me)) {
                self.editing = Some((m.id, m.content.clone()));
            }
        }
        if has_focus && ui.input(|i| i.key_pressed(Key::Escape)) {
            self.reply_to = None;
        }

        // @mention autocomplete
        let mention_prefix =
            self.input.rsplit(char::is_whitespace).next().filter(|w| w.starts_with('@')).map(|w| w[1..].to_lowercase());
        if let (Some(prefix), true) = (mention_prefix, has_focus) {
            let candidates: Vec<UserInfo> = self.mention_candidates(ch, &prefix);
            if !candidates.is_empty() {
                glass_float_frame(12, Margin::same(8)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    section_label(ui, "สมาชิก");
                    for u in candidates {
                        let r = ui.horizontal(|ui| {
                            avatar(ui, &self.user_name(u.id), u.color, 22.0, ring(GLASS_RING));
                            ui.label(RichText::new(self.user_name(u.id)).color(TEXT_BRIGHT));
                            ui.label(RichText::new(&u.username).color(MUTED).size(12.0));
                        });
                        let r = ui.interact(r.response.rect, Id::unique(("mention", u.id)), Sense::click());
                        if r.clicked() {
                            let cut = self.input.rfind('@').unwrap_or(self.input.len());
                            self.input.truncate(cut);
                            self.input.push_str(&format!("@{} ", u.username));
                            self.focus_input = true;
                        }
                    }
                });
                ui.add_space(4.0);
            }
        }

        // reply / attachment banners
        if let Some(r) = self.reply_to.clone() {
            glass_frame(BG_SIDEBAR, 12, Margin::symmetric(12, 6)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new("กำลังตอบกลับ").color(MUTED).size(13.0));
                    ui.label(RichText::new(self.user_name(r.author_id)).family(bold()).color(TEXT_BRIGHT).size(13.0));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if icon_button(ui, Icon::X, "ยกเลิกการตอบกลับ", MUTED).clicked()
                        {
                            self.reply_to = None;
                        }
                    });
                });
            });
            ui.add_space(4.0);
        }
        if let Some((name, bytes)) = &self.pending_file {
            let (name, size) = (name.clone(), bytes.len());
            glass_frame(BG_SIDEBAR, 12, Margin::symmetric(12, 8)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(icon_rt(Icon::Paperclip, 18.0, LINK));
                    ui.label(RichText::new(&name).color(TEXT_BRIGHT));
                    ui.label(RichText::new(human_size(size as i64)).color(MUTED).size(12.0));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if icon_button(ui, Icon::X, "นำไฟล์แนบออก", RED).clicked() {
                            self.pending_file = None;
                        }
                    });
                });
            });
            ui.add_space(4.0);
        }

        let mut click_send = false;
        Frame::new()
            .fill(BG_SIDEBAR)
            .corner_radius(14)
            .stroke(Stroke::new(1.0_f32, GLASS_BORDER_STRONG))
            .inner_margin(Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    if ui
                        .add(egui::Button::new(icon_rt(Icon::CirclePlus, 20.0, TEXT)).frame(false))
                        .on_hover_text("อัปโหลดไฟล์")
                        .clicked()
                    {
                        if let Some(path) = rfd::FileDialog::new().set_title("อัปโหลดไฟล์").pick_file()
                        {
                            self.attach_path(&path);
                        }
                    }
                    let before = self.input.clone();
                    let hint = if self.pending_file.is_some() {
                        "เพิ่มข้อความประกอบ (ไม่บังคับ)".to_string()
                    } else {
                        format!("ส่งข้อความถึง {title}")
                    };
                    let r = ui.add(
                        TextEdit::multiline(&mut self.input)
                            .id(input_id)
                            .frame(Frame::NONE)
                            .desired_rows(1)
                            .desired_width((ui.available_width() - 34.0).max(80.0))
                            .font(FontId::proportional(15.5))
                            .hint_text(hint),
                    );
                    if icon_button(
                        ui,
                        Icon::SendHorizontal,
                        "ส่งข้อความ",
                        if self.input.trim().is_empty() && self.pending_file.is_none() { MUTED } else { self.accent() },
                    )
                    .clicked()
                    {
                        click_send = true;
                    }
                    if std::mem::take(&mut self.focus_input)
                        || (self.editing.is_none() && self.modal.is_none() && !ui.memory(|m| m.focused().is_some()))
                    {
                        r.request_focus();
                    }
                    if self.settings.send_typing && self.input != before && !self.input.trim().is_empty() {
                        let due = self.last_typing_sent.is_none_or(|t| t.elapsed() > Duration::from_secs(3));
                        if due {
                            self.send(ClientMsg::Typing { channel_id: ch });
                            self.last_typing_sent = Some(std::time::Instant::now());
                        }
                    }
                });
            });

        if send_now || click_send {
            self.send_current();
        }

        // typing indicator
        let me = self.my_id();
        let typers: Vec<String> = self
            .typing
            .get(&ch)
            .map(|t| t.keys().filter(|u| **u != me).map(|u| self.user_name(*u)).collect())
            .unwrap_or_default();
        let text = match typers.len() {
            0 => " ".to_string(),
            1 => format!("{} กำลังพิมพ์…", typers[0]),
            2 => format!("{} และ {} กำลังพิมพ์…", typers[0], typers[1]),
            _ => "หลายคนกำลังพิมพ์…".into(),
        };
        ui.label(RichText::new(text).size(12.0).family(bold()).color(TEXT));
    }

    fn mention_candidates(&self, ch: i64, prefix: &str) -> Vec<UserInfo> {
        let ids: Vec<UserId> = match self.channel(ch).and_then(|c| c.server_id).and_then(|s| self.server(s)) {
            Some(s) => s.members.iter().map(|m| m.user_id).collect(),
            None => self.dm(ch).map(|d| d.user_ids.clone()).unwrap_or_default(),
        };
        let mut v: Vec<UserInfo> = ids
            .into_iter()
            .filter_map(|id| self.users.get(&id).cloned())
            .filter(|u| {
                u.username.to_lowercase().starts_with(prefix) || u.display_name.to_lowercase().starts_with(prefix)
            })
            .collect();
        v.sort_by_key(|u| u.username.to_lowercase());
        v.truncate(6);
        v
    }

    // ================================================================ right panels

    fn member_row(&mut self, ui: &mut egui::Ui, uid: UserId, crown: bool) {
        let status = self.status_of(uid);
        let offline = status == Status::Offline;
        let (row, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(row, 10.0, BG_HOVER);
        }
        let av = Rect::from_center_size(pos2(row.left() + 24.0, row.center().y), vec2(32.0, 32.0));
        let name = self.user_name(uid);
        let color = self.user_color(uid);
        let mut p = ui.painter().clone();
        if offline {
            p.multiply_opacity(0.35);
        }
        paint_avatar(
            &p,
            av,
            &name,
            color,
            AvatarOpts { status: Some(status), speaking: self.is_speaking(uid), ring_bg: GLASS_RING },
        );
        let cs = if self.settings.show_member_status {
            self.users.get(&uid).map(|u| u.custom_status.clone()).unwrap_or_default()
        } else {
            String::new()
        };
        let y = if cs.is_empty() || offline { row.center().y } else { row.center().y - 8.0 };
        let g = p.text(
            pos2(row.left() + 50.0, y),
            Align2::LEFT_CENTER,
            &name,
            FontId::proportional(15.0),
            if offline { MUTED } else { rgb(color) },
        );
        if crown && self.settings.show_role_badges {
            p.text(
                pos2(g.right() + 6.0, y),
                Align2::LEFT_CENTER,
                ic(Icon::Crown),
                FontId::new(13.0, icon_font()),
                YELLOW,
            );
        }
        if !cs.is_empty() && !offline {
            p.text(
                pos2(row.left() + 50.0, row.center().y + 9.0),
                Align2::LEFT_CENTER,
                cs,
                FontId::proportional(11.5),
                MUTED,
            );
        }
        if resp.clicked() {
            self.profile_popup = Some((uid, pos2(row.left() - 310.0, row.top())));
        }
    }

    fn member_list(&mut self, ui: &mut egui::Ui) {
        let Some(sid) = self.current_server_id() else { return };
        let Some(server) = self.server(sid).cloned() else { return };
        let mut admins = vec![];
        let mut online = vec![];
        let mut offline = vec![];
        for m in &server.members {
            let st = self.status_of(m.user_id);
            if st == Status::Offline {
                offline.push(m.clone());
            } else if m.role >= Role::Admin {
                admins.push(m.clone());
            } else {
                online.push(m.clone());
            }
        }
        let sort = |v: &mut Vec<MemberInfo>, app: &App| {
            v.sort_by_key(|m| (std::cmp::Reverse(m.role), app.user_name(m.user_id).to_lowercase()))
        };
        sort(&mut admins, self);
        sort(&mut online, self);
        sort(&mut offline, self);
        ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
            for (label, list) in [("ผู้ดูแล", admins), ("ออนไลน์", online), ("ออฟไลน์", offline)]
            {
                if list.is_empty() {
                    continue;
                }
                ui.add_space(10.0);
                section_label(ui, format!("{label} — {}", list.len()));
                ui.add_space(4.0);
                for m in list {
                    self.member_row(ui, m.user_id, m.role == Role::Owner);
                }
            }
        });
    }

    fn dm_profile_panel(&mut self, ui: &mut egui::Ui) {
        let Some(ch) = self.current_channel else { return };
        let Some(uid) = self.dm(ch).map(|d| self.dm_partner(d)) else { return };
        self.profile_card(ui, uid, None);
    }

    fn profile_card(&mut self, ui: &mut egui::Ui, uid: UserId, server_id: Option<i64>) {
        let Some(u) = self.users.get(&uid).cloned() else { return };
        let me = self.my_id();
        // banner
        let (banner, _) = ui.allocate_exact_size(vec2(ui.available_width(), 72.0), Sense::hover());
        ui.painter().rect_filled(
            banner,
            CornerRadius { nw: 14, ne: 14, sw: 0, se: 0 },
            rgb(u.color).gamma_multiply(0.75),
        );
        let av = Rect::from_center_size(pos2(banner.left() + 52.0, banner.bottom()), vec2(80.0, 80.0));
        ui.painter().circle_filled(av.center(), 46.0, GLASS_RING);
        paint_avatar(
            ui.painter(),
            av,
            &self.user_name(uid),
            u.color,
            AvatarOpts { status: Some(self.status_of(uid)), speaking: false, ring_bg: GLASS_RING },
        );
        ui.add_space(48.0);
        glass_frame(BG_USERBAR, 12, Margin::same(12)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(self.user_name(uid)).size(20.0).family(bold()).color(TEXT_BRIGHT));
            ui.label(RichText::new(&u.username).color(TEXT));
            if !u.custom_status.is_empty() {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    ui.label(icon_rt(Icon::MessageCircle, 13.0, MUTED));
                    ui.label(RichText::new(&u.custom_status).color(TEXT));
                });
            }
            ui.add_space(6.0);
            ui.separator();
            if !u.about.is_empty() {
                section_label(ui, "เกี่ยวกับฉัน");
                ui.label(RichText::new(&u.about).color(TEXT));
                ui.add_space(6.0);
            }
            section_label(ui, "สถานะ");
            ui.label(RichText::new(self.status_of(uid).label()).color(status_color(self.status_of(uid))));
            if let Some(sid) = server_id {
                if let Some(role) = self.role_in(sid, uid) {
                    ui.add_space(6.0);
                    section_label(ui, "บทบาท");
                    ui.label(RichText::new(role.label()).color(if role >= Role::Admin { ACCENT } else { TEXT }));
                }
            }
            ui.add_space(8.0);
            if uid != me
                && ui
                    .add_sized(
                        [ui.available_width(), 34.0],
                        egui::Button::new(
                            RichText::new(format!("{}  ส่งข้อความ", ic(Icon::MessageCircle)))
                                .color(Color32::WHITE)
                                .family(bold()),
                        )
                        .fill(ACCENT)
                        .stroke(Stroke::new(1.0_f32, GLASS_BORDER_STRONG))
                        .corner_radius(10),
                    )
                    .clicked()
            {
                self.send(ClientMsg::OpenDm { user_id: uid });
                self.profile_popup = None;
            }
            if let Some(sid) = server_id {
                let my_role = self.my_role(sid).unwrap_or(Role::Member);
                let their = self.role_in(sid, uid);
                if uid != me && my_role >= Role::Admin && their.is_some_and(|r| r < my_role) {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if my_role == Role::Owner {
                            let promote = their == Some(Role::Member);
                            if ui
                                .button(if promote {
                                    format!("{} ตั้งเป็นผู้ดูแล", ic(Icon::ArrowUp))
                                } else {
                                    format!("{} ถอดผู้ดูแล", ic(Icon::ArrowDown))
                                })
                                .clicked()
                            {
                                self.send(ClientMsg::SetRole {
                                    server_id: sid,
                                    user_id: uid,
                                    role: if promote { Role::Admin } else { Role::Member },
                                });
                            }
                        }
                        if ui.button(RichText::new("เตะออก").color(RED)).clicked() {
                            self.modal = Some(Modal::Confirm {
                                title: format!("เตะ {}", self.user_name(uid)),
                                body: "เตะออกจากเซิร์ฟเวอร์ (สามารถกลับเข้ามาได้ด้วยโค้ดเชิญใหม่)".into(),
                                action: ClientMsg::Kick { server_id: sid, user_id: uid },
                            });
                            self.profile_popup = None;
                        }
                        if ui.button(RichText::new("แบน").color(RED)).clicked() {
                            self.modal = Some(Modal::Confirm {
                                title: format!("แบน {}", self.user_name(uid)),
                                body: "แบนถาวร — จะไม่สามารถเข้าเซิร์ฟเวอร์นี้ได้อีก".into(),
                                action: ClientMsg::Ban { server_id: sid, user_id: uid },
                            });
                            self.profile_popup = None;
                        }
                    });
                }
            }
        });
    }

    fn search_panel(&mut self, ui: &mut egui::Ui) {
        let Some((query, results)) = self.search_results.clone() else { return };
        let mention_map = self.mention_map();
        let mctx = MentionCtx { users: &mention_map, my_id: self.my_id() };
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("พบ {} รายการสำหรับ \"{query}\"", results.len()))
                    .family(bold())
                    .color(TEXT_BRIGHT),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if icon_button(ui, Icon::X, "ปิดการค้นหา", MUTED).clicked() {
                    self.search_results = None;
                }
            });
        });
        ui.separator();
        let mut open = None;
        ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
            if results.is_empty() {
                ui.label(RichText::new("ไม่พบข้อความ").color(MUTED));
            }
            for m in &results {
                let r = glass_frame(BG_CHAT, 10, Margin::same(10)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(self.channel_title(m.channel_id)).size(11.5).color(MUTED));
                    ui.horizontal(|ui| {
                        avatar(ui, &self.user_name(m.author_id), self.user_color(m.author_id), 22.0, ring(GLASS_RING));
                        ui.label(
                            RichText::new(self.user_name(m.author_id))
                                .family(bold())
                                .color(rgb(self.user_color(m.author_id))),
                        );
                        ui.label(
                            RichText::new(format_time_with(m.timestamp, self.settings.use_24h_time))
                                .size(11.0)
                                .color(MUTED),
                        );
                    });
                    markdown::render(ui, &m.content, &mctx, 14.0);
                });
                if ui
                    .interact(r.response.rect, Id::unique(("sr", m.id)), Sense::click())
                    .on_hover_text("ไปยังห้องนี้")
                    .clicked()
                {
                    open = Some(m.channel_id);
                }
                ui.add_space(6.0);
            }
        });
        if let Some(c) = open {
            self.open_channel(c);
        }
    }

    fn people_page(&mut self, ui: &mut egui::Ui) {
        let me = self.my_id();
        let mut users: Vec<UserInfo> = self.users.values().filter(|u| u.id != me).cloned().collect();
        users.sort_by_key(|u| (self.status_of(u.id) == Status::Offline, self.user_name(u.id).to_lowercase()));
        let online = users.iter().filter(|u| self.status_of(u.id) != Status::Offline).count();
        ui.horizontal(|ui| {
            ui.label(icon_rt(Icon::Users, 18.0, TEXT_BRIGHT));
            ui.label(RichText::new("ผู้คน").size(18.0).family(bold()).color(TEXT_BRIGHT));
            ui.separator();
            ui.label(RichText::new(format!("ออนไลน์ — {online}   ·   ทั้งหมด — {}", users.len())).color(MUTED));
        });
        ui.add_space(12.0);
        ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
            if users.is_empty() {
                ui.label(RichText::new("ยังไม่มีผู้ใช้คนอื่น — ชวนเพื่อนมาสมัครแล้วกดชวนเพื่อนเพื่อเข้าห้อง").color(MUTED));
            }
            for u in users {
                ui.painter().hline(ui.max_rect().x_range(), ui.cursor().top(), Stroke::new(1.0_f32, GLASS_BORDER));
                let (row, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 60.0), Sense::click());
                if resp.hovered() {
                    ui.painter().rect_filled(row, 12.0, BG_HOVER);
                }
                let av = Rect::from_center_size(pos2(row.left() + 26.0, row.center().y), vec2(36.0, 36.0));
                paint_avatar(
                    ui.painter(),
                    av,
                    &self.user_name(u.id),
                    u.color,
                    AvatarOpts { status: Some(self.status_of(u.id)), speaking: false, ring_bg: GLASS_RING },
                );
                ui.painter().text(
                    pos2(row.left() + 56.0, row.center().y - 9.0),
                    Align2::LEFT_CENTER,
                    self.user_name(u.id),
                    FontId::proportional(15.5),
                    TEXT_BRIGHT,
                );
                let sub = if u.custom_status.is_empty() {
                    self.status_of(u.id).label().to_string()
                } else {
                    u.custom_status.clone()
                };
                ui.painter().text(
                    pos2(row.left() + 56.0, row.center().y + 10.0),
                    Align2::LEFT_CENTER,
                    sub,
                    FontId::proportional(12.5),
                    MUTED,
                );
                let btn = Rect::from_center_size(pos2(row.right() - 30.0, row.center().y), vec2(36.0, 36.0));
                let br = ui.interact(btn, Id::unique(("dmbtn", u.id)), Sense::click());
                ui.painter().circle_filled(btn.center(), 18.0, if br.hovered() { BG_SELECTED } else { BG_INPUT });
                ui.painter().circle_stroke(btn.center(), 18.0, Stroke::new(1.0_f32, GLASS_BORDER));
                ui.painter().text(
                    btn.center(),
                    Align2::CENTER_CENTER,
                    ic(Icon::MessageCircle),
                    FontId::new(16.0, icon_font()),
                    TEXT,
                );
                if br.on_hover_text("ส่งข้อความ").clicked() || resp.double_clicked() {
                    self.send(ClientMsg::OpenDm { user_id: u.id });
                } else if resp.clicked() {
                    self.profile_popup = Some((u.id, row.center()));
                }
            }
        });
    }

    // ================================================================ popups

    fn popups(&mut self, ctx: &egui::Context) {
        // profile popup
        if let Some((uid, pos)) = self.profile_popup {
            let server_id = self.current_server_id();
            let screen = ctx.content_rect();
            let pos =
                pos2(pos.x.clamp(8.0, screen.right() - 310.0), pos.y.clamp(8.0, (screen.bottom() - 460.0).max(8.0)));
            let resp = egui::Area::new(Id::unique("profile_popup")).fixed_pos(pos).order(egui::Order::Foreground).show(
                ctx,
                |ui| {
                    glass_float_frame(16, Margin::same(0)).show(ui, |ui| {
                        ui.set_width(300.0);
                        self.profile_card(ui, uid, server_id);
                    });
                },
            );
            let pressed_outside = ctx.input(|i| i.pointer.any_pressed()) && !resp.response.contains_pointer();
            if pressed_outside || ctx.input(|i| i.key_pressed(Key::Escape)) {
                self.profile_popup = None;
            }
        }

        // emoji picker
        if let Some(target) = self.emoji_picker {
            let screen = ctx.content_rect();
            // open above the button (anchored by its bottom edge); below it if there's no room
            let x = (self.emoji_pos.x - 40.0).clamp(8.0, screen.right() - 330.0);
            let (pos, pivot) = if self.emoji_pos.y > 280.0 {
                (pos2(x, self.emoji_pos.y - 8.0), Align2::LEFT_BOTTOM)
            } else {
                (pos2(x, self.emoji_pos.y + 34.0), Align2::LEFT_TOP)
            };
            let mut chosen = None;
            let resp = egui::Area::new(Id::unique("emoji_picker"))
                .fixed_pos(pos)
                .pivot(pivot)
                .order(egui::Order::Foreground)
                .show(ctx, |ui| {
                    glass_float_frame(14, Margin::same(10)).show(ui, |ui| {
                        ui.set_width(310.0);
                        section_label(ui, "เพิ่มรีแอคชัน");
                        egui::Grid::new("emoji_grid").spacing(vec2(4.0, 4.0)).show(ui, |ui| {
                            for (i, icon) in REACTION_ICONS.iter().enumerate() {
                                if ui
                                    .add(
                                        egui::Button::new(icon_rt(*icon, 20.0, TEXT))
                                            .frame(false)
                                            .min_size(vec2(34.0, 34.0)),
                                    )
                                    .clicked()
                                {
                                    chosen = Some(*icon);
                                }
                                if i % 6 == 5 {
                                    ui.end_row();
                                }
                            }
                        });
                    });
                });
            if let Some(icon) = chosen {
                let EmojiTarget::Reaction(id) = target;
                self.send(ClientMsg::React { message_id: id, emoji: ic(icon) });
                self.emoji_picker = None;
            } else if ctx.input(|i| i.key_pressed(Key::Escape))
                || (ctx.input(|i| i.pointer.any_pressed()) && !resp.response.contains_pointer())
            {
                self.emoji_picker = None;
            }
        }

        // status menu
        if self.status_menu_open {
            let screen = ctx.content_rect();
            let resp = egui::Area::new(Id::unique("status_menu"))
                .fixed_pos(pos2(86.0, screen.bottom() - 260.0))
                .order(egui::Order::Foreground)
                .show(ctx, |ui| {
                    glass_float_frame(14, Margin::same(10)).show(ui, |ui| {
                        ui.set_width(220.0);
                        for s in [Status::Online, Status::Idle, Status::Dnd, Status::Invisible] {
                            let r = ui.horizontal(|ui| {
                                let (dot, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                                ui.painter().circle_filled(dot.center(), 5.0, status_color(s));
                                ui.label(RichText::new(s.label()).color(if s == self.my_status {
                                    TEXT_BRIGHT
                                } else {
                                    TEXT
                                }));
                            });
                            let r = ui.interact(
                                r.response.rect.expand(3.0),
                                Id::unique(("status", s as u8)),
                                Sense::click(),
                            );
                            if r.hovered() {
                                ui.painter().rect_filled(r.rect, 8.0, ACCENT.gamma_multiply(0.28));
                            }
                            if r.clicked() {
                                self.my_status = s;
                                self.send(ClientMsg::SetStatus { status: s });
                                self.status_menu_open = false;
                            }
                        }
                    });
                });
            if ctx.input(|i| i.key_pressed(Key::Escape))
                || (ctx.input(|i| i.pointer.any_pressed()) && !resp.response.contains_pointer())
            {
                self.status_menu_open = false;
            }
        }

        // pins
        if let Some((cid, pins)) = self.pins.clone() {
            if Some(cid) != self.current_channel {
                self.pins = None;
            } else {
                let screen = ctx.content_rect();
                let x = screen.right() - 440.0 - if self.show_members { 268.0 } else { 0.0 };
                let mention_map = self.mention_map();
                let mctx = MentionCtx { users: &mention_map, my_id: self.my_id() };
                let can_mod = self.can_moderate(cid);
                let mut unpin = None;
                egui::Area::new(Id::unique("pins"))
                    .fixed_pos(pos2(x.max(336.0), 68.0))
                    .order(egui::Order::Foreground)
                    .show(ctx, |ui| {
                        glass_float_frame(16, Margin::same(12)).show(ui, |ui| {
                            ui.set_width(420.0);
                            ui.horizontal(|ui| {
                                ui.label(icon_rt(Icon::Pin, 16.0, TEXT_BRIGHT));
                                ui.label(RichText::new("ข้อความที่ปักหมุด").family(bold()).size(16.0).color(TEXT_BRIGHT));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if icon_button(ui, Icon::X, "ปิด", MUTED).clicked() {
                                        self.pins = None;
                                    }
                                });
                            });
                            ui.separator();
                            ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                                if pins.is_empty() {
                                    ui.label(RichText::new("ยังไม่มีข้อความที่ปักหมุดในห้องนี้").color(MUTED));
                                }
                                for m in &pins {
                                    glass_frame(BG_CHAT, 10, Margin::same(10)).show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.horizontal(|ui| {
                                            avatar(
                                                ui,
                                                &self.user_name(m.author_id),
                                                self.user_color(m.author_id),
                                                22.0,
                                                ring(GLASS_RING),
                                            );
                                            ui.label(
                                                RichText::new(self.user_name(m.author_id))
                                                    .family(bold())
                                                    .color(rgb(self.user_color(m.author_id))),
                                            );
                                            ui.label(
                                                RichText::new(format_time_with(
                                                    m.timestamp,
                                                    self.settings.use_24h_time,
                                                ))
                                                .size(11.0)
                                                .color(MUTED),
                                            );
                                            if can_mod {
                                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                    if icon_button(ui, Icon::X, "ถอดหมุด", MUTED).clicked()
                                                    {
                                                        unpin = Some(m.id);
                                                    }
                                                });
                                            }
                                        });
                                        markdown::render(ui, &m.content, &mctx, 14.5);
                                        if let Some(a) = &m.attachment {
                                            ui.label(
                                                RichText::new(format!("{}  {}", ic(Icon::Paperclip), a.filename))
                                                    .color(LINK),
                                            );
                                        }
                                    });
                                    ui.add_space(6.0);
                                }
                            });
                        });
                    });
                if let Some(id) = unpin {
                    self.send(ClientMsg::SetPinned { message_id: id, pinned: false });
                }
            }
        }

        // close server dropdown with escape
        if self.server_menu_open && ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.server_menu_open = false;
        }
    }

    fn toast_ui(&mut self, ctx: &egui::Context) {
        if let Some((msg, _, err)) = &self.toast {
            egui::Area::new(Id::unique("toast"))
                .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -90.0))
                .order(egui::Order::Tooltip)
                .show(ctx, |ui| {
                    let accent = if *err { RED } else { GREEN };
                    Frame::new()
                        .fill(BG_FLOAT)
                        .corner_radius(12)
                        .stroke(Stroke::new(1.5_f32, accent))
                        .shadow(egui::Shadow {
                            offset: [0, 8],
                            blur: 20,
                            spread: 1,
                            color: Color32::from_black_alpha(120),
                        })
                        .inner_margin(Margin::symmetric(16, 10))
                        .show(ui, |ui| {
                            ui.label(RichText::new(msg).color(TEXT_BRIGHT));
                        });
                });
        }
    }

    // ================================================================ modals

    fn modals(&mut self, ctx: &egui::Context) {
        let Some(mut modal) = self.modal.take() else { return };
        let mut keep;
        let mut send: Option<ClientMsg> = None;
        let mut next: Option<Modal> = None;
        let mut logout = false;

        match &mut modal {
            Modal::AddServer => {
                keep = modal_ok(ctx, "เพิ่มเซิร์ฟเวอร์", 420.0, |ui| {
                    ui.label(RichText::new("เซิร์ฟเวอร์คือพื้นที่รวมเพื่อน ๆ — สร้างของคุณเอง หรือเข้าร่วมด้วยโค้ดเชิญ").color(MUTED));
                    ui.add_space(12.0);
                    if primary_button(ui, &format!("{}  สร้างเซิร์ฟเวอร์เอง", ic(Icon::House)), ACCENT)
                    {
                        next = Some(Modal::CreateServer {
                            name: format!("เซิร์ฟเวอร์ของ {}", self.user_name(self.my_id())),
                        });
                    }
                    ui.add_space(8.0);
                    if primary_button(ui, &format!("{}  เข้าร่วมเซิร์ฟเวอร์", ic(Icon::Link)), BG_SELECTED)
                    {
                        next = Some(Modal::JoinServer { code: String::new() });
                    }
                });
            }
            Modal::CreateServer { name } => {
                keep = modal_ok(ctx, "สร้างเซิร์ฟเวอร์", 420.0, |ui| {
                    field_label(ui, "ชื่อเซิร์ฟเวอร์");
                    let r = text_field(ui, name, "", false);
                    r.request_focus();
                    ui.add_space(14.0);
                    if primary_button(ui, "สร้าง", ACCENT) || (r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
                    {
                        send = Some(ClientMsg::CreateServer { name: name.clone() });
                    }
                });
            }
            Modal::JoinServer { code } => {
                keep = modal_ok(ctx, "เข้าร่วมเซิร์ฟเวอร์", 420.0, |ui| {
                    ui.label(RichText::new("ใส่โค้ดเชิญที่เพื่อนส่งมา").color(MUTED));
                    ui.add_space(8.0);
                    field_label(ui, "โค้ดเชิญ");
                    let r = text_field(ui, code, "เช่น 4f9a2c1b", false);
                    r.request_focus();
                    ui.add_space(14.0);
                    if primary_button(ui, "เข้าร่วม", ACCENT)
                        || (r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
                    {
                        send = Some(ClientMsg::JoinInvite { code: code.clone() });
                    }
                });
            }
            Modal::CreateChannel { server_id, name, topic, kind } => {
                keep = modal_ok(ctx, "สร้างห้อง", 440.0, |ui| {
                    field_label(ui, "ประเภทห้อง");
                    ui.horizontal(|ui| {
                        ui.selectable_value(kind, ChannelKind::Text, format!("{}  ข้อความ", ic(Icon::Hash)));
                        ui.selectable_value(kind, ChannelKind::Voice, format!("{}  เสียง", ic(Icon::Volume2)));
                    });
                    ui.add_space(8.0);
                    field_label(ui, "ชื่อห้อง");
                    let r = text_field(
                        ui,
                        name,
                        if *kind == ChannelKind::Text {
                            "ห้องใหม่"
                        } else {
                            "ห้องพูดคุย"
                        },
                        false,
                    );
                    if *kind == ChannelKind::Text {
                        ui.add_space(8.0);
                        field_label(ui, "หัวข้อห้อง (ไม่บังคับ)");
                        text_field(ui, topic, "", false);
                    }
                    ui.add_space(14.0);
                    if primary_button(ui, "สร้างห้อง", ACCENT)
                        || (r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
                    {
                        send = Some(ClientMsg::CreateChannel {
                            server_id: *server_id,
                            name: name.clone(),
                            topic: topic.clone(),
                            kind: *kind,
                        });
                    }
                });
            }
            Modal::EditChannel { channel_id, name, topic } => {
                keep = modal_ok(ctx, "แก้ไขห้อง", 440.0, |ui| {
                    field_label(ui, "ชื่อห้อง");
                    text_field(ui, name, "", false);
                    ui.add_space(8.0);
                    field_label(ui, "หัวข้อห้อง");
                    text_field(ui, topic, "", false);
                    ui.add_space(14.0);
                    if primary_button(ui, "บันทึกการเปลี่ยนแปลง", ACCENT) {
                        send = Some(ClientMsg::EditChannel {
                            channel_id: *channel_id,
                            name: name.clone(),
                            topic: topic.clone(),
                        });
                    }
                });
            }
            Modal::ServerSettings { server_id, name } => {
                keep = modal_ok(ctx, "ตั้งค่าเซิร์ฟเวอร์", 440.0, |ui| {
                    field_label(ui, "ชื่อเซิร์ฟเวอร์");
                    text_field(ui, name, "", false);
                    ui.add_space(14.0);
                    if primary_button(ui, "บันทึกการเปลี่ยนแปลง", ACCENT) {
                        send = Some(ClientMsg::RenameServer { server_id: *server_id, name: name.clone() });
                    }
                });
            }
            Modal::Invite { server_id, code } => {
                let sname = self.server(*server_id).map(|s| s.name.clone()).unwrap_or_default();
                keep = modal_ok(ctx, &format!("ชวนเพื่อนเข้า {sname}"), 440.0, |ui| {
                    ui.label(RichText::new("ส่งโค้ดนี้ให้เพื่อน แล้วให้เพื่อนกด + → เข้าร่วมเซิร์ฟเวอร์").color(MUTED));
                    ui.add_space(10.0);
                    match code {
                        Some(c) => {
                            ui.horizontal(|ui| {
                                glass_frame(BG_USERBAR, 10, Margin::symmetric(14, 8)).show(ui, |ui| {
                                    ui.label(RichText::new(c.as_str()).monospace().size(20.0).color(TEXT_BRIGHT));
                                });
                                if ui
                                    .add(
                                        egui::Button::new(RichText::new("คัดลอก").color(Color32::WHITE).family(bold()))
                                            .fill(ACCENT)
                                            .stroke(Stroke::new(1.0_f32, GLASS_BORDER_STRONG))
                                            .corner_radius(10)
                                            .min_size(vec2(88.0, 40.0)),
                                    )
                                    .clicked()
                                {
                                    ui.ctx().copy_text(c.clone());
                                    self.toast = Some(("คัดลอกแล้ว!".into(), std::time::Instant::now(), false));
                                }
                            });
                        }
                        None => {
                            ui.spinner();
                        }
                    }
                });
            }
            Modal::NewDm { filter } => {
                let me = self.my_id();
                let mut users: Vec<UserInfo> = self.users.values().filter(|u| u.id != me).cloned().collect();
                users.sort_by_key(|u| self.user_name(u.id).to_lowercase());
                keep = modal_ok(ctx, "เลือกเพื่อน", 420.0, |ui| {
                    let r = text_field(ui, filter, "พิมพ์ชื่อผู้ใช้ของเพื่อน", false);
                    r.request_focus();
                    ui.add_space(8.0);
                    let f = filter.to_lowercase();
                    ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                        for u in users.iter().filter(|u| {
                            f.is_empty()
                                || u.username.to_lowercase().contains(&f)
                                || u.display_name.to_lowercase().contains(&f)
                        }) {
                            let r = ui.horizontal(|ui| {
                                avatar(
                                    ui,
                                    &self.user_name(u.id),
                                    u.color,
                                    30.0,
                                    AvatarOpts {
                                        status: Some(self.status_of(u.id)),
                                        speaking: false,
                                        ring_bg: GLASS_RING,
                                    },
                                );
                                ui.label(RichText::new(self.user_name(u.id)).color(TEXT_BRIGHT));
                                ui.label(RichText::new(&u.username).color(MUTED).size(12.0));
                            });
                            let r = ui.interact(r.response.rect, Id::unique(("newdm", u.id)), Sense::click());
                            if r.hovered() {
                                ui.painter().rect_filled(r.rect, 8.0, BG_HOVER);
                            }
                            if r.clicked() {
                                send = Some(ClientMsg::OpenDm { user_id: u.id });
                            }
                        }
                    });
                });
            }
            Modal::Settings { tab, display_name, about, custom_status, color, email, email_pw, old_pw, new_pw } => {
                let username = self.me.as_ref().map(|m| m.username.clone()).unwrap_or_default();
                let current_email = self.my_email.clone();
                let level = self.voice.as_ref().map(|v| v.ctl.level());
                let in_voice = self.voice_channel.is_some();
                let accent = self.accent();
                let mut voice_flags_dirty = false;
                let mut restart_voice = false;
                let mut refresh_audio = false;
                let mut test_notify = false;
                let mut reset_settings = false;
                let mut new_status: Option<Status> = None;
                let input_devs = self.input_devices.clone();
                let output_devs = self.output_devices.clone();
                let cur_status = self.my_status;

                keep = modal_ok(ctx, "ตั้งค่าผู้ใช้", 860.0, |ui| {
                    ui.set_min_height(560.0);
                    ui.horizontal_top(|ui| {
                        // Left Discord-style categorized navigation sidebar
                        ui.vertical(|ui| {
                            ui.set_width(210.0);
                            ScrollArea::vertical().id_salt("settings_nav").max_height(560.0).show(ui, |ui| {
                                let nav_item = |ui: &mut egui::Ui,
                                                cur: &mut SettingsTab,
                                                target: SettingsTab,
                                                icon: Icon,
                                                label: &str| {
                                    let active = *cur == target;
                                    let (rect, resp) = ui.allocate_exact_size(vec2(200.0, 32.0), Sense::click());
                                    if active {
                                        ui.painter().rect_filled(rect, 8.0, accent.gamma_multiply(0.28));
                                        ui.painter().rect_stroke(
                                            rect,
                                            8.0,
                                            Stroke::new(1.0_f32, accent.gamma_multiply(0.7)),
                                            egui::StrokeKind::Inside,
                                        );
                                    } else if resp.hovered() {
                                        ui.painter().rect_filled(rect, 8.0, BG_HOVER);
                                    }
                                    let col = if active { TEXT_BRIGHT } else { TEXT };
                                    ui.painter().text(
                                        pos2(rect.left() + 12.0, rect.center().y),
                                        Align2::LEFT_CENTER,
                                        ic(icon),
                                        FontId::new(15.0, icon_font()),
                                        if active { TEXT_BRIGHT } else { MUTED },
                                    );
                                    ui.painter().text(
                                        pos2(rect.left() + 36.0, rect.center().y),
                                        Align2::LEFT_CENTER,
                                        label,
                                        FontId::proportional(14.0),
                                        col,
                                    );
                                    if resp.clicked() {
                                        *cur = target;
                                    }
                                };

                                section_label(ui, "การตั้งค่าผู้ใช้");
                                ui.add_space(4.0);
                                nav_item(ui, tab, SettingsTab::Account, Icon::User, "บัญชีของฉัน");
                                nav_item(ui, tab, SettingsTab::Profile, Icon::IdCard, "โปรไฟล์");
                                nav_item(ui, tab, SettingsTab::Privacy, Icon::Shield, "ความเป็นส่วนตัว");
                                nav_item(ui, tab, SettingsTab::Activity, Icon::CircleDot, "สถานะออนไลน์");

                                ui.add_space(10.0);
                                ui.separator();
                                ui.add_space(6.0);
                                section_label(ui, "การตั้งค่าแอป");
                                ui.add_space(4.0);
                                nav_item(ui, tab, SettingsTab::Appearance, Icon::Palette, "รูปลักษณ์");
                                nav_item(ui, tab, SettingsTab::Notifications, Icon::Bell, "การแจ้งเตือน");
                                nav_item(ui, tab, SettingsTab::Voice, Icon::Mic, "เสียงและไมโครโฟน");
                                nav_item(ui, tab, SettingsTab::TextAndImages, Icon::Image, "ข้อความและรูปภาพ");
                                nav_item(ui, tab, SettingsTab::Keybinds, Icon::Keyboard, "คีย์ลัด");

                                ui.add_space(10.0);
                                ui.separator();
                                ui.add_space(6.0);
                                let action_item = |ui: &mut egui::Ui, icon: Icon, label: &str, col: Color32| -> bool {
                                    let (rect, resp) = ui.allocate_exact_size(vec2(200.0, 32.0), Sense::click());
                                    if resp.hovered() {
                                        ui.painter().rect_filled(rect, 8.0, BG_HOVER);
                                    }
                                    ui.painter().text(
                                        pos2(rect.left() + 12.0, rect.center().y),
                                        Align2::LEFT_CENTER,
                                        ic(icon),
                                        FontId::new(15.0, icon_font()),
                                        col,
                                    );
                                    ui.painter().text(
                                        pos2(rect.left() + 36.0, rect.center().y),
                                        Align2::LEFT_CENTER,
                                        label,
                                        FontId::proportional(14.0),
                                        col,
                                    );
                                    resp.clicked()
                                };
                                if action_item(ui, Icon::RotateCcw, "รีเซ็ตการตั้งค่า", MUTED)
                                {
                                    reset_settings = true;
                                }
                                if action_item(ui, Icon::LogOut, "ออกจากระบบ", RED) {
                                    logout = true;
                                }
                                ui.add_space(10.0);
                                ui.label(RichText::new("Kora v0.2.0").size(11.0).color(MUTED));
                            });
                        });

                        ui.separator();

                        // Right scrollable settings content pane
                        ui.vertical(|ui| {
                            ui.set_width(600.0);
                            ScrollArea::vertical().id_salt("settings_body").max_height(560.0).show(ui, |ui| {
                                ui.set_width(580.0);
                                match tab {
                                    SettingsTab::Account => {
                                        ui.label(
                                            RichText::new("บัญชีของฉัน").size(18.0).family(bold()).color(TEXT_BRIGHT),
                                        );
                                        ui.add_space(10.0);
                                        // Discord-style account overview card
                                        glass_frame(BG_USERBAR, 14, Margin::same(0)).show(ui, |ui| {
                                            let (banner, _) = ui
                                                .allocate_exact_size(vec2(ui.available_width(), 56.0), Sense::hover());
                                            ui.painter().rect_filled(
                                                banner,
                                                CornerRadius { nw: 14, ne: 14, sw: 0, se: 0 },
                                                rgb(*color).gamma_multiply(0.75),
                                            );
                                            Frame::new().inner_margin(Margin::same(14)).show(ui, |ui| {
                                                ui.horizontal(|ui| {
                                                    let disp = if display_name.trim().is_empty() {
                                                        username.as_str()
                                                    } else {
                                                        display_name.as_str()
                                                    };
                                                    avatar(
                                                        ui,
                                                        disp,
                                                        *color,
                                                        48.0,
                                                        AvatarOpts {
                                                            status: Some(cur_status),
                                                            speaking: false,
                                                            ring_bg: GLASS_RING,
                                                        },
                                                    );
                                                    ui.add_space(8.0);
                                                    ui.vertical(|ui| {
                                                        ui.label(
                                                            RichText::new(disp)
                                                                .size(17.0)
                                                                .family(bold())
                                                                .color(TEXT_BRIGHT),
                                                        );
                                                        ui.label(RichText::new(format!("@{username}")).color(MUTED));
                                                    });
                                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                        if ui.button("แก้ไขโปรไฟล์").clicked() {
                                                            *tab = SettingsTab::Profile;
                                                        }
                                                    });
                                                });
                                            });
                                        });
                                        ui.add_space(12.0);
                                        // Recovery email section
                                        glass_frame(BG_USERBAR, 14, Margin::same(14)).show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.label(icon_rt(Icon::Mail, 15.0, accent));
                                                ui.label(
                                                    RichText::new("อีเมลสำหรับกู้คืนรหัสผ่าน")
                                                        .family(bold())
                                                        .color(TEXT_BRIGHT),
                                                );
                                            });
                                            ui.add_space(4.0);
                                            if current_email.is_empty() {
                                                ui.label(
                                                    RichText::new("ยังไม่ได้ผูกอีเมล — แนะนำให้เพิ่มไว้สำหรับกู้คืนรหัสผ่าน")
                                                        .color(YELLOW)
                                                        .size(12.0),
                                                );
                                            } else {
                                                ui.label(
                                                    RichText::new(format!("อีเมลปัจจุบัน: {current_email}"))
                                                        .color(MUTED)
                                                        .size(12.5),
                                                );
                                            }
                                            ui.add_space(8.0);
                                            field_label(ui, "อีเมลใหม่");
                                            text_field(ui, email, "name@example.com", false);
                                            ui.add_space(6.0);
                                            field_label(ui, "รหัสผ่านปัจจุบัน (ยืนยันตัวตน)");
                                            text_field(ui, email_pw, "", true);
                                            ui.add_space(10.0);
                                            if primary_button(ui, "บันทึกอีเมล", BG_SELECTED) {
                                                send = Some(ClientMsg::UpdateEmail {
                                                    email: email.clone(),
                                                    password: email_pw.clone(),
                                                });
                                                email_pw.clear();
                                            }
                                        });
                                        ui.add_space(12.0);
                                        // Password section
                                        glass_frame(BG_USERBAR, 14, Margin::same(14)).show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.label(icon_rt(Icon::Lock, 15.0, accent));
                                                ui.label(
                                                    RichText::new("เปลี่ยนรหัสผ่าน").family(bold()).color(TEXT_BRIGHT),
                                                );
                                            });
                                            ui.add_space(8.0);
                                            field_label(ui, "รหัสผ่านปัจจุบัน");
                                            text_field(ui, old_pw, "", true);
                                            ui.add_space(6.0);
                                            field_label(ui, "รหัสผ่านใหม่");
                                            text_field(ui, new_pw, "อย่างน้อย 6 ตัวอักษร", true);
                                            ui.add_space(10.0);
                                            if primary_button(ui, "เปลี่ยนรหัสผ่าน", accent)
                                            {
                                                send = Some(ClientMsg::ChangePassword {
                                                    old: old_pw.clone(),
                                                    new: new_pw.clone(),
                                                });
                                                old_pw.clear();
                                                new_pw.clear();
                                            }
                                        });
                                    }
                                    SettingsTab::Profile => {
                                        ui.label(RichText::new("โปรไฟล์").size(18.0).family(bold()).color(TEXT_BRIGHT));
                                        ui.add_space(10.0);
                                        // Live profile preview
                                        glass_frame(BG_USERBAR, 14, Margin::same(0)).show(ui, |ui| {
                                            let (banner, _) = ui
                                                .allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::hover());
                                            ui.painter().rect_filled(
                                                banner,
                                                CornerRadius { nw: 14, ne: 14, sw: 0, se: 0 },
                                                rgb(*color).gamma_multiply(0.78),
                                            );
                                            Frame::new().inner_margin(Margin::same(12)).show(ui, |ui| {
                                                ui.horizontal(|ui| {
                                                    let preview_name = if display_name.trim().is_empty() {
                                                        username.as_str()
                                                    } else {
                                                        display_name.as_str()
                                                    };
                                                    avatar(
                                                        ui,
                                                        preview_name,
                                                        *color,
                                                        44.0,
                                                        AvatarOpts {
                                                            status: Some(cur_status),
                                                            speaking: false,
                                                            ring_bg: GLASS_RING,
                                                        },
                                                    );
                                                    ui.add_space(8.0);
                                                    ui.vertical(|ui| {
                                                        ui.label(
                                                            RichText::new(preview_name)
                                                                .size(16.0)
                                                                .family(bold())
                                                                .color(TEXT_BRIGHT),
                                                        );
                                                        if !custom_status.trim().is_empty() {
                                                            ui.label(
                                                                RichText::new(custom_status.as_str())
                                                                    .size(12.0)
                                                                    .color(MUTED),
                                                            );
                                                        } else {
                                                            ui.label(
                                                                RichText::new(format!("@{username}"))
                                                                    .size(12.0)
                                                                    .color(MUTED),
                                                            );
                                                        }
                                                    });
                                                });
                                                if !about.trim().is_empty() {
                                                    ui.add_space(6.0);
                                                    ui.label(RichText::new(about.as_str()).size(12.5).color(TEXT));
                                                }
                                            });
                                        });
                                        ui.add_space(12.0);
                                        field_label(ui, "ชื่อที่แสดง");
                                        text_field(ui, display_name, &username, false);
                                        ui.add_space(8.0);
                                        field_label(ui, "สถานะข้อความ");
                                        text_field(ui, custom_status, "กำลังทำอะไรอยู่?", false);
                                        ui.add_space(8.0);
                                        field_label(ui, "เกี่ยวกับฉัน");
                                        ui.add(TextEdit::multiline(about).desired_rows(3).desired_width(f32::INFINITY));
                                        ui.add_space(8.0);
                                        field_label(ui, "สีโปรไฟล์");
                                        ui.horizontal_wrapped(|ui| {
                                            for c in PROFILE_COLORS {
                                                let (r, resp) =
                                                    ui.allocate_exact_size(vec2(30.0, 30.0), Sense::click());
                                                ui.painter().circle_filled(r.center(), 13.0, rgb(c));
                                                if *color == c {
                                                    ui.painter().circle_stroke(
                                                        r.center(),
                                                        14.0,
                                                        Stroke::new(2.5_f32, Color32::WHITE),
                                                    );
                                                }
                                                if resp.clicked() {
                                                    *color = c;
                                                }
                                            }
                                        });
                                        ui.add_space(14.0);
                                        if primary_button(ui, "บันทึกการเปลี่ยนแปลง", accent)
                                        {
                                            send = Some(ClientMsg::UpdateProfile {
                                                display_name: display_name.clone(),
                                                about: about.clone(),
                                                custom_status: custom_status.clone(),
                                                color: *color,
                                            });
                                            self.toast = Some(("บันทึกแล้ว!".into(), std::time::Instant::now(), false));
                                        }
                                    }
                                    SettingsTab::Privacy => {
                                        ui.label(
                                            RichText::new("ความเป็นส่วนตัวและความปลอดภัย")
                                                .size(18.0)
                                                .family(bold())
                                                .color(TEXT_BRIGHT),
                                        );
                                        ui.add_space(10.0);
                                        toggle_row(
                                            ui,
                                            "แสดงสถานะกำลังพิมพ์",
                                            "แสดงให้สมาชิกอื่นเห็นเมื่อคุณกำลังพิมพ์ข้อความในห้อง",
                                            &mut self.settings.send_typing,
                                            accent,
                                        );
                                        toggle_row(
                                            ui,
                                            "ซ่อนเนื้อหาข้อความในการแจ้งเตือน",
                                            "แสดงเพียงข้อความ \"มีข้อความใหม่\" บนแบนเนอร์ macOS เพื่อความเป็นส่วนตัว",
                                            &mut self.settings.hide_notif_preview,
                                            accent,
                                        );
                                        toggle_row(
                                            ui,
                                            "ยืนยันก่อนลบหรือออกจากห้อง/เซิร์ฟเวอร์",
                                            "แสดงหน้าต่างยืนยันก่อนดำเนินการที่แก้ไขย้อนกลับไม่ได้",
                                            &mut self.settings.confirm_destructive,
                                            accent,
                                        );
                                    }
                                    SettingsTab::Activity => {
                                        ui.label(
                                            RichText::new("สถานะออนไลน์").size(18.0).family(bold()).color(TEXT_BRIGHT),
                                        );
                                        ui.add_space(10.0);
                                        for (st, desc) in [
                                            (Status::Online, "แสดงว่าพร้อมใช้งานและรับการแจ้งเตือนตามปกติ"),
                                            (Status::Idle, "แสดงว่าไม่อยู่หน้าจอชั่วคราว"),
                                            (Status::Dnd, "ปิดการแจ้งเตือนแบนเนอร์ทั้งหมดชั่วคราว"),
                                            (Status::Invisible, "แสดงเป็นออฟไลน์ต่อผู้อื่น แต่ยังใช้งานแชทได้ปกติ"),
                                        ] {
                                            let selected = cur_status == st;
                                            let r = glass_frame(
                                                if selected { accent.gamma_multiply(0.22) } else { BG_USERBAR },
                                                12,
                                                Margin::symmetric(14, 10),
                                            )
                                            .stroke(Stroke::new(1.0_f32, if selected { accent } else { GLASS_BORDER }))
                                            .show(ui, |ui| {
                                                ui.set_width(ui.available_width());
                                                ui.horizontal(|ui| {
                                                    let (dot, _) =
                                                        ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                                                    ui.painter().circle_filled(dot.center(), 5.5, status_color(st));
                                                    ui.vertical(|ui| {
                                                        ui.label(
                                                            RichText::new(st.label()).family(bold()).color(TEXT_BRIGHT),
                                                        );
                                                        ui.label(RichText::new(desc).size(12.0).color(MUTED));
                                                    });
                                                });
                                            });
                                            if ui
                                                .interact(
                                                    r.response.rect,
                                                    Id::unique(("act_st", st as u8)),
                                                    Sense::click(),
                                                )
                                                .clicked()
                                            {
                                                new_status = Some(st);
                                            }
                                            ui.add_space(6.0);
                                        }
                                        ui.add_space(6.0);
                                        glass_frame(BG_USERBAR, 12, Margin::same(14)).show(ui, |ui| {
                                            field_label(ui, "สถานะข้อความด่วน");
                                            text_field(ui, custom_status, "กำลังทำอะไรอยู่?", false);
                                            ui.add_space(8.0);
                                            ui.horizontal(|ui| {
                                                if ui
                                                    .add(
                                                        egui::Button::new(
                                                            RichText::new("บันทึกสถานะ")
                                                                .color(Color32::WHITE)
                                                                .family(bold()),
                                                        )
                                                        .fill(accent)
                                                        .corner_radius(8),
                                                    )
                                                    .clicked()
                                                {
                                                    send = Some(ClientMsg::UpdateProfile {
                                                        display_name: display_name.clone(),
                                                        about: about.clone(),
                                                        custom_status: custom_status.clone(),
                                                        color: *color,
                                                    });
                                                    self.toast = Some((
                                                        "อัปเดตสถานะแล้ว!".into(),
                                                        std::time::Instant::now(),
                                                        false,
                                                    ));
                                                }
                                                if !custom_status.is_empty() && ui.button("ล้างสถานะ").clicked()
                                                {
                                                    custom_status.clear();
                                                    send = Some(ClientMsg::UpdateProfile {
                                                        display_name: display_name.clone(),
                                                        about: about.clone(),
                                                        custom_status: String::new(),
                                                        color: *color,
                                                    });
                                                }
                                            });
                                        });
                                    }
                                    SettingsTab::Appearance => {
                                        ui.label(RichText::new("รูปลักษณ์").size(18.0).family(bold()).color(TEXT_BRIGHT));
                                        ui.add_space(10.0);
                                        // Accent color selector
                                        glass_frame(BG_USERBAR, 12, Margin::same(14)).show(ui, |ui| {
                                            field_label(ui, "สีหลักของธีม (Accent)");
                                            ui.add_space(4.0);
                                            ui.horizontal_wrapped(|ui| {
                                                for (name, hex) in ACCENT_PRESETS {
                                                    let active = self.settings.accent_color == hex;
                                                    let btn = egui::Button::new(
                                                        RichText::new(name).size(12.5).color(TEXT_BRIGHT),
                                                    )
                                                    .fill(if active { rgb(hex).gamma_multiply(0.35) } else { BG_INPUT })
                                                    .stroke(Stroke::new(
                                                        if active { 1.5_f32 } else { 1.0_f32 },
                                                        if active { rgb(hex) } else { GLASS_BORDER },
                                                    ))
                                                    .corner_radius(10);
                                                    if ui.add(btn).clicked() {
                                                        self.settings.accent_color = hex;
                                                    }
                                                }
                                            });
                                            ui.add_space(12.0);
                                            field_label(ui, "ความทึบของกระจก (Glass Opacity)");
                                            ui.add(
                                                egui::Slider::new(&mut self.settings.glass_intensity, 0.25..=1.6)
                                                    .show_value(true)
                                                    .fixed_decimals(2),
                                            );
                                        });
                                        ui.add_space(8.0);
                                        // Chat layout & typography
                                        glass_frame(BG_USERBAR, 12, Margin::same(14)).show(ui, |ui| {
                                            field_label(ui, "รูปแบบการแสดงข้อความ");
                                            ui.horizontal(|ui| {
                                                ui.selectable_value(
                                                    &mut self.settings.compact_mode,
                                                    false,
                                                    "สบายตา (Cozy)",
                                                );
                                                ui.selectable_value(
                                                    &mut self.settings.compact_mode,
                                                    true,
                                                    "กะทัดรัด (Compact)",
                                                );
                                            });
                                            ui.add_space(10.0);
                                            field_label(ui, "ขนาดตัวอักษรแชท");
                                            ui.add(
                                                egui::Slider::new(&mut self.settings.chat_font_size, 13.0..=20.0)
                                                    .suffix(" px")
                                                    .fixed_decimals(1),
                                            );
                                            ui.add_space(6.0);
                                            glass_frame(BG_CHAT, 10, Margin::same(10)).show(ui, |ui| {
                                                ui.set_width(ui.available_width());
                                                ui.label(
                                                    RichText::new("ตัวอย่างข้อความแชทภาษาไทยบน Kora")
                                                        .size(self.settings.chat_font_size)
                                                        .color(TEXT),
                                                );
                                            });
                                            ui.add_space(10.0);
                                            field_label(ui, "ขนาดการซูมหน้าจอ (Zoom)");
                                            ui.add(
                                                egui::Slider::new(&mut self.settings.zoom_factor, 0.85..=1.25)
                                                    .fixed_decimals(2),
                                            );
                                            ui.add_space(10.0);
                                            field_label(ui, "รูปแบบเวลา");
                                            ui.horizontal(|ui| {
                                                ui.selectable_value(
                                                    &mut self.settings.use_24h_time,
                                                    true,
                                                    "24 ชั่วโมง (14:30)",
                                                );
                                                ui.selectable_value(
                                                    &mut self.settings.use_24h_time,
                                                    false,
                                                    "12 ชั่วโมง (02:30 PM)",
                                                );
                                            });
                                        });
                                    }
                                    SettingsTab::Notifications => {
                                        ui.label(
                                            RichText::new("การแจ้งเตือน").size(18.0).family(bold()).color(TEXT_BRIGHT),
                                        );
                                        ui.add_space(10.0);
                                        toggle_row(
                                            ui,
                                            "เปิดการแจ้งเตือนบนเดสก์ท็อป",
                                            "แสดงแบนเนอร์แจ้งเตือนของ macOS เมื่อไม่ได้เปิดหน้าต่างแอปอยู่",
                                            &mut self.settings.notifications_enabled,
                                            accent,
                                        );
                                        toggle_row(
                                            ui,
                                            "แจ้งเตือนข้อความส่วนตัว (DM)",
                                            "แจ้งเตือนเมื่อมีคนส่งข้อความส่วนตัวถึงคุณ",
                                            &mut self.settings.notify_dm,
                                            accent,
                                        );
                                        toggle_row(
                                            ui,
                                            "แจ้งเตือนเมื่อถูก @แท็ก หรือตอบกลับ",
                                            "แจ้งเตือนเมื่อมีคนแท็กชื่อคุณ @everyone หรือตอบกลับข้อความของคุณ",
                                            &mut self.settings.notify_mentions,
                                            accent,
                                        );
                                        toggle_row(
                                            ui,
                                            "แจ้งเตือนทุกข้อความใหม่ในห้อง",
                                            "แจ้งเตือนแม้ไม่ได้ถูกแท็ก (อาจมีการแจ้งเตือนบ่อย)",
                                            &mut self.settings.notify_all_messages,
                                            accent,
                                        );
                                        toggle_row(
                                            ui,
                                            "แสดงป้ายข้อความยังไม่อ่าน",
                                            "แสดงจุดและตัวเลขสีแดงบนไอคอนเซิร์ฟเวอร์และรายชื่อห้อง",
                                            &mut self.settings.show_unread_badges,
                                            accent,
                                        );
                                        ui.add_space(4.0);
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new(format!("{}  ทดสอบการแจ้งเตือน", ic(Icon::Bell)))
                                                        .color(TEXT_BRIGHT),
                                                )
                                                .fill(BG_INPUT)
                                                .corner_radius(10),
                                            )
                                            .clicked()
                                        {
                                            test_notify = true;
                                        }
                                    }
                                    SettingsTab::Voice => {
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new("เสียงและไมโครโฟน")
                                                    .size(18.0)
                                                    .family(bold())
                                                    .color(TEXT_BRIGHT),
                                            );
                                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                if icon_button(ui, Icon::RefreshCw, "รีเฟรชรายการอุปกรณ์เสียง", MUTED)
                                                    .clicked()
                                                {
                                                    refresh_audio = true;
                                                }
                                            });
                                        });
                                        ui.add_space(10.0);
                                        glass_frame(BG_USERBAR, 12, Margin::same(14)).show(ui, |ui| {
                                            field_label(ui, "อุปกรณ์ไมโครโฟน (Input Device)");
                                            let cur_in = if self.settings.input_device.is_empty() {
                                                "ค่าเริ่มต้นของระบบ"
                                            } else {
                                                self.settings.input_device.as_str()
                                            };
                                            egui::ComboBox::from_id_salt("in_dev")
                                                .width(ui.available_width())
                                                .selected_text(cur_in)
                                                .show_ui(ui, |ui| {
                                                    if ui
                                                        .selectable_value(
                                                            &mut self.settings.input_device,
                                                            String::new(),
                                                            "ค่าเริ่มต้นของระบบ",
                                                        )
                                                        .changed()
                                                    {
                                                        restart_voice = true;
                                                    }
                                                    for d in &input_devs {
                                                        if ui
                                                            .selectable_value(
                                                                &mut self.settings.input_device,
                                                                d.clone(),
                                                                d,
                                                            )
                                                            .changed()
                                                        {
                                                            restart_voice = true;
                                                        }
                                                    }
                                                });
                                            ui.add_space(10.0);
                                            field_label(ui, "อุปกรณ์ลำโพง / หูฟัง (Output Device)");
                                            let cur_out = if self.settings.output_device.is_empty() {
                                                "ค่าเริ่มต้นของระบบ"
                                            } else {
                                                self.settings.output_device.as_str()
                                            };
                                            egui::ComboBox::from_id_salt("out_dev")
                                                .width(ui.available_width())
                                                .selected_text(cur_out)
                                                .show_ui(ui, |ui| {
                                                    if ui
                                                        .selectable_value(
                                                            &mut self.settings.output_device,
                                                            String::new(),
                                                            "ค่าเริ่มต้นของระบบ",
                                                        )
                                                        .changed()
                                                    {
                                                        restart_voice = true;
                                                    }
                                                    for d in &output_devs {
                                                        if ui
                                                            .selectable_value(
                                                                &mut self.settings.output_device,
                                                                d.clone(),
                                                                d,
                                                            )
                                                            .changed()
                                                        {
                                                            restart_voice = true;
                                                        }
                                                    }
                                                });
                                            ui.add_space(12.0);
                                            field_label(ui, "ระดับเสียงไมโครโฟน (Input Volume)");
                                            let mut in_pct = (self.settings.input_volume * 100.0).round();
                                            if ui.add(egui::Slider::new(&mut in_pct, 0.0..=200.0).suffix("%")).changed()
                                            {
                                                self.settings.input_volume = in_pct / 100.0;
                                                voice_flags_dirty = true;
                                            }
                                            ui.add_space(8.0);
                                            field_label(ui, "ระดับเสียงลำโพง (Output Volume)");
                                            let mut out_pct = (self.settings.output_volume * 100.0).round();
                                            if ui
                                                .add(egui::Slider::new(&mut out_pct, 0.0..=200.0).suffix("%"))
                                                .changed()
                                            {
                                                self.settings.output_volume = out_pct / 100.0;
                                                voice_flags_dirty = true;
                                            }
                                        });
                                        ui.add_space(8.0);
                                        glass_frame(BG_USERBAR, 12, Margin::same(14)).show(ui, |ui| {
                                            field_label(ui, "โหมดการรับเสียง (Input Mode)");
                                            ui.horizontal(|ui| {
                                                if ui
                                                    .selectable_value(
                                                        &mut self.settings.push_to_talk,
                                                        false,
                                                        "ตรวจจับเสียงพูดอัตโนมัติ (Voice Activity)",
                                                    )
                                                    .changed()
                                                {
                                                    voice_flags_dirty = true;
                                                }
                                                if ui
                                                    .selectable_value(
                                                        &mut self.settings.push_to_talk,
                                                        true,
                                                        "กดปุ่มเพื่อพูด (Push to Talk)",
                                                    )
                                                    .changed()
                                                {
                                                    voice_flags_dirty = true;
                                                }
                                            });
                                            ui.add_space(10.0);
                                            if self.settings.push_to_talk {
                                                field_label(ui, "ปุ่มสำหรับ Push to Talk");
                                                egui::ComboBox::from_id_salt("ptt_key")
                                                    .selected_text(&self.settings.ptt_key)
                                                    .show_ui(ui, |ui| {
                                                        for k in ["F2", "F4", "F8", "Space", "Tab"] {
                                                            ui.selectable_value(
                                                                &mut self.settings.ptt_key,
                                                                k.to_string(),
                                                                k,
                                                            );
                                                        }
                                                    });
                                            } else {
                                                field_label(ui, "ความไวในการตรวจจับเสียงพูด (VAD Threshold)");
                                                if ui
                                                    .add(
                                                        egui::Slider::new(
                                                            &mut self.settings.vad_threshold,
                                                            0.002..=0.06,
                                                        )
                                                        .fixed_decimals(3),
                                                    )
                                                    .changed()
                                                {
                                                    voice_flags_dirty = true;
                                                }
                                            }
                                            ui.add_space(10.0);
                                            field_label(ui, "ระดับเสียงไมค์สด");
                                            match level {
                                                Some(l) => {
                                                    let (r, _) = ui.allocate_exact_size(
                                                        vec2(ui.available_width(), 12.0),
                                                        Sense::hover(),
                                                    );
                                                    ui.painter().rect_filled(r, 6.0, BG_INPUT);
                                                    let lvl = (l * 8.0).clamp(0.0, 1.0);
                                                    let thresh_x = r.left()
                                                        + (self.settings.vad_threshold * 8.0).clamp(0.0, 1.0)
                                                            * r.width();
                                                    ui.painter().rect_filled(
                                                        Rect::from_min_size(r.min, vec2(lvl * r.width(), 12.0)),
                                                        6.0,
                                                        if l > self.settings.vad_threshold { GREEN } else { YELLOW },
                                                    );
                                                    ui.painter().vline(
                                                        thresh_x,
                                                        r.y_range(),
                                                        Stroke::new(2.0_f32, Color32::WHITE),
                                                    );
                                                }
                                                None => {
                                                    ui.label(
                                                        RichText::new("เข้าห้องเสียงก่อนเพื่อทดสอบไมค์และดูระดับเสียงสด")
                                                            .color(MUTED),
                                                    );
                                                }
                                            }
                                            if in_voice {
                                                ui.add_space(8.0);
                                                if ui.button("รีเชื่อมต่ออุปกรณ์เสียง").clicked()
                                                {
                                                    restart_voice = true;
                                                }
                                            }
                                        });
                                    }
                                    SettingsTab::TextAndImages => {
                                        ui.label(
                                            RichText::new("ข้อความและรูปภาพ")
                                                .size(18.0)
                                                .family(bold())
                                                .color(TEXT_BRIGHT),
                                        );
                                        ui.add_space(10.0);
                                        toggle_row(
                                            ui,
                                            "แสดงรูปภาพอัตโนมัติในแชท",
                                            "โหลดและแสดงตัวอย่างรูปภาพที่ส่งในแชททันที (ถ้าปิดจะแสดงเป็นไฟล์ให้คลิกเปิด)",
                                            &mut self.settings.auto_render_images,
                                            accent,
                                        );
                                        toggle_row(
                                            ui,
                                            "แสดงพรีวิวข้อความที่ตอบกลับ",
                                            "แสดงตัวอย่างข้อความต้นทางเหนือข้อความที่ตอบกลับ",
                                            &mut self.settings.show_reply_preview,
                                            accent,
                                        );
                                        toggle_row(
                                            ui,
                                            "แสดงสถานะข้อความของสมาชิก",
                                            "แสดง Custom Status ใต้ชื่อผู้ใช้ในแถบ DM และรายชื่อสมาชิก",
                                            &mut self.settings.show_member_status,
                                            accent,
                                        );
                                        toggle_row(
                                            ui,
                                            "แสดงป้ายบทบาท (เจ้าของ / ผู้ดูแล)",
                                            "แสดงไอคอนมงกุฎและป้ายผู้ดูแลข้างชื่อสมาชิกในเซิร์ฟเวอร์",
                                            &mut self.settings.show_role_badges,
                                            accent,
                                        );
                                        toggle_row(
                                            ui,
                                            "กด Enter เพื่อส่งข้อความทันที",
                                            "ถ้าปิดจะใช้ Cmd + Enter เพื่อส่งข้อความ และกด Enter เพื่อขึ้นบรรทัดใหม่",
                                            &mut self.settings.enter_to_send,
                                            accent,
                                        );
                                    }
                                    SettingsTab::Keybinds => {
                                        ui.label(RichText::new("คีย์ลัด").size(18.0).family(bold()).color(TEXT_BRIGHT));
                                        ui.add_space(10.0);
                                        toggle_row(
                                            ui,
                                            "เปิดใช้งานคีย์ลัดทั้งแอป",
                                            "อนุญาตให้ใช้คีย์ลัดควบคุมไมค์ หูฟัง ค้นหาเร็ว และเปิดตั้งค่า",
                                            &mut self.settings.enable_shortcuts,
                                            accent,
                                        );
                                        glass_frame(BG_USERBAR, 12, Margin::same(14)).show(ui, |ui| {
                                            for (title, keys) in [
                                                ("เปิด/ปิดหน้าตั้งค่า", "Cmd + ,"),
                                                ("ค้นหาหรือเริ่มแชทเร็ว (Quick Switcher)", "Cmd + K"),
                                                ("ปิด/เปิดไมโครโฟน", "Cmd + Shift + M"),
                                                ("ปิด/เปิดเสียงลำโพง", "Cmd + Shift + D"),
                                                ("แก้ไขข้อความล่าสุดของตัวเอง (เมื่อช่องพิมพ์ว่าง)", "Arrow Up"),
                                                ("ยกเลิกการตอบกลับ / ปิดหน้าต่าง", "Esc"),
                                                (
                                                    "ส่งข้อความ",
                                                    if self.settings.enter_to_send { "Enter" } else { "Cmd + Enter" },
                                                ),
                                            ] {
                                                ui.horizontal(|ui| {
                                                    ui.label(RichText::new(title).color(TEXT));
                                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                        keycap(ui, keys);
                                                    });
                                                });
                                                ui.add_space(6.0);
                                            }
                                        });
                                    }
                                }
                            });
                        });
                    });
                });

                if refresh_audio {
                    self.refresh_audio_devices();
                    self.toast("รีเฟรชรายการอุปกรณ์เสียงแล้ว", false);
                }
                if voice_flags_dirty {
                    self.apply_voice_flags();
                }
                if restart_voice {
                    self.restart_voice_if_active();
                    self.toast("อัปเดตอุปกรณ์เสียงแล้ว", false);
                }
                if test_notify {
                    notify("Kora", "ทดสอบการแจ้งเตือนสำเร็จ!");
                    self.toast("ส่งการแจ้งเตือนทดสอบแล้ว", false);
                }
                if reset_settings {
                    self.settings = AppSettings::default();
                    self.apply_voice_flags();
                    self.toast("รีเซ็ตการตั้งค่าเป็นค่าเริ่มต้นแล้ว", false);
                }
                if let Some(st) = new_status {
                    self.my_status = st;
                    self.send(ClientMsg::SetStatus { status: st });
                    self.toast(format!("เปลี่ยนสถานะเป็น {}", st.label()), false);
                }
            }
            Modal::Confirm { title, body, action } => {
                let t = title.clone();
                let mut cancelled = false;
                keep = modal_ok(ctx, &t, 420.0, |ui| {
                    ui.label(RichText::new(body.as_str()).color(TEXT));
                    ui.add_space(16.0);
                    ui.horizontal(|ui| {
                        if ui.add(egui::Button::new("ยกเลิก").frame(false)).clicked() {
                            cancelled = true;
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .add(
                                    egui::Button::new(RichText::new("ยืนยัน").color(Color32::WHITE).family(bold()))
                                        .fill(RED)
                                        .stroke(Stroke::new(1.0_f32, GLASS_BORDER_STRONG))
                                        .corner_radius(10)
                                        .min_size(vec2(100.0, 36.0)),
                                )
                                .clicked()
                            {
                                send = Some(action.clone());
                            }
                        });
                    });
                });
                if cancelled {
                    keep = false;
                }
            }
        }

        if logout {
            self.logout();
            return;
        }
        let is_settings = matches!(modal, Modal::Settings { .. });
        if let Some(m) = send {
            self.send(m);
            if !is_settings {
                keep = false;
            }
        }
        if let Some(n) = next {
            self.modal = Some(n);
        } else if keep {
            self.modal = Some(modal);
        }
    }
}

fn modal_ok(ctx: &egui::Context, title: &str, width: f32, add: impl FnOnce(&mut egui::Ui)) -> bool {
    modal(ctx, title, width, add)
}
