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

pub const EMOJIS: [&str; 40] = [
    "😀", "😂", "🤣", "😊", "😍", "🥰", "😎", "🤔", "😅", "😭", "😢", "😡", "😱", "🥳", "😴", "🤯", "👍", "👎", "👏",
    "🙏", "💪", "👀", "🔥", "🎉", "❤", "💔", "💯", "✅", "❌", "⭐", "🚀", "🦀", "☕", "🍕", "🍜", "🎮", "💻", "📌",
    "😆", "🤝",
];

fn ring(bg: Color32) -> AvatarOpts {
    AvatarOpts { status: None, speaking: false, ring_bg: bg }
}

fn section_label(ui: &mut egui::Ui, text: impl Into<String>) {
    ui.label(RichText::new(text.into()).size(11.5).family(bold()).color(MUTED));
}

fn icon_button(ui: &mut egui::Ui, icon: &str, tip: &str, color: Color32) -> egui::Response {
    ui.add(egui::Button::new(RichText::new(icon).size(17.0).color(color)).frame(false)).on_hover_text(tip)
}

fn primary_button(ui: &mut egui::Ui, text: &str, color: Color32) -> bool {
    ui.add(
        egui::Button::new(RichText::new(text).color(Color32::WHITE))
            .fill(color)
            .min_size(vec2(ui.available_width(), 38.0)),
    )
    .clicked()
}

fn field_label(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).size(11.5).family(bold()).color(MUTED));
    ui.add_space(2.0);
}

fn text_field(ui: &mut egui::Ui, value: &mut String, hint: &str, password: bool) -> egui::Response {
    ui.add(
        TextEdit::singleline(value)
            .desired_width(f32::INFINITY)
            .margin(vec2(10.0, 9.0))
            .password(password)
            .hint_text(hint),
    )
}

fn badge(p: &egui::Painter, center: egui::Pos2, n: u32) {
    let text = if n > 99 { "99+".to_string() } else { n.to_string() };
    let w = 16.0f32.max(8.0 + 7.0 * text.len() as f32);
    let r = Rect::from_center_size(center, vec2(w, 16.0));
    p.rect_filled(r.expand(2.5), 10.0, BG_SERVERS);
    p.rect_filled(r, 8.0, RED);
    p.text(r.center(), Align2::CENTER_CENTER, text, FontId::proportional(11.0), Color32::WHITE);
}

/// Dimmed full-screen backdrop + centered window. Returns false when dismissed.
fn modal(ctx: &egui::Context, title: &str, width: f32, add: impl FnOnce(&mut egui::Ui)) -> bool {
    let mut open = true;
    egui::Area::new(Id::unique("modal_bg")).fixed_pos(pos2(0.0, 0.0)).order(egui::Order::Middle).show(ctx, |ui| {
        let screen = ctx.content_rect();
        let r = ui.allocate_rect(screen, Sense::click());
        ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(170));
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
        .frame(Frame::window(&ctx.global_style()).fill(BG_CHAT).inner_margin(Margin::same(20)).corner_radius(8))
        .show(ctx, add);
    open
}

impl App {
    pub fn ui_root(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.window_focused = ctx.input(|i| i.focused);
        self.handle_events(&ctx);
        self.tick();
        match self.screen {
            Screen::Auth => self.auth_screen(ui),
            Screen::Connecting => self.connecting_screen(ui),
            Screen::Main => self.main_screen(ui),
        }
        self.toast_ui(&ctx);
        // keep animations / typing / speaking indicators fresh
        let busy = self.voice_channel.is_some() || self.typing.values().any(|t| !t.is_empty()) || self.toast.is_some();
        ctx.request_repaint_after(Duration::from_millis(if busy { 120 } else { 1000 }));
    }

    // ================================================================ auth

    fn auth_screen(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        egui::CentralPanel::default().frame(Frame::new().fill(BG_SERVERS)).show(ui, |ui| {
            let full = ui.max_rect();
            let p = ui.painter();
            for (pos, r, a) in [((0.15, 0.2), 0.45, 0.22), ((0.85, 0.85), 0.55, 0.18), ((0.7, 0.1), 0.25, 0.12)] {
                let c = full.lerp_inside(vec2(pos.0, pos.1));
                let radius = full.width() * r;
                for i in 0..12 {
                    let t = i as f32 / 12.0;
                    p.circle_filled(c, radius * (1.0 - t), ACCENT.gamma_multiply(a * 0.12));
                }
            }
            let card_w = 460.0;
            let avail = ui.available_rect_before_wrap();
            let h = if self.register_mode { 560.0 } else { 500.0 };
            let card = Rect::from_center_size(avail.center(), vec2(card_w, h));
            ui.scope_builder(egui::UiBuilder::new().max_rect(card), |ui| {
                Frame::new().fill(BG_CHAT).corner_radius(8).inner_margin(Margin::same(32)).show(ui, |ui| {
                    ui.set_width(card_w - 64.0);
                    ui.vertical_centered(|ui| {
                        let title = if self.register_mode {
                            "สร้างบัญชี  Create an account"
                        } else {
                            "ยินดีต้อนรับ!  Welcome back!"
                        };
                        ui.label(RichText::new(title).size(23.0).family(bold()).color(TEXT_BRIGHT));
                        ui.label(RichText::new("FerroChat — built with Rust 🦀").color(MUTED));
                    });
                    ui.add_space(18.0);
                    field_label(ui, "USERNAME");
                    let r1 = text_field(ui, &mut self.username, "ชื่อผู้ใช้", false);
                    ui.add_space(10.0);
                    field_label(ui, "PASSWORD");
                    let r2 = text_field(ui, &mut self.password, "รหัสผ่าน (อย่างน้อย 6 ตัว)", true);
                    let mut enter = (r1.lost_focus() || r2.lost_focus()) && ui.input(|i| i.key_pressed(Key::Enter));
                    if self.register_mode {
                        ui.add_space(10.0);
                        field_label(ui, "CONFIRM PASSWORD");
                        let r3 = text_field(ui, &mut self.password2, "ยืนยันรหัสผ่าน", true);
                        enter |= r3.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    }
                    ui.add_space(10.0);
                    ui.add_enabled_ui(!self.host_server, |ui| {
                        field_label(ui, "SERVER ADDRESS");
                        text_field(ui, &mut self.address, "192.168.1.10:7878", false);
                    });
                    ui.add_space(6.0);
                    ui.checkbox(
                        &mut self.host_server,
                        RichText::new(format!("เปิดเซิร์ฟเวอร์บนเครื่องนี้ (host on port {DEFAULT_PORT})")).color(TEXT),
                    );
                    ui.add_space(14.0);
                    let label = if self.register_mode { "Continue" } else { "Log In" };
                    if primary_button(ui, label, ACCENT) || enter {
                        self.submit_auth(&ctx);
                    }
                    if let Some(e) = &self.auth_error {
                        ui.add_space(8.0);
                        ui.colored_label(RED, e);
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        let (q, a) = if self.register_mode {
                            ("Already have an account?", "Log In")
                        } else {
                            ("Need an account?", "Register")
                        };
                        ui.label(RichText::new(q).color(MUTED));
                        if ui.link(RichText::new(a).color(LINK)).clicked() {
                            self.register_mode = !self.register_mode;
                            self.auth_error = None;
                        }
                    });
                });
            });
        });
    }

    fn connecting_screen(&mut self, ui: &mut egui::Ui) {
        egui::CentralPanel::default().frame(Frame::new().fill(BG_SERVERS)).show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(ui.available_height() / 2.0 - 60.0);
                ui.add(egui::Spinner::new().size(40.0).color(ACCENT));
                ui.add_space(12.0);
                ui.label(RichText::new("Connecting…").size(18.0).color(TEXT_BRIGHT));
                ui.label(RichText::new(self.conn_key.clone()).color(MUTED));
                if let Some(e) = &self.last_error {
                    ui.add_space(6.0);
                    ui.label(RichText::new(format!("ยังเชื่อมต่อไม่ได้ กำลังลองใหม่… ({e})")).color(RED).size(12.5));
                }
                ui.add_space(12.0);
                if ui.button("Cancel").clicked() {
                    self.net = None;
                    self.screen = Screen::Auth;
                }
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

        egui::Panel::left("guilds")
            .exact_size(72.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::new().fill(BG_SERVERS).inner_margin(Margin::symmetric(0, 12)))
            .show(ui, |ui| self.guild_bar(ui));

        egui::Panel::left("sidebar")
            .exact_size(240.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::new().fill(BG_SIDEBAR))
            .show(ui, |ui| self.sidebar(ui));

        let in_dm = self.current_channel.is_some_and(|c| self.dm(c).is_some());
        let show_right = self.search_results.is_some() || (self.show_members && self.current_channel.is_some());
        if show_right {
            egui::Panel::right("right")
                .exact_size(if self.search_results.is_some() { 360.0 } else { 260.0 })
                .resizable(false)
                .show_separator_line(false)
                .frame(Frame::new().fill(BG_SIDEBAR).inner_margin(Margin::symmetric(8, 12)))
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

        if let Some(ch) = self.current_channel {
            egui::Panel::top("chat_header")
                .exact_size(48.0)
                .show_separator_line(true)
                .frame(Frame::new().fill(BG_CHAT).inner_margin(Margin::symmetric(16, 0)))
                .show(ui, |ui| self.chat_header(ui, ch));
            egui::Panel::bottom("composer")
                .show_separator_line(false)
                .frame(Frame::new().fill(BG_CHAT).inner_margin(Margin { left: 16, right: 16, top: 0, bottom: 4 }))
                .show(ui, |ui| self.composer(ui, ch));
            egui::CentralPanel::default().frame(Frame::new().fill(BG_CHAT)).show(ui, |ui| self.message_list(ui, ch));
        } else {
            egui::CentralPanel::default()
                .frame(Frame::new().fill(BG_CHAT).inner_margin(Margin::same(24)))
                .show(ui, |ui| self.people_page(ui));
        }

        if ctx.input(|i| !i.raw.hovered_files.is_empty()) && self.current_channel.is_some() {
            egui::Area::new(Id::unique("drop_overlay")).fixed_pos(pos2(0.0, 0.0)).order(egui::Order::Foreground).show(
                &ctx,
                |ui| {
                    let r = ctx.content_rect();
                    ui.painter().rect_filled(r, 0.0, Color32::from_black_alpha(160));
                    ui.painter().text(
                        r.center(),
                        Align2::CENTER_CENTER,
                        "📎 วางไฟล์เพื่ออัปโหลด / Drop to upload",
                        FontId::proportional(26.0),
                        Color32::WHITE,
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
        label: &str,
        selected: bool,
        unread: bool,
        mentions: u32,
        fill: Color32,
    ) -> egui::Response {
        let (rect, resp) = ui.allocate_exact_size(vec2(72.0, 48.0), Sense::click());
        let icon = Rect::from_center_size(rect.center(), vec2(48.0, 48.0));
        let hovered = resp.hovered();
        let rounding = if selected || hovered { 16 } else { 24 };
        let p = ui.painter();
        p.rect_filled(icon, CornerRadius::same(rounding), if selected || hovered { fill } else { BG_SIDEBAR });
        p.text(icon.center(), Align2::CENTER_CENTER, label, FontId::proportional(16.0), TEXT_BRIGHT);
        let pill_h = if selected {
            40.0
        } else if hovered {
            20.0
        } else if unread {
            8.0
        } else {
            0.0
        };
        if pill_h > 0.0 {
            let pill = Rect::from_center_size(pos2(rect.left() + 2.0, rect.center().y), vec2(8.0, pill_h));
            p.rect_filled(pill, 4.0, Color32::WHITE);
        }
        if mentions > 0 {
            badge(p, icon.right_bottom() - vec2(6.0, 6.0), mentions);
        }
        resp
    }

    fn guild_bar(&mut self, ui: &mut egui::Ui) {
        ScrollArea::vertical().scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(
            ui,
            |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                // Home / DMs
                let dm_mentions: u32 =
                    self.dms.iter().map(|d| self.mention_counts.get(&d.channel_id).copied().unwrap_or(0)).sum();
                let r = Self::guild_icon(ui, "💬", self.view == View::Home, false, dm_mentions, ACCENT);
                if r.on_hover_text("Direct Messages").clicked() {
                    self.open_home();
                }
                let (sep, _) = ui.allocate_exact_size(vec2(72.0, 2.0), Sense::hover());
                ui.painter().rect_filled(Rect::from_center_size(sep.center(), vec2(32.0, 2.0)), 1.0, BG_INPUT);

                let servers: Vec<(i64, String, bool, u32)> = self
                    .servers
                    .iter()
                    .map(|s| {
                        let unread = s.channels.iter().any(|c| self.unread.contains(&c.id));
                        let m = s.channels.iter().map(|c| self.mention_counts.get(&c.id).copied().unwrap_or(0)).sum();
                        (s.id, s.name.clone(), unread, m)
                    })
                    .collect();
                for (id, name, unread, mentions) in servers {
                    let r =
                        Self::guild_icon(ui, &initials(&name), self.view == View::Server(id), unread, mentions, ACCENT);
                    if r.on_hover_text(&name).clicked() {
                        self.open_server(id);
                    }
                }
                // add server
                let (rect, resp) = ui.allocate_exact_size(vec2(72.0, 48.0), Sense::click());
                let icon = Rect::from_center_size(rect.center(), vec2(48.0, 48.0));
                let hov = resp.hovered();
                ui.painter().rect_filled(
                    icon,
                    CornerRadius::same(if hov { 16 } else { 24 }),
                    if hov { GREEN } else { BG_SIDEBAR },
                );
                ui.painter().text(
                    icon.center(),
                    Align2::CENTER_CENTER,
                    "+",
                    FontId::proportional(26.0),
                    if hov { Color32::WHITE } else { GREEN },
                );
                if resp.on_hover_text("Add a Server").clicked() {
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
            .frame(Frame::new().fill(BG_USERBAR).inner_margin(Margin::symmetric(8, 6)))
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
            ui.painter().rect_filled(rect, 0.0, BG_HOVER);
        }
        ui.painter().text(
            pos2(rect.left() + 16.0, rect.center().y),
            Align2::LEFT_CENTER,
            title,
            FontId::proportional(15.5),
            TEXT_BRIGHT,
        );
        if clickable {
            let arrow = if self.server_menu_open { "×" } else { "⌄" };
            ui.painter().text(
                pos2(rect.right() - 18.0, rect.center().y),
                Align2::CENTER_CENTER,
                arrow,
                FontId::proportional(16.0),
                TEXT,
            );
        }
        ui.painter().hline(rect.x_range(), rect.bottom(), Stroke::new(1.0_f32, BG_SERVERS));
        clickable.then_some(resp)
    }

    fn row_bg(ui: &mut egui::Ui, height: f32, selected: bool) -> (Rect, egui::Response) {
        let (row, resp) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
        let inner =
            Rect::from_min_max(pos2(row.left() + 8.0, row.top() + 1.0), pos2(row.right() - 8.0, row.bottom() - 1.0));
        if selected {
            ui.painter().rect_filled(inner, 4.0, BG_SELECTED);
        } else if resp.hovered() {
            ui.painter().rect_filled(inner, 4.0, BG_HOVER);
        }
        (inner, resp)
    }

    fn dm_sidebar(&mut self, ui: &mut egui::Ui) {
        Frame::new().inner_margin(Margin::symmetric(10, 0)).show(ui, |ui| {
            ui.set_height(48.0);
            ui.centered_and_justified(|ui| {
                if ui
                    .add(
                        egui::Button::new(RichText::new("Find or start a conversation").color(MUTED).size(13.0))
                            .fill(BG_SERVERS),
                    )
                    .clicked()
                {
                    self.modal = Some(Modal::NewDm { filter: String::new() });
                }
            });
        });
        let r = ui.max_rect();
        ui.painter().hline(r.x_range(), r.top() + 48.0, Stroke::new(1.0_f32, BG_SERVERS));
        ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
            ui.add_space(8.0);
            let (row, resp) = Self::row_bg(ui, 40.0, self.current_channel.is_none());
            ui.painter().text(
                pos2(row.left() + 12.0, row.center().y),
                Align2::LEFT_CENTER,
                "👥",
                FontId::proportional(18.0),
                TEXT,
            );
            ui.painter().text(
                pos2(row.left() + 44.0, row.center().y),
                Align2::LEFT_CENTER,
                "People",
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
                section_label(ui, "DIRECT MESSAGES");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add_space(12.0);
                    if icon_button(ui, "+", "Create DM", MUTED).clicked() {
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
                    AvatarOpts {
                        status: Some(self.status_of(uid)),
                        speaking: false,
                        ring_bg: if selected { BG_SELECTED } else { BG_SIDEBAR },
                    },
                );
                let name_col = if selected || unread { TEXT_BRIGHT } else { MUTED };
                let cs = self.users.get(&uid).map(|u| u.custom_status.clone()).unwrap_or_default();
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
                if let Some(n) = self.mention_counts.get(&cid).copied().filter(|n| *n > 0) {
                    badge(ui.painter(), pos2(row.right() - 16.0, row.center().y), n);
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
            Frame::new()
                .fill(BG_FLOAT)
                .corner_radius(6)
                .inner_margin(Margin::same(6))
                .outer_margin(Margin::same(8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let item = |ui: &mut egui::Ui, text: &str, color: Color32| {
                        ui.add_sized(
                            [ui.available_width(), 30.0],
                            egui::Button::new(RichText::new(text).color(color)).frame(false),
                        )
                        .clicked()
                    };
                    if item(ui, "👋  Invite People", LINK) {
                        self.modal = Some(Modal::Invite { server_id: sid, code: None });
                        self.send(ClientMsg::CreateInvite { server_id: sid });
                        self.server_menu_open = false;
                    }
                    if role >= Role::Admin {
                        if item(ui, "⚙  Server Settings", TEXT) {
                            self.modal = Some(Modal::ServerSettings { server_id: sid, name: server.name.clone() });
                            self.server_menu_open = false;
                        }
                        if item(ui, "＃  Create Channel", TEXT) {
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
                        if item(ui, "🗑  Delete Server", RED) {
                            self.modal = Some(Modal::Confirm {
                                title: format!("Delete '{}'", server.name),
                                body: "ลบเซิร์ฟเวอร์นี้ถาวร ข้อความทั้งหมดจะหายไป\nThis cannot be undone.".into(),
                                action: ClientMsg::DeleteServer { server_id: sid },
                            });
                            self.server_menu_open = false;
                        }
                    } else if item(ui, "🚪  Leave Server", RED) {
                        self.modal = Some(Modal::Confirm {
                            title: format!("Leave '{}'", server.name),
                            body: "คุณจะออกจากเซิร์ฟเวอร์นี้ (กลับเข้ามาได้ด้วย invite)".into(),
                            action: ClientMsg::LeaveServer { server_id: sid },
                        });
                        self.server_menu_open = false;
                    }
                });
        }

        ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
            for kind in [ChannelKind::Text, ChannelKind::Voice] {
                ui.add_space(16.0);
                ui.horizontal(|ui| {
                    ui.add_space(16.0);
                    section_label(ui, if kind == ChannelKind::Text { "TEXT CHANNELS" } else { "VOICE CHANNELS" });
                    if role >= Role::Admin {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.add_space(12.0);
                            if icon_button(ui, "+", "Create Channel", MUTED).clicked() {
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
                    let (row, resp) = Self::row_bg(ui, 34.0, selected);
                    let p = ui.painter();
                    let icon = if kind == ChannelKind::Text { "#" } else { "🔊" };
                    p.text(
                        pos2(row.left() + 12.0, row.center().y),
                        Align2::LEFT_CENTER,
                        icon,
                        FontId::proportional(if kind == ChannelKind::Text { 20.0 } else { 15.0 }),
                        MUTED,
                    );
                    let col = if selected || unread { TEXT_BRIGHT } else { MUTED };
                    p.text(
                        pos2(row.left() + 34.0, row.center().y),
                        Align2::LEFT_CENTER,
                        &ch.name,
                        FontId::proportional(15.0),
                        col,
                    );
                    if unread && !selected {
                        p.rect_filled(
                            Rect::from_center_size(pos2(row.left() - 8.0, row.center().y), vec2(8.0, 8.0)),
                            4.0,
                            Color32::WHITE,
                        );
                    }
                    if let Some(n) = self.mention_counts.get(&ch.id).copied().filter(|n| *n > 0) {
                        badge(p, pos2(row.right() - 16.0, row.center().y), n);
                    }
                    if resp.clicked() {
                        self.open_channel(ch.id);
                    }
                    if role >= Role::Admin {
                        let ch2 = ch.clone();
                        resp.context_menu(|ui| {
                            if ui.button("✏  Edit Channel").clicked() {
                                self.modal = Some(Modal::EditChannel {
                                    channel_id: ch2.id,
                                    name: ch2.name.clone(),
                                    topic: ch2.topic.clone(),
                                });
                                ui.close();
                            }
                            if ui.button(RichText::new("🗑  Delete Channel").color(RED)).clicked() {
                                self.modal = Some(Modal::Confirm {
                                    title: format!("Delete '{}'", ch2.name),
                                    body: "ลบห้องนี้และข้อความทั้งหมด / Delete this channel and all its messages?".into(),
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
                                AvatarOpts { status: None, speaking, ring_bg: BG_SIDEBAR },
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
                                    "🎧",
                                    FontId::proportional(12.0),
                                    RED,
                                );
                                x -= 18.0;
                            }
                            if vm.muted {
                                ui.painter().text(
                                    pos2(x, r.center().y),
                                    Align2::CENTER_CENTER,
                                    "🔇",
                                    FontId::proportional(12.0),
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
                ui.label(RichText::new("● Voice Connected").color(GREEN).family(bold()).size(13.5));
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
                if icon_button(ui, "📞", "Disconnect", RED).clicked() {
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
                    ring_bg: BG_USERBAR,
                },
            );
            if r.on_hover_text("Set status").clicked() {
                self.status_menu_open = true;
            }
            ui.vertical(|ui| {
                ui.add_space(2.0);
                ui.label(RichText::new(self.user_name(me.id)).family(bold()).color(TEXT_BRIGHT).size(14.0));
                let sub = if !self.connected {
                    "Reconnecting…".to_string()
                } else if !me.custom_status.is_empty() {
                    me.custom_status.clone()
                } else {
                    self.my_status.label().to_string()
                };
                ui.label(RichText::new(sub).small().color(MUTED));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                if icon_button(ui, "⚙", "User Settings", TEXT).clicked() {
                    self.modal = Some(Modal::Settings {
                        tab: SettingsTab::Profile,
                        display_name: me.display_name.clone(),
                        about: me.about.clone(),
                        custom_status: me.custom_status.clone(),
                        color: me.color,
                        old_pw: String::new(),
                        new_pw: String::new(),
                    });
                }
                if icon_button(
                    ui,
                    "🎧",
                    if self.deafened { "Undeafen" } else { "Deafen" },
                    if self.deafened { RED } else { TEXT },
                )
                .clicked()
                {
                    self.deafened = !self.deafened;
                    self.apply_voice_flags();
                }
                let mic = if self.muted || self.deafened { "🔇" } else { "🎤" };
                if icon_button(
                    ui,
                    mic,
                    if self.muted { "Unmute" } else { "Mute" },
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
                        AvatarOpts { status: Some(self.status_of(uid)), speaking: false, ring_bg: BG_CHAT },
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
                        .desired_width(160.0)
                        .hint_text("🔍 Search")
                        .margin(vec2(6.0, 4.0)),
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
                    "👥",
                    if dm_partner.is_some() { "Toggle profile" } else { "Toggle member list" },
                    if self.show_members { TEXT_BRIGHT } else { MUTED },
                )
                .clicked()
                {
                    self.show_members = !self.show_members;
                }
                if icon_button(ui, "📌", "Pinned messages", if self.pins.is_some() { TEXT_BRIGHT } else { MUTED })
                    .clicked()
                {
                    if self.pins.is_some() {
                        self.pins = None;
                    } else {
                        self.send(ClientMsg::FetchPins { channel_id: ch });
                        self.pins = Some((ch, vec![]));
                    }
                }
                if let Some(h) = &self.hosting {
                    ui.label(RichText::new(format!("Hosting {h}")).color(GREEN).size(12.0))
                        .on_hover_text("เพื่อนในวง Wi-Fi/LAN เดียวกันใส่ address นี้ตอนล็อกอิน");
                }
                if !self.connected {
                    ui.label(RichText::new("● reconnecting…").color(RED));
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
                    } else if ui.button("⬆  Load older messages").clicked() {
                        load_older = true;
                    }
                });
            } else {
                Frame::new().inner_margin(Margin::symmetric(16, 8)).show(ui, |ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(68.0, 68.0), Sense::hover());
                    ui.painter().circle_filled(r.center(), 34.0, BG_INPUT);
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
                        ui.label(
                            RichText::new(format!(
                                "This is the beginning of your direct message history with {title}."
                            ))
                            .color(MUTED),
                        );
                    } else {
                        ui.label(
                            RichText::new(format!("Welcome to {title}!")).size(28.0).family(bold()).color(TEXT_BRIGHT),
                        );
                        ui.label(RichText::new(format!("This is the start of the {title} channel.")).color(MUTED));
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
                        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 16.0), Sense::hover());
                        ui.painter().hline(
                            (r.left() + 16.0)..=(r.right() - 16.0),
                            r.center().y,
                            Stroke::new(1.0_f32, BG_INPUT),
                        );
                        let label = d.format("%d %B %Y").to_string();
                        let g = ui.painter().layout_no_wrap(label.clone(), FontId::proportional(11.5), MUTED);
                        let bg = Rect::from_center_size(r.center(), g.size() + vec2(12.0, 2.0));
                        ui.painter().rect_filled(bg, 0.0, BG_CHAT);
                        ui.painter().text(r.center(), Align2::CENTER_CENTER, label, FontId::proportional(11.5), MUTED);
                    }
                    prev_day = day;
                    prev = None;
                }
                let grouped = m.reply_to.is_none()
                    && prev.is_some_and(|p| p.author_id == m.author_id && m.timestamp - p.timestamp < 420);
                if !grouped {
                    ui.add_space(12.0);
                }
                let bg_idx = ui.painter().add(Shape::Noop);
                let top = ui.cursor().top();
                let is_mine = m.author_id == me;
                let editing_this = self.editing.as_ref().is_some_and(|(id, _)| *id == m.id);
                let mentioned = markdown::mentions(&m.content, &my_username)
                    || m.reply_to.as_ref().is_some_and(|r| r.author_id == me && m.author_id != me);

                // reply preview line
                if let Some(rp) = &m.reply_to {
                    ui.horizontal(|ui| {
                        ui.add_space(36.0);
                        ui.label(RichText::new("╭─").color(MUTED));
                        avatar(ui, &self.user_name(rp.author_id), self.user_color(rp.author_id), 16.0, ring(BG_CHAT));
                        ui.label(
                            RichText::new(format!("@{}", self.user_name(rp.author_id)))
                                .color(rgb(self.user_color(rp.author_id)))
                                .size(13.0),
                        );
                        let snippet: String = rp.content.chars().take(80).collect();
                        ui.add(
                            egui::Label::new(
                                RichText::new(if snippet.is_empty() { "📎 attachment".into() } else { snippet })
                                    .color(MUTED)
                                    .size(13.0),
                            )
                            .truncate(),
                        );
                    });
                }

                ui.horizontal_top(|ui| {
                    ui.add_space(16.0);
                    if grouped {
                        let (r, _) = ui.allocate_exact_size(vec2(40.0, 20.0), Sense::hover());
                        if ui.rect_contains_pointer(Rect::from_min_max(
                            pos2(ui.max_rect().left(), r.top()),
                            pos2(ui.max_rect().right(), r.bottom() + 4.0),
                        )) {
                            ui.painter().text(
                                r.center(),
                                Align2::CENTER_CENTER,
                                short_time(m.timestamp),
                                FontId::proportional(10.5),
                                MUTED,
                            );
                        }
                    } else {
                        let r =
                            avatar(ui, &self.user_name(m.author_id), self.user_color(m.author_id), 40.0, ring(BG_CHAT));
                        if r.clicked() {
                            profile = Some((m.author_id, r.rect.right_top() + vec2(8.0, 0.0)));
                        }
                    }
                    ui.add_space(14.0);
                    ui.vertical(|ui| {
                        ui.set_max_width(ui.available_width() - 16.0);
                        if !grouped {
                            ui.horizontal(|ui| {
                                let name = self.user_name(m.author_id);
                                let r = ui.add(
                                    egui::Label::new(
                                        RichText::new(&name)
                                            .family(bold())
                                            .size(15.5)
                                            .color(rgb(self.user_color(m.author_id))),
                                    )
                                    .sense(Sense::click()),
                                );
                                if r.clicked() {
                                    profile = Some((m.author_id, r.rect.right_top() + vec2(8.0, 0.0)));
                                }
                                if let Some(sid) = server_id {
                                    match self.role_in(sid, m.author_id) {
                                        Some(Role::Owner) => {
                                            ui.label(RichText::new("👑").size(12.0).color(YELLOW))
                                                .on_hover_text("Server Owner");
                                        }
                                        Some(Role::Admin) => {
                                            ui.label(
                                                RichText::new("ADMIN")
                                                    .size(9.5)
                                                    .family(bold())
                                                    .color(Color32::WHITE)
                                                    .background_color(ACCENT),
                                            );
                                        }
                                        _ => {}
                                    }
                                }
                                ui.label(RichText::new(format_time(m.timestamp)).size(11.5).color(MUTED));
                                if m.pinned {
                                    ui.label(RichText::new("📌").size(11.0)).on_hover_text("Pinned");
                                }
                            });
                        }
                        if editing_this {
                            let (_, buf) = self.editing.as_mut().unwrap();
                            let r = ui.add(TextEdit::multiline(buf).desired_rows(1).desired_width(f32::INFINITY));
                            r.request_focus();
                            ui.label(RichText::new("escape to cancel • enter to save").size(11.0).color(MUTED));
                            if ui.input(|i| i.key_pressed(Key::Escape)) {
                                cancel_edit = true;
                            } else if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
                                action =
                                    Some(ClientMsg::EditMessage { message_id: m.id, content: buf.trim().to_string() });
                                cancel_edit = true;
                            }
                        } else if !m.content.is_empty() {
                            if let Some(uid) = markdown::render(ui, &m.content, &mctx, 15.5) {
                                profile = Some((uid, ui.ctx().pointer_latest_pos().unwrap_or_default()));
                            }
                            if m.edited {
                                ui.label(RichText::new("(edited)").size(10.5).color(MUTED));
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
                                    .fill(if mine { ACCENT.gamma_multiply(0.35) } else { BG_INPUT })
                                    .stroke(Stroke::new(1.0_f32, if mine { ACCENT } else { BG_INPUT }))
                                    .corner_radius(8);
                                    if ui.add(btn).on_hover_text(names.join(", ")).clicked() {
                                        action = Some(ClientMsg::React { message_id: m.id, emoji: r.emoji.clone() });
                                    }
                                }
                                let r = ui.add(
                                    egui::Button::new(RichText::new("☺+").size(13.0).color(MUTED))
                                        .fill(BG_INPUT)
                                        .corner_radius(8),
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
                    pos2(ui.max_rect().left(), top - 2.0),
                    pos2(ui.max_rect().right(), ui.cursor().top()),
                );
                let hovered = ui.rect_contains_pointer(full) && !editing_this;
                if mentioned {
                    ui.painter().set(
                        bg_idx,
                        Shape::Vec(vec![
                            Shape::rect_filled(full, 0.0, MENTION_BG),
                            Shape::rect_filled(
                                Rect::from_min_size(full.min, vec2(2.0, full.height())),
                                0.0,
                                MENTION_BAR,
                            ),
                        ]),
                    );
                } else if hovered {
                    ui.painter().set(bg_idx, Shape::rect_filled(full, 0.0, BG_HOVER));
                }
                if hovered {
                    // floating action bar
                    let mut buttons: Vec<(&str, &str)> = vec![("☺", "Add Reaction"), ("↩", "Reply")];
                    if is_mine {
                        buttons.push(("✏", "Edit"));
                    }
                    if can_mod {
                        buttons.push(("📌", if m.pinned { "Unpin" } else { "Pin" }));
                    }
                    if is_mine || (can_mod && !is_dm) {
                        buttons.push(("🗑", "Delete"));
                    }
                    let w = 34.0 * buttons.len() as f32 + 8.0;
                    let bar = Rect::from_min_size(pos2(full.right() - w - 20.0, full.top() - 14.0), vec2(w, 30.0));
                    ui.painter().rect_filled(bar, 6.0, BG_CHAT);
                    ui.painter().rect_stroke(bar, 6.0, Stroke::new(1.0_f32, BG_SERVERS), egui::StrokeKind::Inside);
                    for (i, (icon, tip)) in buttons.iter().enumerate() {
                        let br = Rect::from_min_size(
                            pos2(bar.left() + 4.0 + 34.0 * i as f32, bar.top() + 2.0),
                            vec2(32.0, 26.0),
                        );
                        let resp = ui.interact(br, Id::unique(("msgbtn", m.id, i)), Sense::click());
                        if resp.hovered() {
                            ui.painter().rect_filled(br, 4.0, BG_SELECTED);
                        }
                        let col = if *tip == "Delete" { RED } else { TEXT };
                        ui.painter().text(br.center(), Align2::CENTER_CENTER, *icon, FontId::proportional(16.0), col);
                        let resp = resp.on_hover_text(*tip);
                        if resp.clicked() {
                            match *tip {
                                "Add Reaction" => react_picker = Some((m.id, br.left_bottom())),
                                "Reply" => reply = Some(m.clone()),
                                "Edit" => start_edit = Some((m.id, m.content.clone())),
                                "Pin" | "Unpin" => {
                                    action = Some(ClientMsg::SetPinned { message_id: m.id, pinned: !m.pinned })
                                }
                                "Delete" => action = Some(ClientMsg::DeleteMessage { message_id: m.id }),
                                _ => {}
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
        if a.is_image() {
            let img = egui::Image::new(url.clone()).max_size(vec2(420.0, 320.0)).corner_radius(6).sense(Sense::click());
            let r = ui.add(img).on_hover_text(format!("{} — click to open", a.filename));
            if r.clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(url));
            }
        } else {
            Frame::new()
                .fill(BG_SIDEBAR)
                .corner_radius(6)
                .inner_margin(Margin::same(10))
                .stroke(Stroke::new(1.0_f32, BG_SERVERS))
                .show(ui, |ui| {
                    ui.set_max_width(400.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("📄").size(28.0));
                        ui.vertical(|ui| {
                            ui.hyperlink_to(RichText::new(&a.filename).color(LINK).size(15.0), &url);
                            ui.label(RichText::new(human_size(a.size)).color(MUTED).size(12.0));
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if icon_button(ui, "⬇", "Download", TEXT).clicked() {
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
        let send_now =
            has_focus && self.editing.is_none() && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));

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
                Frame::new().fill(BG_SIDEBAR).corner_radius(6).inner_margin(Margin::same(6)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    section_label(ui, "MEMBERS");
                    for u in candidates {
                        let r = ui.horizontal(|ui| {
                            avatar(ui, &self.user_name(u.id), u.color, 22.0, ring(BG_SIDEBAR));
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
            Frame::new()
                .fill(BG_SIDEBAR)
                .corner_radius(CornerRadius { nw: 8, ne: 8, sw: 0, se: 0 })
                .inner_margin(Margin::symmetric(12, 6))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Replying to").color(MUTED).size(13.0));
                        ui.label(
                            RichText::new(self.user_name(r.author_id)).family(bold()).color(TEXT_BRIGHT).size(13.0),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if icon_button(ui, "×", "Cancel reply", MUTED).clicked() {
                                self.reply_to = None;
                            }
                        });
                    });
                });
        }
        if let Some((name, bytes)) = &self.pending_file {
            let (name, size) = (name.clone(), bytes.len());
            Frame::new().fill(BG_SIDEBAR).corner_radius(6).inner_margin(Margin::symmetric(12, 8)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new("📎").size(20.0));
                    ui.label(RichText::new(&name).color(TEXT_BRIGHT));
                    ui.label(RichText::new(human_size(size as i64)).color(MUTED).size(12.0));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if icon_button(ui, "×", "Remove attachment", RED).clicked() {
                            self.pending_file = None;
                        }
                    });
                });
            });
            ui.add_space(4.0);
        }

        Frame::new().fill(BG_INPUT).corner_radius(8).inner_margin(Margin::symmetric(12, 9)).show(ui, |ui| {
            ui.horizontal(|ui| {
                if ui
                    .add(egui::Button::new(RichText::new("⊕").size(22.0).color(TEXT)).frame(false))
                    .on_hover_text("Upload a file")
                    .clicked()
                {
                    if let Some(path) = rfd::FileDialog::new().set_title("Upload a file").pick_file() {
                        self.attach_path(&path);
                    }
                }
                let emoji_r =
                    ui.add(egui::Button::new(RichText::new("😀").size(20.0)).frame(false)).on_hover_text("Emoji");
                let before = self.input.clone();
                let hint = if self.pending_file.is_some() {
                    "Add a comment (optional)".to_string()
                } else {
                    format!("Message {title}")
                };
                let r = ui.add(
                    TextEdit::multiline(&mut self.input)
                        .id(input_id)
                        .frame(Frame::NONE)
                        .desired_rows(1)
                        .desired_width(f32::INFINITY)
                        .font(FontId::proportional(15.5))
                        .hint_text(hint),
                );
                if emoji_r.clicked() {
                    self.emoji_picker =
                        if self.emoji_picker == Some(EmojiTarget::Input) { None } else { Some(EmojiTarget::Input) };
                    self.emoji_pos = emoji_r.rect.left_top();
                }
                if std::mem::take(&mut self.focus_input)
                    || (self.editing.is_none() && self.modal.is_none() && !ui.memory(|m| m.focused().is_some()))
                {
                    r.request_focus();
                }
                if self.input != before && !self.input.trim().is_empty() {
                    let due = self.last_typing_sent.is_none_or(|t| t.elapsed() > Duration::from_secs(3));
                    if due {
                        self.send(ClientMsg::Typing { channel_id: ch });
                        self.last_typing_sent = Some(std::time::Instant::now());
                    }
                }
            });
        });

        if send_now {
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
            1 => format!("{} is typing…", typers[0]),
            2 => format!("{} and {} are typing…", typers[0], typers[1]),
            _ => "Several people are typing…".into(),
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
            ui.painter().rect_filled(row, 4.0, BG_HOVER);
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
            AvatarOpts { status: Some(status), speaking: self.is_speaking(uid), ring_bg: BG_SIDEBAR },
        );
        let cs = self.users.get(&uid).map(|u| u.custom_status.clone()).unwrap_or_default();
        let y = if cs.is_empty() || offline { row.center().y } else { row.center().y - 8.0 };
        let g = p.text(
            pos2(row.left() + 50.0, y),
            Align2::LEFT_CENTER,
            &name,
            FontId::proportional(15.0),
            if offline { MUTED } else { rgb(color) },
        );
        if crown {
            p.text(pos2(g.right() + 6.0, y), Align2::LEFT_CENTER, "👑", FontId::proportional(12.0), YELLOW);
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
            for (label, list) in [("ADMINS", admins), ("ONLINE", online), ("OFFLINE", offline)] {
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
        let (banner, _) = ui.allocate_exact_size(vec2(ui.available_width(), 70.0), Sense::hover());
        ui.painter().rect_filled(banner, CornerRadius { nw: 8, ne: 8, sw: 0, se: 0 }, rgb(u.color).gamma_multiply(0.8));
        let av = Rect::from_center_size(pos2(banner.left() + 52.0, banner.bottom()), vec2(80.0, 80.0));
        ui.painter().circle_filled(av.center(), 46.0, BG_SIDEBAR);
        paint_avatar(
            ui.painter(),
            av,
            &self.user_name(uid),
            u.color,
            AvatarOpts { status: Some(self.status_of(uid)), speaking: false, ring_bg: BG_SIDEBAR },
        );
        ui.add_space(48.0);
        Frame::new().fill(BG_SERVERS).corner_radius(8).inner_margin(Margin::same(12)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(self.user_name(uid)).size(20.0).family(bold()).color(TEXT_BRIGHT));
            ui.label(RichText::new(&u.username).color(TEXT));
            if !u.custom_status.is_empty() {
                ui.add_space(4.0);
                ui.label(RichText::new(format!("💬 {}", u.custom_status)).color(TEXT));
            }
            ui.add_space(6.0);
            ui.separator();
            if !u.about.is_empty() {
                section_label(ui, "ABOUT ME");
                ui.label(RichText::new(&u.about).color(TEXT));
                ui.add_space(6.0);
            }
            section_label(ui, "STATUS");
            ui.label(RichText::new(self.status_of(uid).label()).color(status_color(self.status_of(uid))));
            if let Some(sid) = server_id {
                if let Some(role) = self.role_in(sid, uid) {
                    ui.add_space(6.0);
                    section_label(ui, "ROLE");
                    ui.label(RichText::new(role.label()).color(if role >= Role::Admin { ACCENT } else { TEXT }));
                }
            }
            ui.add_space(8.0);
            if uid != me
                && ui
                    .add(
                        egui::Button::new(RichText::new("💬  Send Message").color(Color32::WHITE))
                            .fill(ACCENT)
                            .min_size(vec2(ui.available_width(), 32.0)),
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
                            if ui.button(if promote { "⬆ Make Admin" } else { "⬇ Remove Admin" }).clicked() {
                                self.send(ClientMsg::SetRole {
                                    server_id: sid,
                                    user_id: uid,
                                    role: if promote { Role::Admin } else { Role::Member },
                                });
                            }
                        }
                        if ui.button(RichText::new("Kick").color(RED)).clicked() {
                            self.modal = Some(Modal::Confirm {
                                title: format!("Kick {}", self.user_name(uid)),
                                body: "เตะออกจากเซิร์ฟเวอร์ (กลับมาได้ด้วย invite ใหม่)".into(),
                                action: ClientMsg::Kick { server_id: sid, user_id: uid },
                            });
                            self.profile_popup = None;
                        }
                        if ui.button(RichText::new("Ban").color(RED)).clicked() {
                            self.modal = Some(Modal::Confirm {
                                title: format!("Ban {}", self.user_name(uid)),
                                body: "แบนถาวร — จะเข้าเซิร์ฟเวอร์นี้ไม่ได้อีก".into(),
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
                RichText::new(format!("{} results for \"{query}\"", results.len())).family(bold()).color(TEXT_BRIGHT),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if icon_button(ui, "×", "Close search", MUTED).clicked() {
                    self.search_results = None;
                }
            });
        });
        ui.separator();
        let mut open = None;
        ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
            if results.is_empty() {
                ui.label(RichText::new("ไม่พบข้อความ / No results").color(MUTED));
            }
            for m in &results {
                let r = Frame::new().fill(BG_CHAT).corner_radius(6).inner_margin(Margin::same(8)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(self.channel_title(m.channel_id)).size(11.5).color(MUTED));
                    ui.horizontal(|ui| {
                        avatar(ui, &self.user_name(m.author_id), self.user_color(m.author_id), 22.0, ring(BG_CHAT));
                        ui.label(
                            RichText::new(self.user_name(m.author_id))
                                .family(bold())
                                .color(rgb(self.user_color(m.author_id))),
                        );
                        ui.label(RichText::new(format_time(m.timestamp)).size(11.0).color(MUTED));
                    });
                    markdown::render(ui, &m.content, &mctx, 14.0);
                });
                if ui
                    .interact(r.response.rect, Id::unique(("sr", m.id)), Sense::click())
                    .on_hover_text("Jump to channel")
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
            ui.label(RichText::new("👥 People").size(18.0).family(bold()).color(TEXT_BRIGHT));
            ui.separator();
            ui.label(RichText::new(format!("ONLINE — {online}   ·   ALL — {}", users.len())).color(MUTED));
        });
        ui.add_space(12.0);
        ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
            if users.is_empty() {
                ui.label(
                    RichText::new("ยังไม่มีผู้ใช้คนอื่น — ชวนเพื่อนมาสมัครที่ server นี้ แล้วกด Invite People เพื่อเข้าห้อง").color(MUTED),
                );
            }
            for u in users {
                ui.painter().hline(ui.max_rect().x_range(), ui.cursor().top(), Stroke::new(1.0_f32, BG_INPUT));
                let (row, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 60.0), Sense::click());
                if resp.hovered() {
                    ui.painter().rect_filled(row, 6.0, BG_HOVER);
                }
                let av = Rect::from_center_size(pos2(row.left() + 26.0, row.center().y), vec2(36.0, 36.0));
                paint_avatar(
                    ui.painter(),
                    av,
                    &self.user_name(u.id),
                    u.color,
                    AvatarOpts { status: Some(self.status_of(u.id)), speaking: false, ring_bg: BG_CHAT },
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
                ui.painter().circle_filled(btn.center(), 18.0, if br.hovered() { BG_SERVERS } else { BG_SIDEBAR });
                ui.painter().text(btn.center(), Align2::CENTER_CENTER, "💬", FontId::proportional(16.0), TEXT);
                if br.on_hover_text("Message").clicked() || resp.double_clicked() {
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
                    Frame::new()
                        .fill(BG_SIDEBAR)
                        .corner_radius(8)
                        .shadow(egui::Shadow {
                            offset: [0, 4],
                            blur: 16,
                            spread: 0,
                            color: Color32::from_black_alpha(120),
                        })
                        .show(ui, |ui| {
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
                    Frame::new()
                        .fill(BG_SIDEBAR)
                        .corner_radius(8)
                        .inner_margin(Margin::same(8))
                        .shadow(egui::Shadow {
                            offset: [0, 4],
                            blur: 16,
                            spread: 0,
                            color: Color32::from_black_alpha(120),
                        })
                        .show(ui, |ui| {
                            ui.set_width(310.0);
                            section_label(
                                ui,
                                if matches!(target, EmojiTarget::Reaction(_)) { "ADD REACTION" } else { "EMOJI" },
                            );
                            egui::Grid::new("emoji_grid").spacing(vec2(2.0, 2.0)).show(ui, |ui| {
                                for (i, e) in EMOJIS.iter().enumerate() {
                                    if ui
                                        .add(
                                            egui::Button::new(RichText::new(*e).size(22.0))
                                                .frame(false)
                                                .min_size(vec2(34.0, 34.0)),
                                        )
                                        .clicked()
                                    {
                                        chosen = Some(*e);
                                    }
                                    if i % 8 == 7 {
                                        ui.end_row();
                                    }
                                }
                            });
                        });
                });
            if let Some(e) = chosen {
                match target {
                    EmojiTarget::Input => {
                        self.input.push_str(e);
                        self.focus_input = true;
                    }
                    EmojiTarget::Reaction(id) => self.send(ClientMsg::React { message_id: id, emoji: e.to_string() }),
                }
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
                .fixed_pos(pos2(80.0, screen.bottom() - 260.0))
                .order(egui::Order::Foreground)
                .show(ctx, |ui| {
                    Frame::new().fill(BG_FLOAT).corner_radius(8).inner_margin(Margin::same(8)).show(ui, |ui| {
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
                                ui.painter().rect_filled(r.rect, 4.0, ACCENT.gamma_multiply(0.25));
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
                let x = screen.right() - 440.0 - if self.show_members { 260.0 } else { 0.0 };
                let mention_map = self.mention_map();
                let mctx = MentionCtx { users: &mention_map, my_id: self.my_id() };
                let can_mod = self.can_moderate(cid);
                let mut unpin = None;
                egui::Area::new(Id::unique("pins")).fixed_pos(pos2(x.max(330.0), 52.0)).order(egui::Order::Foreground).show(ctx, |ui| {
                    Frame::new().fill(BG_SIDEBAR).corner_radius(8).inner_margin(Margin::same(10)).shadow(egui::Shadow { offset: [0, 4], blur: 16, spread: 0, color: Color32::from_black_alpha(120) }).show(ui, |ui| {
                        ui.set_width(420.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("📌 Pinned Messages").family(bold()).size(16.0).color(TEXT_BRIGHT));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if icon_button(ui, "×", "Close", MUTED).clicked() {
                                    self.pins = None;
                                }
                            });
                        });
                        ui.separator();
                        ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                            if pins.is_empty() {
                                ui.label(RichText::new("ยังไม่มีข้อความที่ปักหมุด\nThis channel doesn't have any pinned messages… yet.").color(MUTED));
                            }
                            for m in &pins {
                                Frame::new().fill(BG_CHAT).corner_radius(6).inner_margin(Margin::same(8)).show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        avatar(ui, &self.user_name(m.author_id), self.user_color(m.author_id), 22.0, ring(BG_CHAT));
                                        ui.label(RichText::new(self.user_name(m.author_id)).family(bold()).color(rgb(self.user_color(m.author_id))));
                                        ui.label(RichText::new(format_time(m.timestamp)).size(11.0).color(MUTED));
                                        if can_mod {
                                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                if icon_button(ui, "×", "Unpin", MUTED).clicked() {
                                                    unpin = Some(m.id);
                                                }
                                            });
                                        }
                                    });
                                    markdown::render(ui, &m.content, &mctx, 14.5);
                                    if let Some(a) = &m.attachment {
                                        ui.label(RichText::new(format!("📎 {}", a.filename)).color(LINK));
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
                    Frame::new()
                        .fill(if *err { RED } else { GREEN })
                        .corner_radius(6)
                        .inner_margin(Margin::symmetric(14, 8))
                        .show(ui, |ui| {
                            ui.label(RichText::new(msg).color(Color32::WHITE));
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
                keep = modal_ok(ctx, "Add a server", 420.0, |ui| {
                    ui.label(RichText::new("เซิร์ฟเวอร์คือที่รวมเพื่อน ๆ — สร้างของคุณเอง หรือเข้าร่วมด้วยโค้ดเชิญ").color(MUTED));
                    ui.add_space(12.0);
                    if primary_button(ui, "🏠  Create My Own", ACCENT) {
                        next = Some(Modal::CreateServer { name: format!("{}'s server", self.user_name(self.my_id())) });
                    }
                    ui.add_space(8.0);
                    if primary_button(ui, "🔗  Join a Server", BG_SELECTED) {
                        next = Some(Modal::JoinServer { code: String::new() });
                    }
                });
            }
            Modal::CreateServer { name } => {
                keep = modal_ok(ctx, "Create a server", 420.0, |ui| {
                    field_label(ui, "SERVER NAME");
                    let r = text_field(ui, name, "", false);
                    r.request_focus();
                    ui.add_space(14.0);
                    if primary_button(ui, "Create", ACCENT)
                        || (r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
                    {
                        send = Some(ClientMsg::CreateServer { name: name.clone() });
                    }
                });
            }
            Modal::JoinServer { code } => {
                keep = modal_ok(ctx, "Join a server", 420.0, |ui| {
                    ui.label(RichText::new("ใส่โค้ดเชิญที่เพื่อนส่งมา / Enter an invite code").color(MUTED));
                    ui.add_space(8.0);
                    field_label(ui, "INVITE CODE");
                    let r = text_field(ui, code, "e.g. 4f9a2c1b", false);
                    r.request_focus();
                    ui.add_space(14.0);
                    if primary_button(ui, "Join Server", ACCENT)
                        || (r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
                    {
                        send = Some(ClientMsg::JoinInvite { code: code.clone() });
                    }
                });
            }
            Modal::CreateChannel { server_id, name, topic, kind } => {
                keep = modal_ok(ctx, "Create Channel", 440.0, |ui| {
                    field_label(ui, "CHANNEL TYPE");
                    ui.horizontal(|ui| {
                        ui.selectable_value(kind, ChannelKind::Text, "#  Text");
                        ui.selectable_value(kind, ChannelKind::Voice, "🔊  Voice");
                    });
                    ui.add_space(8.0);
                    field_label(ui, "CHANNEL NAME");
                    let r =
                        text_field(ui, name, if *kind == ChannelKind::Text { "new-channel" } else { "Lounge" }, false);
                    if *kind == ChannelKind::Text {
                        ui.add_space(8.0);
                        field_label(ui, "TOPIC (optional)");
                        text_field(ui, topic, "", false);
                    }
                    ui.add_space(14.0);
                    if primary_button(ui, "Create Channel", ACCENT)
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
                keep = modal_ok(ctx, "Edit Channel", 440.0, |ui| {
                    field_label(ui, "CHANNEL NAME");
                    text_field(ui, name, "", false);
                    ui.add_space(8.0);
                    field_label(ui, "TOPIC");
                    text_field(ui, topic, "", false);
                    ui.add_space(14.0);
                    if primary_button(ui, "Save Changes", ACCENT) {
                        send = Some(ClientMsg::EditChannel {
                            channel_id: *channel_id,
                            name: name.clone(),
                            topic: topic.clone(),
                        });
                    }
                });
            }
            Modal::ServerSettings { server_id, name } => {
                keep = modal_ok(ctx, "Server Settings", 440.0, |ui| {
                    field_label(ui, "SERVER NAME");
                    text_field(ui, name, "", false);
                    ui.add_space(14.0);
                    if primary_button(ui, "Save Changes", ACCENT) {
                        send = Some(ClientMsg::RenameServer { server_id: *server_id, name: name.clone() });
                    }
                });
            }
            Modal::Invite { server_id, code } => {
                let sname = self.server(*server_id).map(|s| s.name.clone()).unwrap_or_default();
                keep = modal_ok(ctx, &format!("Invite friends to {sname}"), 440.0, |ui| {
                    ui.label(RichText::new("ส่งโค้ดนี้ให้เพื่อน แล้วให้เพื่อนกด + → Join a Server").color(MUTED));
                    ui.add_space(10.0);
                    match code {
                        Some(c) => {
                            ui.horizontal(|ui| {
                                Frame::new()
                                    .fill(BG_SERVERS)
                                    .corner_radius(4)
                                    .inner_margin(Margin::symmetric(12, 8))
                                    .show(ui, |ui| {
                                        ui.label(RichText::new(c.as_str()).monospace().size(20.0).color(TEXT_BRIGHT));
                                    });
                                if ui
                                    .add(
                                        egui::Button::new(RichText::new("Copy").color(Color32::WHITE))
                                            .fill(ACCENT)
                                            .min_size(vec2(80.0, 38.0)),
                                    )
                                    .clicked()
                                {
                                    ui.ctx().copy_text(c.clone());
                                    self.toast = Some(("Copied!".into(), std::time::Instant::now(), false));
                                }
                            });
                            if let Some(h) = &self.hosting {
                                ui.add_space(8.0);
                                ui.label(
                                    RichText::new(format!("Server address สำหรับเพื่อนใน LAN: {h}"))
                                        .color(MUTED)
                                        .size(12.5),
                                );
                            }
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
                keep = modal_ok(ctx, "Select a friend", 420.0, |ui| {
                    let r = text_field(ui, filter, "Type the username of a friend", false);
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
                                        ring_bg: BG_CHAT,
                                    },
                                );
                                ui.label(RichText::new(self.user_name(u.id)).color(TEXT_BRIGHT));
                                ui.label(RichText::new(&u.username).color(MUTED).size(12.0));
                            });
                            let r = ui.interact(r.response.rect, Id::unique(("newdm", u.id)), Sense::click());
                            if r.hovered() {
                                ui.painter().rect_filled(r.rect, 4.0, BG_HOVER.gamma_multiply(0.6));
                            }
                            if r.clicked() {
                                send = Some(ClientMsg::OpenDm { user_id: u.id });
                            }
                        }
                    });
                });
            }
            Modal::Settings { tab, display_name, about, custom_status, color, old_pw, new_pw } => {
                let username = self.me.as_ref().map(|m| m.username.clone()).unwrap_or_default();
                let level = self.voice.as_ref().map(|v| v.ctl.level());
                keep = modal_ok(ctx, "User Settings", 620.0, |ui| {
                    ui.horizontal_top(|ui| {
                        ui.vertical(|ui| {
                            ui.set_width(150.0);
                            for (t, label) in [(SettingsTab::Profile, "My Profile"), (SettingsTab::Account, "My Account"), (SettingsTab::Voice, "Voice & Audio")] {
                                if ui.add_sized([150.0, 30.0], egui::Button::selectable(*tab == t, label)).clicked() {
                                    *tab = t;
                                }
                            }
                            ui.add_space(20.0);
                            if ui.add_sized([150.0, 30.0], egui::Button::new(RichText::new("Log Out").color(RED)).frame(false)).clicked() {
                                logout = true;
                            }
                        });
                        ui.separator();
                        ui.vertical(|ui| {
                            match tab {
                                SettingsTab::Profile => {
                                    field_label(ui, "DISPLAY NAME");
                                    text_field(ui, display_name, &username, false);
                                    ui.add_space(8.0);
                                    field_label(ui, "CUSTOM STATUS");
                                    text_field(ui, custom_status, "กำลังทำอะไรอยู่?", false);
                                    ui.add_space(8.0);
                                    field_label(ui, "ABOUT ME");
                                    ui.add(TextEdit::multiline(about).desired_rows(3).desired_width(f32::INFINITY));
                                    ui.add_space(8.0);
                                    field_label(ui, "PROFILE COLOR");
                                    ui.horizontal_wrapped(|ui| {
                                        for c in PROFILE_COLORS {
                                            let (r, resp) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
                                            ui.painter().circle_filled(r.center(), 13.0, rgb(c));
                                            if *color == c {
                                                ui.painter().circle_stroke(r.center(), 13.0, Stroke::new(2.5_f32, Color32::WHITE));
                                            }
                                            if resp.clicked() {
                                                *color = c;
                                            }
                                        }
                                    });
                                    ui.add_space(14.0);
                                    if primary_button(ui, "Save Changes", ACCENT) {
                                        send = Some(ClientMsg::UpdateProfile {
                                            display_name: display_name.clone(),
                                            about: about.clone(),
                                            custom_status: custom_status.clone(),
                                            color: *color,
                                        });
                                        self.toast = Some(("Saved!".into(), std::time::Instant::now(), false));
                                    }
                                }
                                SettingsTab::Account => {
                                    field_label(ui, "USERNAME");
                                    ui.label(RichText::new(&username).color(TEXT_BRIGHT).size(16.0));
                                    ui.add_space(14.0);
                                    field_label(ui, "CURRENT PASSWORD");
                                    text_field(ui, old_pw, "", true);
                                    ui.add_space(8.0);
                                    field_label(ui, "NEW PASSWORD");
                                    text_field(ui, new_pw, "อย่างน้อย 6 ตัวอักษร", true);
                                    ui.add_space(14.0);
                                    if primary_button(ui, "Change Password", ACCENT) {
                                        send = Some(ClientMsg::ChangePassword { old: old_pw.clone(), new: new_pw.clone() });
                                        old_pw.clear();
                                        new_pw.clear();
                                    }
                                }
                                SettingsTab::Voice => {
                                    ui.label(RichText::new("ใช้ไมค์และลำโพงเริ่มต้นของระบบ (System Settings → Sound)").color(TEXT));
                                    ui.add_space(6.0);
                                    ui.label(RichText::new("• แนะนำให้ใส่หูฟังเพื่อไม่ให้เสียงสะท้อน\n• ระบบส่งเสียงเฉพาะตอนพูด (voice activity)\n• ครั้งแรก macOS จะถามสิทธิ์ใช้ไมโครโฟน ให้กด Allow").color(MUTED));
                                    ui.add_space(10.0);
                                    field_label(ui, "MIC LEVEL");
                                    match level {
                                        Some(l) => {
                                            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 10.0), Sense::hover());
                                            ui.painter().rect_filled(r, 5.0, BG_SERVERS);
                                            ui.painter().rect_filled(Rect::from_min_size(r.min, vec2((l * 8.0).clamp(0.0, 1.0) * r.width(), 10.0)), 5.0, GREEN);
                                        }
                                        None => {
                                            ui.label(RichText::new("เข้าห้องเสียงก่อนเพื่อทดสอบไมค์ / Join a voice channel to test").color(MUTED));
                                        }
                                    }
                                }
                            }
                        });
                    });
                });
            }
            Modal::Confirm { title, body, action } => {
                let t = title.clone();
                let mut cancelled = false;
                keep = modal_ok(ctx, &t, 420.0, |ui| {
                    ui.label(RichText::new(body.as_str()).color(TEXT));
                    ui.add_space(16.0);
                    ui.horizontal(|ui| {
                        if ui.add(egui::Button::new("Cancel").frame(false)).clicked() {
                            cancelled = true;
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .add(
                                    egui::Button::new(RichText::new("Confirm").color(Color32::WHITE))
                                        .fill(RED)
                                        .min_size(vec2(100.0, 34.0)),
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
