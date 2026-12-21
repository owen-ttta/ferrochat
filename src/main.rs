#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod net;

use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, FontData, FontDefinitions, FontFamily, FontId, Frame,
    Id, Key, Layout, Margin, Modifiers, Rect, RichText, CornerRadius, ScrollArea, Sense, Shape, Stroke,
    TextEdit,
};
use ferrochat::protocol::*;
use net::{NetClient, NetEvent};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::time::{Duration, Instant};

// ---------- palette ----------
const BG_SERVERS: Color32 = Color32::from_rgb(0x1E, 0x1F, 0x22);
const BG_SIDEBAR: Color32 = Color32::from_rgb(0x2B, 0x2D, 0x31);
const BG_CHAT: Color32 = Color32::from_rgb(0x31, 0x33, 0x38);
const BG_INPUT: Color32 = Color32::from_rgb(0x38, 0x3A, 0x40);
const BG_USERBAR: Color32 = Color32::from_rgb(0x23, 0x24, 0x28);
const BG_HOVER: Color32 = Color32::from_rgb(0x2E, 0x30, 0x35);
const BG_SELECTED: Color32 = Color32::from_rgb(0x40, 0x42, 0x49);
const TEXT: Color32 = Color32::from_rgb(0xDB, 0xDE, 0xE1);
const TEXT_BRIGHT: Color32 = Color32::from_rgb(0xF2, 0xF3, 0xF5);
const MUTED: Color32 = Color32::from_rgb(0x94, 0x9B, 0xA4);
const ACCENT: Color32 = Color32::from_rgb(0xE5, 0x6B, 0x2F); // rust orange
const GREEN: Color32 = Color32::from_rgb(0x23, 0xA5, 0x5A);
const RED: Color32 = Color32::from_rgb(0xDA, 0x37, 0x3C);

const AVATAR_COLORS: [Color32; 8] = [
    Color32::from_rgb(0x58, 0x65, 0xF2),
    Color32::from_rgb(0xEB, 0x45, 0x9E),
    Color32::from_rgb(0x3B, 0xA5, 0x5D),
    Color32::from_rgb(0xFA, 0xA6, 0x1A),
    Color32::from_rgb(0xED, 0x42, 0x45),
    Color32::from_rgb(0x1A, 0xBC, 0x9C),
    Color32::from_rgb(0x9B, 0x59, 0xB6),
    Color32::from_rgb(0xE6, 0x7E, 0x22),
];

const EMOJIS: [&str; 24] = [
    "😀", "😂", "🤣", "😊", "😍", "😎", "🤔", "😢", "😡", "👍", "👎", "🙏", "👏", "🔥", "🎉", "❤",
    "💯", "✅", "❌", "⭐", "🚀", "🦀", "☕", "🍕",
];

fn color_for(name: &str) -> Color32 {
    let h = name.bytes().fold(5381u32, |h, b| h.wrapping_mul(33) ^ b as u32);
    AVATAR_COLORS[(h as usize) % AVATAR_COLORS.len()]
}

fn initials(name: &str) -> String {
    let words: Vec<&str> = name.split_whitespace().collect();
    match words.len() {
        0 => "?".into(),
        1 => words[0].chars().take(2).collect::<String>().to_uppercase(),
        _ => words.iter().take(3).filter_map(|w| w.chars().next()).collect::<String>().to_uppercase(),
    }
}

fn format_time(ts: i64) -> String {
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

fn avatar(ui: &mut egui::Ui, name: &str, size: f32, online_dot: Option<bool>) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    let p = ui.painter();
    p.circle_filled(rect.center(), size / 2.0, color_for(name));
    let letter: String = name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
    p.text(rect.center(), Align2::CENTER_CENTER, letter, FontId::proportional(size * 0.45), Color32::WHITE);
    if let Some(on) = online_dot {
        let c = rect.right_bottom() - vec2(size * 0.15, size * 0.15);
        p.circle_filled(c, size * 0.2, BG_SIDEBAR);
        p.circle_filled(c, size * 0.13, if on { GREEN } else { MUTED });
    }
    resp
}

// ---------- app state ----------

#[derive(PartialEq)]
enum Screen {
    Login,
    Chat,
}

struct App {
    rt: tokio::runtime::Runtime,
    screen: Screen,
    // login form
    username: String,
    address: String,
    host_server: bool,
    hosting: Option<String>, // LAN address when hosting
    login_error: Option<String>,

    net: Option<NetClient>,
    connected: bool,
    disconnect_reason: Option<String>,

    me: String,
    servers: Vec<ServerInfo>,
    online: Vec<String>,
    messages: HashMap<i64, Vec<ChatMessage>>,
    loaded: HashSet<i64>,
    unread: HashSet<i64>,
    typing: HashMap<i64, HashMap<String, Instant>>,
    selected_server: i64,
    selected_channel: i64,
    scroll_to_bottom: bool,

    input: String,
    last_typing_sent: Option<Instant>,
    editing: Option<(i64, String)>,
    show_emoji: bool,

    show_create_server: bool,
    new_server_name: String,
    show_create_channel: bool,
    new_channel_name: String,
    new_channel_topic: String,
    awaiting_server: Option<String>,
    awaiting_channel: Option<String>,

    toast: Option<(String, Instant)>,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        setup_fonts(&cc.egui_ctx);
        setup_style(&cc.egui_ctx);
        let get = |k: &str| cc.storage.and_then(|s| s.get_string(k));
        Self {
            rt: tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("tokio runtime"),
            screen: Screen::Login,
            username: get("username").unwrap_or_default(),
            address: get("address").unwrap_or_else(|| format!("127.0.0.1:{DEFAULT_PORT}")),
            host_server: get("host_server").map(|v| v == "true").unwrap_or(true),
            hosting: None,
            login_error: None,
            net: None,
            connected: false,
            disconnect_reason: None,
            me: String::new(),
            servers: vec![],
            online: vec![],
            messages: HashMap::new(),
            loaded: HashSet::new(),
            unread: HashSet::new(),
            typing: HashMap::new(),
            selected_server: 0,
            selected_channel: 0,
            scroll_to_bottom: true,
            input: String::new(),
            last_typing_sent: None,
            editing: None,
            show_emoji: false,
            show_create_server: false,
            new_server_name: String::new(),
            show_create_channel: false,
            new_channel_name: String::new(),
            new_channel_topic: String::new(),
            awaiting_server: None,
            awaiting_channel: None,
            toast: None,
        }
    }

    fn send(&self, m: ClientMsg) {
        if let Some(n) = &self.net {
            n.send(m);
        }
    }

    fn current_server(&self) -> Option<&ServerInfo> {
        self.servers.iter().find(|s| s.id == self.selected_server)
    }

    fn current_channel(&self) -> Option<&ChannelInfo> {
        self.servers.iter().flat_map(|s| s.channels.iter()).find(|c| c.id == self.selected_channel)
    }

    fn select_channel(&mut self, id: i64) {
        self.selected_channel = id;
        self.unread.remove(&id);
        self.scroll_to_bottom = true;
        self.editing = None;
        if !self.loaded.contains(&id) {
            self.send(ClientMsg::FetchHistory { channel_id: id });
        }
    }

    fn select_server(&mut self, id: i64) {
        self.selected_server = id;
        let first = self.current_server().and_then(|s| s.channels.first()).map(|c| c.id);
        if let Some(c) = first {
            self.select_channel(c);
        }
    }

    fn login(&mut self, ctx: &egui::Context) {
        let name = self.username.trim().to_string();
        if name.is_empty() {
            self.login_error = Some("กรุณาใส่ชื่อผู้ใช้ / Please enter a username".into());
            return;
        }
        let mut url = net::normalize_url(&self.address, DEFAULT_PORT);
        if self.host_server && self.hosting.is_none() {
            let port = DEFAULT_PORT;
            let addr = std::net::SocketAddr::from(([0, 0, 0, 0], port));
            let db = ferrochat::server::default_db_path();
            self.rt.spawn(async move {
                if let Err(e) = ferrochat::server::run(addr, &db).await {
                    eprintln!("server error: {e}");
                }
            });
            let ip = net::local_ip().unwrap_or_else(|| "127.0.0.1".into());
            self.hosting = Some(format!("{ip}:{port}"));
            url = format!("ws://127.0.0.1:{port}/ws");
        }
        self.me = name.clone();
        self.net = Some(NetClient::start(&self.rt, url, name, ctx.clone()));
        self.screen = Screen::Chat;
        self.login_error = None;
    }

    fn logout(&mut self) {
        self.net = None;
        self.connected = false;
        self.servers.clear();
        self.messages.clear();
        self.loaded.clear();
        self.unread.clear();
        self.online.clear();
        self.screen = Screen::Login;
    }

    fn handle_events(&mut self, ctx: &egui::Context) {
        let Some(net) = &self.net else { return };
        let events: Vec<NetEvent> = net.rx.try_iter().collect();
        for ev in events {
            match ev {
                NetEvent::Connected => {
                    self.connected = true;
                    self.disconnect_reason = None;
                }
                NetEvent::Disconnected(r) => {
                    self.connected = false;
                    self.disconnect_reason = Some(r);
                }
                NetEvent::Msg(m) => self.handle_server_msg(m, ctx),
            }
        }
    }

    fn handle_server_msg(&mut self, m: ServerMsg, ctx: &egui::Context) {
        match m {
            ServerMsg::Welcome { username, servers, online } => {
                self.me = username;
                self.servers = servers;
                self.online = online;
                self.loaded.clear();
                let valid_server = self.servers.iter().any(|s| s.id == self.selected_server);
                if !valid_server {
                    self.selected_server = self.servers.first().map(|s| s.id).unwrap_or(0);
                }
                let valid_channel = self.current_channel().is_some();
                if valid_channel {
                    let c = self.selected_channel;
                    self.select_channel(c);
                } else {
                    let s = self.selected_server;
                    self.select_server(s);
                }
            }
            ServerMsg::History { channel_id, messages } => {
                self.messages.insert(channel_id, messages);
                self.loaded.insert(channel_id);
                if channel_id == self.selected_channel {
                    self.scroll_to_bottom = true;
                }
            }
            ServerMsg::NewMessage { message } => {
                let ch = message.channel_id;
                if let Some(t) = self.typing.get_mut(&ch) {
                    t.remove(&message.author);
                }
                let focused = ctx.input(|i| i.focused);
                if ch != self.selected_channel || !focused {
                    if message.author != self.me {
                        self.unread.insert(ch);
                    }
                }
                if ch == self.selected_channel {
                    self.scroll_to_bottom = true;
                }
                if self.loaded.contains(&ch) {
                    self.messages.entry(ch).or_default().push(message);
                }
            }
            ServerMsg::MessageEdited { message } => {
                if let Some(list) = self.messages.get_mut(&message.channel_id) {
                    if let Some(m) = list.iter_mut().find(|m| m.id == message.id) {
                        *m = message;
                    }
                }
            }
            ServerMsg::MessageDeleted { channel_id, message_id } => {
                if let Some(list) = self.messages.get_mut(&channel_id) {
                    list.retain(|m| m.id != message_id);
                }
            }
            ServerMsg::ServerCreated { server } => {
                let mine = self.awaiting_server.as_deref() == Some(server.name.as_str());
                let id = server.id;
                self.servers.push(server);
                if mine {
                    self.awaiting_server = None;
                    self.select_server(id);
                }
            }
            ServerMsg::ChannelCreated { channel } => {
                let mine = self.awaiting_channel.as_deref() == Some(channel.name.as_str())
                    && channel.server_id == self.selected_server;
                let id = channel.id;
                if let Some(s) = self.servers.iter_mut().find(|s| s.id == channel.server_id) {
                    s.channels.push(channel);
                }
                if mine {
                    self.awaiting_channel = None;
                    self.select_channel(id);
                }
            }
            ServerMsg::Presence { online } => self.online = online,
            ServerMsg::Typing { channel_id, username } => {
                self.typing.entry(channel_id).or_default().insert(username, Instant::now());
            }
            ServerMsg::Error { message } => self.toast = Some((message, Instant::now())),
        }
    }

    // ---------- screens ----------

    fn login_screen(&mut self, root: &mut egui::Ui) {
        let ctx = &root.ctx().clone();
        egui::CentralPanel::default().frame(Frame::new().fill(ACCENT.gamma_multiply(0.55))).show(root, |ui| {
            let card_w = 440.0;
            let avail = ui.available_rect_before_wrap();
            let card = Rect::from_center_size(avail.center(), vec2(card_w, 420.0));
            ui.scope_builder(egui::UiBuilder::new().max_rect(card), |ui| {
                Frame::new().fill(BG_CHAT).corner_radius(CornerRadius::same(8)).inner_margin(Margin::same(32)).show(
                    ui,
                    |ui| {
                        ui.set_width(card_w - 64.0);
                        ui.vertical_centered(|ui| {
                            ui.label(RichText::new("ยินดีต้อนรับ!  Welcome back!").size(24.0).strong().color(TEXT_BRIGHT));
                            ui.label(RichText::new("FerroChat — built with Rust 🦀").color(MUTED));
                        });
                        ui.add_space(20.0);
                        field_label(ui, "USERNAME");
                        let r = ui.add(
                            TextEdit::singleline(&mut self.username)
                                .desired_width(f32::INFINITY)
                                .margin(vec2(10.0, 10.0))
                                .hint_text("ชื่อของคุณ"),
                        );
                        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                        ui.add_space(12.0);
                        ui.add_enabled_ui(!self.host_server, |ui| {
                            field_label(ui, "SERVER ADDRESS");
                            ui.add(
                                TextEdit::singleline(&mut self.address)
                                    .desired_width(f32::INFINITY)
                                    .margin(vec2(10.0, 10.0))
                                    .hint_text("192.168.1.10:7878"),
                            );
                        });
                        ui.add_space(8.0);
                        ui.checkbox(
                            &mut self.host_server,
                            RichText::new(format!("เปิดเซิร์ฟเวอร์บนเครื่องนี้ (host on port {DEFAULT_PORT})")).color(TEXT),
                        );
                        ui.add_space(16.0);
                        let btn = egui::Button::new(RichText::new("Log In").size(16.0).color(Color32::WHITE))
                            .fill(ACCENT)
                            .min_size(vec2(ui.available_width(), 44.0));
                        if ui.add(btn).clicked() || enter {
                            self.login(ctx);
                        }
                        if let Some(e) = &self.login_error {
                            ui.add_space(8.0);
                            ui.colored_label(RED, e);
                        }
                    },
                );
            });
        });
    }

    fn chat_screen(&mut self, ui: &mut egui::Ui) {
        let ctx = &ui.ctx().clone();
        // expire typing indicators
        let now = Instant::now();
        for t in self.typing.values_mut() {
            t.retain(|_, at| now.duration_since(*at) < Duration::from_secs(4));
        }
        if self.typing.values().any(|t| !t.is_empty()) || self.toast.is_some() {
            ctx.request_repaint_after(Duration::from_millis(500));
        }
        if ctx.input(|i| i.focused) {
            self.unread.remove(&self.selected_channel);
        }

        egui::Panel::left("servers")
            .exact_size(72.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::new().fill(BG_SERVERS).inner_margin(Margin::symmetric(0, 12)))
            .show(ui, |ui| self.server_column(ui));

        egui::Panel::left("channels")
            .exact_size(240.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::new().fill(BG_SIDEBAR))
            .show(ui, |ui| self.channel_column(ui));

        egui::Panel::right("members")
            .exact_size(240.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::new().fill(BG_SIDEBAR).inner_margin(Margin::symmetric(8, 16)))
            .show(ui, |ui| self.member_column(ui));

        egui::Panel::top("chat_header")
            .exact_size(48.0)
            .show_separator_line(true)
            .frame(Frame::new().fill(BG_CHAT).inner_margin(Margin::symmetric(16, 0)))
            .show(ui, |ui| self.chat_header(ui));

        egui::Panel::bottom("chat_input")
            .show_separator_line(false)
            .frame(Frame::new().fill(BG_CHAT).inner_margin(Margin { left: 16, right: 16, top: 0, bottom: 6 }))
            .show(ui, |ui| self.input_bar(ui));

        egui::CentralPanel::default().frame(Frame::new().fill(BG_CHAT)).show(ui, |ui| self.message_list(ui));

        self.dialogs(ctx);
        self.toast_overlay(ctx);
    }

    fn server_column(&mut self, ui: &mut egui::Ui) {
        ui.vertical_centered(|ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            let servers: Vec<(i64, String, bool)> = self
                .servers
                .iter()
                .map(|s| (s.id, s.name.clone(), s.channels.iter().any(|c| self.unread.contains(&c.id))))
                .collect();
            for (i, (id, name, unread)) in servers.iter().enumerate() {
                let selected = *id == self.selected_server;
                let (rect, resp) = ui.allocate_exact_size(vec2(72.0, 48.0), Sense::click());
                let icon = Rect::from_center_size(rect.center(), vec2(48.0, 48.0));
                let hovered = resp.hovered();
                let rounding = if selected || hovered { 16.0 } else { 24.0 };
                let fill = if selected || hovered { ACCENT } else { BG_SIDEBAR };
                let p = ui.painter();
                p.rect_filled(icon, CornerRadius::same(rounding as u8), fill);
                p.text(icon.center(), Align2::CENTER_CENTER, initials(name), FontId::proportional(16.0), TEXT_BRIGHT);
                // left pill indicator
                let pill_h = if selected { 40.0 } else if hovered { 20.0 } else if *unread { 8.0 } else { 0.0 };
                if pill_h > 0.0 {
                    let pill = Rect::from_center_size(pos2(rect.left() + 2.0, rect.center().y), vec2(8.0, pill_h));
                    p.rect_filled(pill, CornerRadius::same(4), Color32::WHITE);
                }
                if resp.clicked() {
                    self.select_server(*id);
                }
                resp.on_hover_text(name);
                if i == 0 {
                    let (r, _) = ui.allocate_exact_size(vec2(32.0, 2.0), Sense::hover());
                    ui.painter().rect_filled(r, 1.0, BG_INPUT);
                }
            }
            // "+" add server
            let (rect, resp) = ui.allocate_exact_size(vec2(72.0, 48.0), Sense::click());
            let icon = Rect::from_center_size(rect.center(), vec2(48.0, 48.0));
            let hovered = resp.hovered();
            ui.painter().rect_filled(icon, CornerRadius::same(if hovered { 16 } else { 24 }), if hovered { GREEN } else { BG_SIDEBAR });
            ui.painter().text(icon.center(), Align2::CENTER_CENTER, "+", FontId::proportional(26.0), if hovered { Color32::WHITE } else { GREEN });
            if resp.on_hover_text("Add a Server").clicked() {
                self.show_create_server = true;
                self.new_server_name = format!("{}'s server", self.me);
            }
        });
    }

    fn channel_column(&mut self, ui: &mut egui::Ui) {
        let server_name = self.current_server().map(|s| s.name.clone()).unwrap_or_default();
        // header
        Frame::new().inner_margin(Margin::symmetric(16, 0)).show(ui, |ui| {
            ui.set_height(48.0);
            ui.horizontal_centered(|ui| {
                ui.label(RichText::new(&server_name).strong().size(15.0).color(TEXT_BRIGHT));
            });
        });
        let r = ui.max_rect();
        ui.painter().hline(r.x_range(), r.top() + 48.0, Stroke::new(1.0_f32, BG_SERVERS));

        // user bar at bottom
        egui::Panel::bottom("userbar")
            .exact_size(52.0)
            .show_separator_line(false)
            .frame(Frame::new().fill(BG_USERBAR).inner_margin(Margin::symmetric(8, 6)))
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    avatar(ui, &self.me.clone(), 32.0, Some(self.connected));
                    ui.vertical(|ui| {
                        ui.add_space(2.0);
                        ui.label(RichText::new(&self.me).strong().color(TEXT_BRIGHT));
                        let status = if self.connected { "Online" } else { "Connecting…" };
                        ui.label(RichText::new(status).small().color(MUTED));
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.add(egui::Button::new(RichText::new("⏻").size(16.0).color(MUTED)).frame(false)).on_hover_text("Log out").clicked() {
                            self.logout();
                        }
                    });
                });
            });

        ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
            ui.add_space(16.0);
            ui.horizontal(|ui| {
                ui.add_space(16.0);
                ui.label(RichText::new("TEXT CHANNELS").size(11.5).strong().color(MUTED));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add_space(12.0);
                    if ui
                        .add(egui::Button::new(RichText::new("+").size(18.0).color(MUTED)).frame(false))
                        .on_hover_text("Create Channel")
                        .clicked()
                    {
                        self.show_create_channel = true;
                        self.new_channel_name.clear();
                        self.new_channel_topic.clear();
                    }
                });
            });
            ui.add_space(4.0);
            let channels: Vec<(i64, String)> = self
                .current_server()
                .map(|s| s.channels.iter().map(|c| (c.id, c.name.clone())).collect())
                .unwrap_or_default();
            for (id, name) in channels {
                let selected = id == self.selected_channel;
                let unread = self.unread.contains(&id);
                let (row, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
                let inner = Rect::from_min_max(pos2(row.left() + 8.0, row.top() + 1.0), pos2(row.right() - 8.0, row.bottom() - 1.0));
                let p = ui.painter();
                if selected {
                    p.rect_filled(inner, CornerRadius::same(4), BG_SELECTED);
                } else if resp.hovered() {
                    p.rect_filled(inner, CornerRadius::same(4), BG_HOVER);
                }
                let col = if selected || unread { TEXT_BRIGHT } else { MUTED };
                p.text(pos2(inner.left() + 10.0, inner.center().y), Align2::LEFT_CENTER, "#", FontId::proportional(20.0), MUTED);
                p.text(pos2(inner.left() + 32.0, inner.center().y), Align2::LEFT_CENTER, &name, FontId::proportional(15.0), col);
                if unread && !selected {
                    let pill = Rect::from_center_size(pos2(row.left(), row.center().y), vec2(8.0, 8.0));
                    p.rect_filled(pill, CornerRadius::same(4), Color32::WHITE);
                }
                if resp.clicked() {
                    self.select_channel(id);
                }
            }
        });
    }

    fn member_column(&mut self, ui: &mut egui::Ui) {
        let mut offline: BTreeSet<String> = BTreeSet::new();
        if let Some(s) = self.current_server() {
            for c in &s.channels {
                if let Some(ms) = self.messages.get(&c.id) {
                    for m in ms {
                        if !self.online.contains(&m.author) {
                            offline.insert(m.author.clone());
                        }
                    }
                }
            }
        }
        ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
            ui.label(RichText::new(format!("ONLINE — {}", self.online.len())).size(11.5).strong().color(MUTED));
            ui.add_space(6.0);
            for u in self.online.clone() {
                member_row(ui, &u, true);
            }
            if !offline.is_empty() {
                ui.add_space(16.0);
                ui.label(RichText::new(format!("OFFLINE — {}", offline.len())).size(11.5).strong().color(MUTED));
                ui.add_space(6.0);
                for u in offline {
                    member_row(ui, &u, false);
                }
            }
        });
    }

    fn chat_header(&mut self, ui: &mut egui::Ui) {
        let (name, topic) = self.current_channel().map(|c| (c.name.clone(), c.topic.clone())).unwrap_or_default();
        ui.horizontal_centered(|ui| {
            ui.label(RichText::new("#").size(22.0).color(MUTED));
            ui.label(RichText::new(&name).strong().size(16.0).color(TEXT_BRIGHT));
            if !topic.is_empty() {
                ui.add_space(8.0);
                ui.separator();
                ui.label(RichText::new(&topic).color(MUTED));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if !self.connected {
                    ui.label(RichText::new("● reconnecting…").color(RED));
                }
                if let Some(h) = &self.hosting {
                    ui.label(RichText::new(format!("Hosting at {h}")).color(GREEN))
                        .on_hover_text("เพื่อนในวง Wi-Fi/LAN เดียวกันใส่ address นี้เพื่อเข้าห้องแชทได้");
                }
            });
        });
    }

    fn message_list(&mut self, ui: &mut egui::Ui) {
        let ch = self.selected_channel;
        let channel_name = self.current_channel().map(|c| c.name.clone()).unwrap_or_default();
        let msgs = self.messages.get(&ch).cloned().unwrap_or_default();
        let loaded = self.loaded.contains(&ch);
        let stick = std::mem::take(&mut self.scroll_to_bottom);

        let mut sa = ScrollArea::vertical().auto_shrink([false; 2]).stick_to_bottom(true);
        if stick {
            sa = sa.vertical_scroll_offset(f32::MAX);
        }
        let mut action: Option<ClientMsg> = None;
        let mut start_edit: Option<(i64, String)> = None;
        let mut cancel_edit = false;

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
            // channel intro
            Frame::new().inner_margin(Margin::symmetric(16, 8)).show(ui, |ui| {
                let (r, _) = ui.allocate_exact_size(vec2(68.0, 68.0), Sense::hover());
                ui.painter().circle_filled(r.center(), 34.0, BG_INPUT);
                ui.painter().text(r.center(), Align2::CENTER_CENTER, "#", FontId::proportional(40.0), TEXT_BRIGHT);
                ui.label(RichText::new(format!("Welcome to #{channel_name}!")).size(28.0).strong().color(TEXT_BRIGHT));
                ui.label(RichText::new(format!("This is the start of the #{channel_name} channel.")).color(MUTED));
            });
            ui.add_space(12.0);

            let mut prev: Option<&ChatMessage> = None;
            for m in &msgs {
                let grouped = prev.is_some_and(|p| p.author == m.author && m.timestamp - p.timestamp < 300);
                if !grouped {
                    ui.add_space(14.0);
                }
                let bg_idx = ui.painter().add(Shape::Noop);
                let top = ui.cursor().top();
                let is_mine = m.author == self.me;
                let editing_this = self.editing.as_ref().is_some_and(|(id, _)| *id == m.id);

                ui.horizontal_top(|ui| {
                    ui.add_space(16.0);
                    if grouped {
                        ui.add_space(40.0);
                    } else {
                        avatar(ui, &m.author, 40.0, None);
                    }
                    ui.add_space(14.0);
                    ui.vertical(|ui| {
                        ui.set_max_width(ui.available_width() - 16.0);
                        if !grouped {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(&m.author).strong().size(15.5).color(color_for(&m.author)));
                                ui.label(RichText::new(format_time(m.timestamp)).size(11.5).color(MUTED));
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
                                let text = buf.trim().to_string();
                                action = Some(ClientMsg::EditMessage { message_id: m.id, content: text });
                                cancel_edit = true;
                            }
                        } else {
                            render_content(ui, &m.content, m.edited);
                        }
                    });
                });
                ui.add_space(2.0);

                let full = Rect::from_min_max(pos2(ui.max_rect().left(), top - 2.0), pos2(ui.max_rect().right(), ui.cursor().top()));
                if ui.rect_contains_pointer(full) && !editing_this {
                    ui.painter().set(bg_idx, Shape::rect_filled(full, 0.0, BG_HOVER));
                    if is_mine {
                        let br = Rect::from_min_size(pos2(full.right() - 120.0, full.top() + 2.0), vec2(110.0, 22.0));
                        ui.put(br, |ui: &mut egui::Ui| {
                            ui.horizontal(|ui| {
                                if ui.small_button("Edit").clicked() {
                                    start_edit = Some((m.id, m.content.clone()));
                                }
                                if ui.small_button(RichText::new("Delete").color(RED)).clicked() {
                                    action = Some(ClientMsg::DeleteMessage { message_id: m.id });
                                }
                            })
                            .response
                        });
                    }
                }
                prev = Some(m);
            }
            ui.add_space(12.0);
        });

        if let Some(a) = action {
            self.send(a);
        }
        if cancel_edit {
            self.editing = None;
        }
        if start_edit.is_some() {
            self.editing = start_edit;
        }
    }

    fn input_bar(&mut self, ui: &mut egui::Ui) {
        let ch = self.selected_channel;
        let channel_name = self.current_channel().map(|c| c.name.clone()).unwrap_or_default();
        let input_id = Id::unique("chat_input");
        let has_focus = ui.memory(|m| m.has_focus(input_id));
        let send_now = has_focus && self.editing.is_none() && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));

        Frame::new().fill(BG_INPUT).corner_radius(CornerRadius::same(8)).inner_margin(Margin::symmetric(14, 10)).show(ui, |ui| {
            ui.horizontal(|ui| {
                let emoji_btn = ui.add(egui::Button::new(RichText::new("😀").size(20.0)).frame(false)).on_hover_text("Emoji");
                if emoji_btn.clicked() {
                    self.show_emoji = !self.show_emoji;
                }
                let before = self.input.clone();
                let r = ui.add(
                    TextEdit::multiline(&mut self.input)
                        .id(input_id)
                        .frame(Frame::NONE)
                        .desired_rows(1)
                        .desired_width(f32::INFINITY)
                        .font(FontId::proportional(15.5))
                        .hint_text(format!("Message #{channel_name}")),
                );
                if self.editing.is_none() && !ui.memory(|m| m.focused().is_some()) {
                    r.request_focus();
                }
                if self.input != before && !self.input.trim().is_empty() {
                    let due = self.last_typing_sent.is_none_or(|t| t.elapsed() > Duration::from_secs(3));
                    if due {
                        self.send(ClientMsg::Typing { channel_id: ch });
                        self.last_typing_sent = Some(Instant::now());
                    }
                }
            });
            if self.show_emoji {
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    for e in EMOJIS {
                        if ui.add(egui::Button::new(RichText::new(e).size(20.0)).frame(false)).clicked() {
                            self.input.push_str(e);
                            self.show_emoji = false;
                            ui.memory_mut(|m| m.request_focus(input_id));
                        }
                    }
                });
            }
        });

        if send_now {
            let text = self.input.trim().to_string();
            if !text.is_empty() {
                self.send(ClientMsg::SendMessage { channel_id: ch, content: text });
                self.input.clear();
                self.last_typing_sent = None;
            }
        }

        // typing indicator line
        let typers: Vec<String> = self
            .typing
            .get(&ch)
            .map(|t| t.keys().filter(|u| **u != self.me).cloned().collect())
            .unwrap_or_default();
        let text = match typers.len() {
            0 => String::new(),
            1 => format!("{} is typing…", typers[0]),
            2 => format!("{} and {} are typing…", typers[0], typers[1]),
            _ => "Several people are typing…".into(),
        };
        ui.add_space(2.0);
        ui.label(RichText::new(if text.is_empty() { " ".into() } else { text }).size(12.0).strong().color(TEXT));
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        if self.show_create_server {
            let mut open = true;
            let mut create = false;
            modal(ctx, "Create a server", &mut open, |ui| {
                ui.label(RichText::new("ตั้งชื่อเซิร์ฟเวอร์ของคุณ — Give your new server a name.").color(MUTED));
                ui.add_space(10.0);
                field_label(ui, "SERVER NAME");
                let r = ui.add(TextEdit::singleline(&mut self.new_server_name).desired_width(f32::INFINITY).margin(vec2(8.0, 8.0)));
                r.request_focus();
                ui.add_space(14.0);
                create = primary_button(ui, "Create") || (r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)));
            });
            if create && !self.new_server_name.trim().is_empty() {
                let name: String = self.new_server_name.trim().chars().take(40).collect();
                self.awaiting_server = Some(name.clone());
                self.send(ClientMsg::CreateServer { name });
                open = false;
            }
            self.show_create_server = open;
        }

        if self.show_create_channel {
            let mut open = true;
            let mut create = false;
            modal(ctx, "Create Channel", &mut open, |ui| {
                field_label(ui, "CHANNEL NAME");
                let r = ui.add(
                    TextEdit::singleline(&mut self.new_channel_name)
                        .desired_width(f32::INFINITY)
                        .margin(vec2(8.0, 8.0))
                        .hint_text("# new-channel"),
                );
                ui.add_space(8.0);
                field_label(ui, "TOPIC (optional)");
                ui.add(TextEdit::singleline(&mut self.new_channel_topic).desired_width(f32::INFINITY).margin(vec2(8.0, 8.0)));
                ui.add_space(14.0);
                create = primary_button(ui, "Create Channel") || (r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)));
            });
            if create && !self.new_channel_name.trim().is_empty() {
                let name = self.new_channel_name.trim().to_lowercase().split_whitespace().collect::<Vec<_>>().join("-");
                let name: String = name.chars().take(32).collect();
                self.awaiting_channel = Some(name.clone());
                self.send(ClientMsg::CreateChannel {
                    server_id: self.selected_server,
                    name,
                    topic: self.new_channel_topic.clone(),
                });
                open = false;
            }
            self.show_create_channel = open;
        }
    }

    fn toast_overlay(&mut self, ctx: &egui::Context) {
        if let Some((msg, at)) = &self.toast {
            if at.elapsed() > Duration::from_secs(4) {
                self.toast = None;
                return;
            }
            egui::Area::new(Id::unique("toast")).anchor(Align2::CENTER_TOP, vec2(0.0, 60.0)).show(ctx, |ui| {
                Frame::new().fill(RED).corner_radius(CornerRadius::same(6)).inner_margin(Margin::symmetric(14, 8)).show(ui, |ui| {
                    ui.label(RichText::new(msg).color(Color32::WHITE));
                });
            });
        }
    }
}

fn member_row(ui: &mut egui::Ui, name: &str, online: bool) {
    let (row, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 42.0), Sense::hover());
    if resp.hovered() {
        ui.painter().rect_filled(row, CornerRadius::same(4), BG_HOVER);
    }
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(row.shrink2(vec2(8.0, 5.0))).layout(Layout::left_to_right(Align::Center)));
    if !online {
        child.set_opacity(0.4);
    }
    avatar(&mut child, name, 32.0, Some(online));
    child.add_space(10.0);
    child.label(RichText::new(name).size(15.0).color(if online { TEXT } else { MUTED }));
}

fn render_content(ui: &mut egui::Ui, content: &str, edited: bool) {
    let parts: Vec<&str> = content.split("```").collect();
    for (i, part) in parts.iter().enumerate() {
        if i % 2 == 1 {
            let code = part.strip_prefix('\n').unwrap_or(part).trim_end();
            Frame::new().fill(BG_SERVERS).corner_radius(CornerRadius::same(4)).inner_margin(Margin::same(8)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(code).monospace().color(TEXT));
            });
        } else if !part.trim().is_empty() {
            let t = part.trim_matches('\n');
            if (t.starts_with("http://") || t.starts_with("https://")) && !t.contains(char::is_whitespace) {
                ui.hyperlink(t);
            } else {
                ui.label(RichText::new(t).size(15.5).color(TEXT));
            }
        }
    }
    if edited {
        ui.label(RichText::new("(edited)").size(10.5).color(MUTED));
    }
}

fn field_label(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).size(11.5).strong().color(MUTED));
    ui.add_space(2.0);
}

fn primary_button(ui: &mut egui::Ui, text: &str) -> bool {
    ui.add(
        egui::Button::new(RichText::new(text).color(Color32::WHITE))
            .fill(ACCENT)
            .min_size(vec2(ui.available_width(), 38.0)),
    )
    .clicked()
}

fn modal(ctx: &egui::Context, title: &str, open: &mut bool, add: impl FnOnce(&mut egui::Ui)) {
    // dim background
    egui::Area::new(Id::unique("modal_bg")).fixed_pos(pos2(0.0, 0.0)).order(egui::Order::Middle).show(ctx, |ui| {
        let screen = ctx.content_rect();
        let r = ui.allocate_rect(screen, Sense::click());
        ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(170));
        if r.clicked() {
            *open = false;
        }
    });
    if ctx.input(|i| i.key_pressed(Key::Escape)) {
        *open = false;
    }
    egui::Window::new(RichText::new(title).size(20.0).strong().color(TEXT_BRIGHT))
        .id(Id::unique(title))
        .collapsible(false)
        .resizable(false)
        .title_bar(true)
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .fixed_size(vec2(420.0, 0.0))
        .frame(Frame::window(&ctx.global_style()).fill(BG_CHAT).inner_margin(Margin::same(20)).corner_radius(CornerRadius::same(8)))
        .show(ctx, add);
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = &ui.ctx().clone();
        self.handle_events(ctx);
        match self.screen {
            Screen::Login => self.login_screen(ui),
            Screen::Chat => self.chat_screen(ui),
        }
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        storage.set_string("username", self.username.clone());
        storage.set_string("address", self.address.clone());
        storage.set_string("host_server", self.host_server.to_string());
    }
}

fn setup_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    // Use the macOS Thai UI font (covers Thai + Latin) as the *primary* UI font so
    // all text has one consistent look; egui's bundled fonts stay as fallback
    // (emoji, symbols). egui >= 0.38 shapes text with HarfRust, so Thai vowels
    // and tone marks are positioned correctly.
    let candidates = [
        "/System/Library/Fonts/Supplemental/Thonburi.ttc",
        "/System/Library/Fonts/Thonburi.ttc",
        "/System/Library/Fonts/ThonburiUI.ttc",
        "/System/Library/Fonts/Supplemental/SukhumvitSet.ttc",
        "/System/Library/Fonts/Supplemental/Ayuthaya.ttf",
    ];
    if let Some(bytes) = candidates.iter().find_map(|p| std::fs::read(p).ok()) {
        fonts.font_data.insert("thai".into(), std::sync::Arc::new(FontData::from_owned(bytes)));
        fonts.families.entry(FontFamily::Proportional).or_default().insert(0, "thai".into());
        // monospace: keep the code font first, Thai as fallback
        fonts.families.entry(FontFamily::Monospace).or_default().push("thai".into());
    }
    ctx.set_fonts(fonts);
}

fn setup_style(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = BG_CHAT;
    v.window_fill = BG_CHAT;
    v.extreme_bg_color = BG_SERVERS;
    v.override_text_color = Some(TEXT);
    v.selection.bg_fill = ACCENT.gamma_multiply(0.6);
    v.hyperlink_color = Color32::from_rgb(0x00, 0xA8, 0xFC);
    v.widgets.inactive.weak_bg_fill = BG_INPUT;
    v.widgets.inactive.bg_fill = BG_INPUT;
    v.widgets.hovered.weak_bg_fill = BG_SELECTED;
    v.widgets.active.weak_bg_fill = BG_SELECTED;
    v.window_stroke = Stroke::NONE;
    ctx.set_visuals_of(egui::Theme::Dark, v);
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = vec2(8.0, 4.0);
        s.spacing.button_padding = vec2(10.0, 4.0);
    });
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("FerroChat")
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([900.0, 560.0]),
        ..Default::default()
    };
    eframe::run_native("FerroChat", options, Box::new(|cc| Ok(Box::new(App::new(cc)))))
}
