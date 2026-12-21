//! Application state, server-event handling and user actions.

use crate::net::{self, NetClient, NetEvent, NetSender};
use crate::theme;
use crate::voice::{self, Mixer, VoiceEngine};
use eframe::egui;
use ferrochat::protocol::*;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    // Appearance
    pub accent_color: u32,
    pub glass_intensity: f32,
    pub chat_font_size: f32,
    pub compact_mode: bool,
    pub zoom_factor: f32,
    pub use_24h_time: bool,

    // Notifications
    pub notifications_enabled: bool,
    pub notify_dm: bool,
    pub notify_mentions: bool,
    pub notify_all_messages: bool,
    pub show_unread_badges: bool,

    // Privacy & Safety
    pub send_typing: bool,
    pub hide_notif_preview: bool,
    pub confirm_destructive: bool,

    // Text & Images
    pub auto_render_images: bool,
    pub show_reply_preview: bool,
    pub show_member_status: bool,
    pub show_role_badges: bool,
    pub enter_to_send: bool,

    // Voice & Audio
    pub input_device: String,
    pub output_device: String,
    pub input_volume: f32,
    pub output_volume: f32,
    pub push_to_talk: bool,
    pub ptt_key: String,
    pub vad_threshold: f32,

    // Keybinds
    pub enable_shortcuts: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            accent_color: 0x5E8BFF,
            glass_intensity: 1.0,
            chat_font_size: 15.5,
            compact_mode: false,
            zoom_factor: 1.0,
            use_24h_time: true,
            notifications_enabled: true,
            notify_dm: true,
            notify_mentions: true,
            notify_all_messages: false,
            show_unread_badges: true,
            send_typing: true,
            hide_notif_preview: false,
            confirm_destructive: true,
            auto_render_images: true,
            show_reply_preview: true,
            show_member_status: true,
            show_role_badges: true,
            enter_to_send: true,
            input_device: String::new(),
            output_device: String::new(),
            input_volume: 1.0,
            output_volume: 1.0,
            push_to_talk: false,
            ptt_key: "F2".into(),
            vad_threshold: voice::DEFAULT_VAD_THRESHOLD,
            enable_shortcuts: true,
        }
    }
}

#[derive(PartialEq, Clone, Copy)]
pub enum Screen {
    Auth,
    Connecting,
    Main,
}

#[derive(PartialEq, Clone, Copy)]
pub enum AuthMode {
    Login,
    Register,
    ForgotRequest,
    ForgotReset,
}

#[derive(PartialEq, Clone, Copy, Debug)]
pub enum View {
    Home,
    Server(i64),
}

#[derive(Default)]
pub struct ChannelMsgs {
    pub list: Vec<ChatMessage>,
    pub has_more: bool,
    pub loading_older: bool,
}

#[derive(Clone, Copy, PartialEq)]
pub enum EmojiTarget {
    Reaction(i64),
}

#[derive(Clone, Copy, PartialEq)]
pub enum SettingsTab {
    Account,
    Profile,
    Privacy,
    Appearance,
    Notifications,
    Voice,
    TextAndImages,
    Keybinds,
    Activity,
}

pub enum Modal {
    AddServer,
    CreateServer {
        name: String,
    },
    JoinServer {
        code: String,
    },
    CreateChannel {
        server_id: i64,
        name: String,
        topic: String,
        kind: ChannelKind,
    },
    EditChannel {
        channel_id: i64,
        name: String,
        topic: String,
    },
    ServerSettings {
        server_id: i64,
        name: String,
    },
    Invite {
        server_id: i64,
        code: Option<String>,
    },
    NewDm {
        filter: String,
    },
    Settings {
        tab: SettingsTab,
        display_name: String,
        about: String,
        custom_status: String,
        color: u32,
        email: String,
        email_pw: String,
        old_pw: String,
        new_pw: String,
    },
    Confirm {
        title: String,
        body: String,
        action: ClientMsg,
    },
}

pub struct App {
    pub rt: tokio::runtime::Runtime,
    pub screen: Screen,

    // auth form
    pub auth_mode: AuthMode,
    pub username: String,
    pub email: String,
    pub password: String,
    pub password2: String,
    pub reset_identifier: String,
    pub reset_code: String,
    pub address: String,
    pub auth_error: Option<String>,
    pub auth_notice: Option<String>,
    pub auth_pending: Option<std::sync::mpsc::Receiver<Result<ServerMsg, String>>>,
    pub tokens: HashMap<String, String>,

    // connection
    pub net: Option<NetClient>,
    pub connected: bool,
    pub conn_retrying: bool,
    pub http_base: String,
    pub conn_key: String,

    // voice
    pub mixer: Arc<Mixer>,
    pub voice: Option<VoiceEngine>,
    pub voice_channel: Option<i64>,
    pub muted: bool,
    pub deafened: bool,

    // data
    pub me: Option<UserInfo>,
    pub my_email: String,
    pub my_status: Status,
    pub users: HashMap<UserId, UserInfo>,
    pub presence: HashMap<UserId, Status>,
    pub servers: Vec<ServerInfo>,
    pub dms: Vec<DmInfo>,
    pub voice_states: HashMap<i64, Vec<VoiceMember>>,
    pub messages: HashMap<i64, ChannelMsgs>,
    pub requested: HashSet<i64>,
    pub unread: HashSet<i64>,
    pub mention_counts: HashMap<i64, u32>,
    pub typing: HashMap<i64, HashMap<UserId, Instant>>,
    pub dm_last_activity: HashMap<i64, i64>,

    // navigation
    pub view: View,
    pub last_channel: HashMap<i64, i64>,
    pub last_dm: Option<i64>,
    pub current_channel: Option<i64>,
    pub show_members: bool,

    // composer
    pub input: String,
    pub reply_to: Option<ChatMessage>,
    pub pending_file: Option<(String, Vec<u8>)>,
    pub editing: Option<(i64, String)>,
    pub last_typing_sent: Option<Instant>,
    pub emoji_picker: Option<EmojiTarget>,
    pub emoji_pos: egui::Pos2,
    pub server_menu_open: bool,
    pub status_menu_open: bool,
    pub focus_input: bool,

    // overlays & settings
    pub settings: AppSettings,
    pub input_devices: Vec<String>,
    pub output_devices: Vec<String>,
    pub modal: Option<Modal>,
    pub pins: Option<(i64, Vec<ChatMessage>)>,
    pub search_query: String,
    pub search_results: Option<(String, Vec<ChatMessage>)>,
    pub profile_popup: Option<(UserId, egui::Pos2)>,
    pub toast: Option<(String, Instant, bool)>,
    pub scroll_to_bottom: bool,
    pub scroll_frames: u8,
    pub window_focused: bool,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let get = |k: &str| cc.storage.and_then(|s| s.get_string(k));
        let tokens: HashMap<String, String> =
            get("tokens").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        let settings: AppSettings = get("settings").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        let mixer = Arc::new(Mixer::default());
        mixer.set_output_gain(settings.output_volume);
        let mut app = Self {
            rt: tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("tokio runtime"),
            screen: Screen::Auth,
            auth_mode: AuthMode::Login,
            username: get("username").unwrap_or_default(),
            email: String::new(),
            password: String::new(),
            password2: String::new(),
            reset_identifier: String::new(),
            reset_code: String::new(),
            address: DEFAULT_SERVER.to_string(),
            auth_error: None,
            auth_notice: None,
            auth_pending: None,
            tokens,
            net: None,
            connected: false,
            conn_retrying: false,
            http_base: String::new(),
            conn_key: String::new(),
            mixer,
            voice: None,
            voice_channel: None,
            muted: false,
            deafened: false,
            me: None,
            my_email: String::new(),
            my_status: Status::Online,
            users: HashMap::new(),
            presence: HashMap::new(),
            servers: vec![],
            dms: vec![],
            voice_states: HashMap::new(),
            messages: HashMap::new(),
            requested: HashSet::new(),
            unread: HashSet::new(),
            mention_counts: HashMap::new(),
            typing: HashMap::new(),
            dm_last_activity: HashMap::new(),
            view: View::Home,
            last_channel: HashMap::new(),
            last_dm: None,
            current_channel: None,
            show_members: true,
            input: String::new(),
            reply_to: None,
            pending_file: None,
            editing: None,
            last_typing_sent: None,
            emoji_picker: None,
            emoji_pos: egui::Pos2::ZERO,
            server_menu_open: false,
            status_menu_open: false,
            focus_input: true,
            settings,
            input_devices: vec![],
            output_devices: vec![],
            modal: None,
            pins: None,
            search_query: String::new(),
            search_results: None,
            profile_popup: None,
            toast: None,
            scroll_to_bottom: true,
            scroll_frames: 0,
            window_focused: true,
        };
        // auto-login with a saved session
        let key = app.connection_key();
        if let Some(token) = app.tokens.get(&key).cloned() {
            app.connect(&cc.egui_ctx, ClientMsg::Resume { token });
        }
        app
    }

    pub fn save(&self, storage: &mut dyn eframe::Storage) {
        storage.set_string("username", self.username.clone());
        storage.set_string("tokens", serde_json::to_string(&self.tokens).unwrap_or_default());
        storage.set_string("settings", serde_json::to_string(&self.settings).unwrap_or_default());
    }

    pub fn accent(&self) -> egui::Color32 {
        theme::rgb(self.settings.accent_color)
    }

    pub fn refresh_audio_devices(&mut self) {
        self.input_devices = voice::list_input_devices();
        self.output_devices = voice::list_output_devices();
    }

    pub fn open_settings(&mut self, tab: SettingsTab) {
        let Some(me) = self.me.clone() else { return };
        self.refresh_audio_devices();
        self.modal = Some(Modal::Settings {
            tab,
            display_name: me.display_name,
            about: me.about,
            custom_status: me.custom_status,
            color: me.color,
            email: self.my_email.clone(),
            email_pw: String::new(),
            old_pw: String::new(),
            new_pw: String::new(),
        });
    }

    pub fn ptt_egui_key(&self) -> egui::Key {
        match self.settings.ptt_key.as_str() {
            "F4" => egui::Key::F4,
            "F8" => egui::Key::F8,
            "Space" => egui::Key::Space,
            "Tab" => egui::Key::Tab,
            _ => egui::Key::F2,
        }
    }

    fn connection_key(&self) -> String {
        net::normalize_url(&self.address, DEFAULT_PORT).0
    }

    pub fn sender(&self) -> Option<NetSender> {
        self.net.as_ref().map(|n| n.tx.clone())
    }

    pub fn send(&self, m: ClientMsg) {
        if let Some(n) = &self.net {
            n.tx.send(m);
        }
    }

    pub fn toast(&mut self, msg: impl Into<String>, error: bool) {
        self.toast = Some((msg.into(), Instant::now(), error));
    }

    // ------------------------------------------------------------ connection

    pub fn connect(&mut self, ctx: &egui::Context, auth: ClientMsg) {
        let (url, http) = net::normalize_url(&self.address, DEFAULT_PORT);
        self.conn_key = self.connection_key();
        self.http_base = http;
        self.conn_retrying = false;
        self.net = Some(NetClient::start(&self.rt, url, auth, self.mixer.clone(), ctx.clone()));
        self.screen = Screen::Connecting;
        self.auth_error = None;
    }

    pub fn submit_auth(&mut self, ctx: &egui::Context) {
        if self.auth_pending.is_some() {
            return;
        }
        self.auth_error = None;
        self.auth_notice = None;
        match self.auth_mode {
            AuthMode::Login => {
                let username = self.username.trim().to_string();
                if username.is_empty() || self.password.is_empty() {
                    self.auth_error = Some("กรุณากรอกชื่อผู้ใช้และรหัสผ่าน".into());
                    return;
                }
                self.connect(ctx, ClientMsg::Login { username, password: self.password.clone() });
            }
            AuthMode::Register => {
                let username = self.username.trim().to_string();
                let email = self.email.trim().to_string();
                if username.is_empty() || self.password.is_empty() {
                    self.auth_error = Some("กรุณากรอกชื่อผู้ใช้และรหัสผ่าน".into());
                    return;
                }
                if email.is_empty() || !email.contains('@') {
                    self.auth_error = Some("กรุณากรอกอีเมลให้ถูกต้อง (ใช้สำหรับกู้คืนรหัสผ่าน)".into());
                    return;
                }
                if self.password != self.password2 {
                    self.auth_error = Some("รหัสผ่านไม่ตรงกัน".into());
                    return;
                }
                self.connect(ctx, ClientMsg::Register { username, password: self.password.clone(), email });
            }
            AuthMode::ForgotRequest => {
                let identifier = self.reset_identifier.trim().to_string();
                if identifier.is_empty() {
                    self.auth_error = Some("กรุณากรอกชื่อผู้ใช้หรืออีเมล".into());
                    return;
                }
                let (url, _) = net::normalize_url(&self.address, DEFAULT_PORT);
                self.auth_pending = Some(NetClient::request_once(
                    &self.rt,
                    url,
                    ClientMsg::RequestPasswordReset { identifier },
                    ctx.clone(),
                ));
            }
            AuthMode::ForgotReset => {
                let identifier = self.reset_identifier.trim().to_string();
                let code = self.reset_code.trim().to_string();
                if identifier.is_empty() || code.is_empty() {
                    self.auth_error = Some("กรุณากรอกชื่อผู้ใช้/อีเมล และรหัส OTP".into());
                    return;
                }
                if self.password.chars().count() < 6 {
                    self.auth_error = Some("รหัสผ่านใหม่ต้องมีอย่างน้อย 6 ตัวอักษร".into());
                    return;
                }
                if self.password != self.password2 {
                    self.auth_error = Some("รหัสผ่านไม่ตรงกัน".into());
                    return;
                }
                let (url, _) = net::normalize_url(&self.address, DEFAULT_PORT);
                self.auth_pending = Some(NetClient::request_once(
                    &self.rt,
                    url,
                    ClientMsg::ResetPassword { identifier, code, new_password: self.password.clone() },
                    ctx.clone(),
                ));
            }
        }
    }

    pub fn logout(&mut self) {
        self.leave_voice();
        self.tokens.remove(&self.conn_key);
        self.net = None;
        self.connected = false;
        self.me = None;
        self.my_email.clear();
        self.servers.clear();
        self.dms.clear();
        self.messages.clear();
        self.requested.clear();
        self.unread.clear();
        self.mention_counts.clear();
        self.users.clear();
        self.presence.clear();
        self.current_channel = None;
        self.view = View::Home;
        self.modal = None;
        self.password.clear();
        self.password2.clear();
        self.auth_mode = AuthMode::Login;
        self.auth_error = None;
        self.auth_notice = None;
        self.auth_pending = None;
        self.screen = Screen::Auth;
    }

    // ------------------------------------------------------------ lookups

    pub fn my_id(&self) -> UserId {
        self.me.as_ref().map(|m| m.id).unwrap_or(-1)
    }

    pub fn user_name(&self, id: UserId) -> String {
        self.users
            .get(&id)
            .map(|u| if u.display_name.is_empty() { u.username.clone() } else { u.display_name.clone() })
            .unwrap_or_else(|| "ไม่ทราบชื่อ".into())
    }

    pub fn user_color(&self, id: UserId) -> u32 {
        self.users.get(&id).map(|u| u.color).unwrap_or(0)
    }

    pub fn status_of(&self, id: UserId) -> Status {
        if id == self.my_id() {
            return if self.connected { self.my_status } else { Status::Offline };
        }
        self.presence.get(&id).copied().unwrap_or(Status::Offline)
    }

    pub fn server(&self, id: i64) -> Option<&ServerInfo> {
        self.servers.iter().find(|s| s.id == id)
    }

    pub fn channel(&self, id: i64) -> Option<&ChannelInfo> {
        self.servers.iter().flat_map(|s| s.channels.iter()).find(|c| c.id == id)
    }

    pub fn dm(&self, channel_id: i64) -> Option<&DmInfo> {
        self.dms.iter().find(|d| d.channel_id == channel_id)
    }

    pub fn dm_partner(&self, dm: &DmInfo) -> UserId {
        let me = self.my_id();
        dm.user_ids.iter().copied().find(|u| *u != me).unwrap_or(me)
    }

    pub fn my_role(&self, server_id: i64) -> Option<Role> {
        let me = self.my_id();
        self.server(server_id)?.members.iter().find(|m| m.user_id == me).map(|m| m.role)
    }

    pub fn role_in(&self, server_id: i64, user: UserId) -> Option<Role> {
        self.server(server_id)?.members.iter().find(|m| m.user_id == user).map(|m| m.role)
    }

    pub fn current_server_id(&self) -> Option<i64> {
        match self.view {
            View::Server(id) => Some(id),
            View::Home => None,
        }
    }

    pub fn channel_title(&self, id: i64) -> String {
        if let Some(c) = self.channel(id) {
            return format!("#{}", c.name);
        }
        if let Some(dm) = self.dm(id) {
            return format!("@{}", self.user_name(self.dm_partner(dm)));
        }
        "ไม่ทราบห้อง".into()
    }

    pub fn mention_map(&self) -> HashMap<String, (UserId, String)> {
        self.users.values().map(|u| (u.username.to_lowercase(), (u.id, self.user_name(u.id)))).collect()
    }

    // ------------------------------------------------------------ navigation

    pub fn open_channel(&mut self, id: i64) {
        if self.channel(id).is_some_and(|c| c.kind == ChannelKind::Voice) {
            self.join_voice(id);
            return;
        }
        if self.current_channel != Some(id) {
            self.editing = None;
            self.reply_to = None;
            self.pins = None;
        }
        self.current_channel = Some(id);
        self.unread.remove(&id);
        self.mention_counts.remove(&id);
        self.scroll_to_bottom = true;
        self.focus_input = true;
        if let Some(c) = self.channel(id) {
            if let Some(sid) = c.server_id {
                self.last_channel.insert(sid, id);
                self.view = View::Server(sid);
            }
        } else if self.dm(id).is_some() {
            self.view = View::Home;
            self.last_dm = Some(id);
        }
        if !self.requested.contains(&id) {
            self.requested.insert(id);
            self.send(ClientMsg::FetchHistory { channel_id: id, before: None });
        }
    }

    pub fn open_server(&mut self, sid: i64) {
        self.view = View::Server(sid);
        self.search_results = None;
        let target = self
            .last_channel
            .get(&sid)
            .copied()
            .filter(|c| self.channel(*c).is_some())
            .or_else(|| self.server(sid)?.channels.iter().find(|c| c.kind == ChannelKind::Text).map(|c| c.id));
        match target {
            Some(c) => self.open_channel(c),
            None => self.current_channel = None,
        }
    }

    pub fn open_home(&mut self) {
        self.view = View::Home;
        self.search_results = None;
        match self.last_dm.filter(|d| self.dm(*d).is_some()) {
            Some(d) => self.open_channel(d),
            None => self.current_channel = None,
        }
    }

    pub fn load_older(&mut self, channel_id: i64) {
        let Some(cm) = self.messages.get_mut(&channel_id) else { return };
        if cm.loading_older || !cm.has_more {
            return;
        }
        cm.loading_older = true;
        let before = cm.list.first().map(|m| m.id);
        self.send(ClientMsg::FetchHistory { channel_id, before });
    }

    // ------------------------------------------------------------ voice

    pub fn join_voice(&mut self, channel_id: i64) {
        if self.voice_channel == Some(channel_id) {
            return;
        }
        let Some(sender) = self.sender() else { return };
        self.send(ClientMsg::VoiceJoin { channel_id });
        if self.voice.is_none() {
            let in_dev = (!self.settings.input_device.is_empty()).then_some(self.settings.input_device.as_str());
            let out_dev = (!self.settings.output_device.is_empty()).then_some(self.settings.output_device.as_str());
            let engine = VoiceEngine::start(sender, self.mixer.clone(), in_dev, out_dev);
            if let Some(w) = &engine.warning {
                self.toast(format!("เสียง: {w}"), true);
            }
            self.voice = Some(engine);
        }
        self.voice_channel = Some(channel_id);
        self.apply_voice_flags();
    }

    pub fn restart_voice_if_active(&mut self) {
        if let Some(vc) = self.voice_channel {
            let Some(sender) = self.sender() else { return };
            self.voice = None;
            voice::stop(&self.mixer);
            let in_dev = (!self.settings.input_device.is_empty()).then_some(self.settings.input_device.as_str());
            let out_dev = (!self.settings.output_device.is_empty()).then_some(self.settings.output_device.as_str());
            let engine = VoiceEngine::start(sender, self.mixer.clone(), in_dev, out_dev);
            if let Some(w) = &engine.warning {
                self.toast(format!("เสียง: {w}"), true);
            }
            self.voice = Some(engine);
            self.voice_channel = Some(vc);
            self.apply_voice_flags();
        }
    }

    pub fn leave_voice(&mut self) {
        if self.voice_channel.take().is_some() {
            self.send(ClientMsg::VoiceLeave);
        }
        self.voice = None;
        voice::stop(&self.mixer);
    }

    pub fn apply_voice_flags(&mut self) {
        if let Some(v) = &self.voice {
            v.ctl.muted.store(self.muted || self.deafened, Ordering::Relaxed);
            v.ctl.set_input_gain(self.settings.input_volume);
            v.ctl.set_vad_threshold(self.settings.vad_threshold);
            v.ctl.push_to_talk.store(self.settings.push_to_talk, Ordering::Relaxed);
        }
        self.mixer.deafened.store(self.deafened, Ordering::Relaxed);
        self.mixer.set_output_gain(self.settings.output_volume);
        if self.voice_channel.is_some() {
            self.send(ClientMsg::VoiceState { muted: self.muted || self.deafened, deafened: self.deafened });
        }
    }

    pub fn is_speaking(&self, uid: UserId) -> bool {
        if uid == self.my_id() {
            return self.voice.as_ref().is_some_and(|v| v.ctl.sending.load(Ordering::Relaxed));
        }
        self.mixer.is_speaking(uid)
    }

    // ------------------------------------------------------------ composer

    pub fn send_current(&mut self) {
        let Some(ch) = self.current_channel else { return };
        let text = self.input.trim().to_string();
        if text.is_empty() && self.pending_file.is_none() {
            return;
        }
        let attachment = self.pending_file.take().map(|(filename, bytes)| {
            use base64::Engine as _;
            NewAttachment { filename, data: base64::engine::general_purpose::STANDARD.encode(bytes) }
        });
        let reply_to = self.reply_to.take().map(|m| m.id);
        self.send(ClientMsg::SendMessage { channel_id: ch, content: text, reply_to, attachment });
        self.input.clear();
        self.last_typing_sent = None;
        self.scroll_to_bottom = true;
    }

    pub fn attach_path(&mut self, path: &std::path::Path) {
        match std::fs::read(path) {
            Ok(bytes) if bytes.len() > MAX_ATTACHMENT_BYTES => {
                self.toast(format!("ไฟล์ใหญ่เกินไป (สูงสุด {} MB)", MAX_ATTACHMENT_BYTES / 1024 / 1024), true)
            }
            Ok(bytes) => {
                let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "ไฟล์".into());
                self.pending_file = Some((name, bytes));
                self.focus_input = true;
            }
            Err(_) => self.toast("ไม่สามารถอ่านไฟล์ได้", true),
        }
    }

    // ------------------------------------------------------------ events

    pub fn handle_events(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.auth_pending {
            match rx.try_recv() {
                Ok(Ok(ServerMsg::PasswordResetSent { message })) => {
                    self.auth_pending = None;
                    self.auth_error = None;
                    self.auth_notice = Some(localize_server_msg(&message));
                    self.password.clear();
                    self.password2.clear();
                    self.reset_code.clear();
                    self.auth_mode = AuthMode::ForgotReset;
                }
                Ok(Ok(ServerMsg::PasswordResetOk { message })) => {
                    self.auth_pending = None;
                    self.auth_error = None;
                    let text = localize_server_msg(&message);
                    self.auth_notice = Some(text.clone());
                    self.toast(text, false);
                    self.password.clear();
                    self.password2.clear();
                    self.reset_code.clear();
                    self.auth_mode = AuthMode::Login;
                }
                Ok(Ok(ServerMsg::AuthError { message })) => {
                    self.auth_pending = None;
                    self.auth_notice = None;
                    self.auth_error = Some(localize_server_msg(&message));
                }
                Ok(Ok(_)) => {
                    self.auth_pending = None;
                }
                Ok(Err(e)) => {
                    self.auth_pending = None;
                    self.auth_notice = None;
                    self.auth_error = Some(localize_server_msg(&e));
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.auth_pending = None;
                    self.auth_error = Some("ไม่สามารถเชื่อมต่อเซิร์ฟเวอร์ได้".into());
                }
            }
        }
        let Some(net) = &self.net else { return };
        let events: Vec<NetEvent> = net.rx.try_iter().collect();
        for ev in events {
            match ev {
                NetEvent::Connected => self.conn_retrying = false,
                NetEvent::Disconnected => {
                    self.conn_retrying = true;
                    if self.connected {
                        self.connected = false;
                    }
                    self.voice_states.clear();
                }
                NetEvent::Msg(m) => self.handle_server_msg(*m, ctx),
            }
        }
    }

    fn upsert_server(&mut self, server: ServerInfo) {
        match self.servers.iter_mut().find(|s| s.id == server.id) {
            Some(s) => *s = server,
            None => self.servers.push(server),
        }
    }

    fn handle_server_msg(&mut self, m: ServerMsg, ctx: &egui::Context) {
        match m {
            ServerMsg::AuthOk { token, me, email } => {
                self.tokens.insert(self.conn_key.clone(), token);
                self.username = me.username.clone();
                self.my_email = email;
                self.email.clear();
                self.password.clear();
                self.password2.clear();
                self.users.insert(me.id, me.clone());
                self.me = Some(me);
            }
            ServerMsg::AuthError { message } => {
                self.tokens.remove(&self.conn_key);
                self.net = None;
                self.auth_error = Some(localize_server_msg(&message));
                self.screen = Screen::Auth;
            }
            ServerMsg::PasswordResetSent { .. } | ServerMsg::PasswordResetOk { .. } => {}
            ServerMsg::EmailUpdated { email } => {
                self.my_email = email.clone();
                if let Some(Modal::Settings { email: field, .. }) = &mut self.modal {
                    *field = email;
                }
            }
            ServerMsg::Ready { servers, dms, users, presence, voice } => {
                let first_ready = self.screen != Screen::Main;
                self.connected = true;
                self.screen = Screen::Main;
                self.servers = servers;
                self.dms = dms;
                self.users = users.into_iter().map(|u| (u.id, u)).collect();
                let presence: HashMap<UserId, Status> = presence.into_iter().collect();
                if let Some(me) = &self.me {
                    self.my_status = presence.get(&me.id).copied().unwrap_or(Status::Online);
                }
                self.presence = presence;
                self.voice_states = voice.into_iter().collect();
                // reload everything we had open
                self.requested.clear();
                self.messages.retain(|_, _| false);
                if let Some(vc) = self.voice_channel {
                    if self.channel(vc).is_some() {
                        self.send(ClientMsg::VoiceJoin { channel_id: vc });
                        let (m, d) = (self.muted, self.deafened);
                        self.send(ClientMsg::VoiceState { muted: m || d, deafened: d });
                    } else {
                        self.leave_voice();
                    }
                }
                if first_ready {
                    match self.servers.first().map(|s| s.id) {
                        Some(sid) => self.open_server(sid),
                        None => self.open_home(),
                    }
                } else {
                    match self.current_channel.filter(|c| self.channel(*c).is_some() || self.dm(*c).is_some()) {
                        Some(c) => {
                            self.current_channel = None;
                            self.open_channel(c);
                        }
                        None => self.open_home(),
                    }
                }
            }
            ServerMsg::History { channel_id, before, messages, has_more } => {
                let cm = self.messages.entry(channel_id).or_default();
                if before.is_some() {
                    let mut older = messages;
                    older.append(&mut cm.list);
                    cm.list = older;
                } else {
                    cm.list = messages;
                    if Some(channel_id) == self.current_channel {
                        self.scroll_to_bottom = true;
                    }
                }
                cm.has_more = has_more;
                cm.loading_older = false;
                if let Some(last) = cm.list.last() {
                    self.dm_last_activity.insert(channel_id, last.timestamp);
                }
            }
            ServerMsg::NewMessage { message } => self.on_new_message(message, ctx),
            ServerMsg::MessageUpdated { message } => {
                if let Some(cm) = self.messages.get_mut(&message.channel_id) {
                    if let Some(m) = cm.list.iter_mut().find(|m| m.id == message.id) {
                        *m = message.clone();
                    }
                    for m in cm.list.iter_mut() {
                        if let Some(r) = &mut m.reply_to {
                            if r.id == message.id {
                                r.content = message.content.chars().take(120).collect();
                            }
                        }
                    }
                }
                if let Some((cid, pins)) = &mut self.pins {
                    if *cid == message.channel_id {
                        pins.retain(|p| p.id != message.id);
                        if message.pinned {
                            pins.insert(0, message);
                            pins.sort_by_key(|p| -p.id);
                        }
                    }
                }
            }
            ServerMsg::MessageDeleted { channel_id, message_id } => {
                if let Some(cm) = self.messages.get_mut(&channel_id) {
                    cm.list.retain(|m| m.id != message_id);
                }
                if let Some((_, pins)) = &mut self.pins {
                    pins.retain(|p| p.id != message_id);
                }
                if self.reply_to.as_ref().is_some_and(|r| r.id == message_id) {
                    self.reply_to = None;
                }
            }
            ServerMsg::Pins { channel_id, messages } => self.pins = Some((channel_id, messages)),
            ServerMsg::SearchResults { query, messages } => self.search_results = Some((query, messages)),
            ServerMsg::Typing { channel_id, user_id } => {
                self.typing.entry(channel_id).or_default().insert(user_id, Instant::now());
            }
            ServerMsg::ServerUpdated { server } => {
                let sid = server.id;
                let is_new = self.server(sid).is_none();
                self.upsert_server(server);
                if is_new {
                    self.open_server(sid);
                } else if let Some(c) = self.current_channel {
                    // our channel was deleted
                    if self.current_server_id() == Some(sid) && self.channel(c).is_none() {
                        self.open_server(sid);
                    }
                }
                if let Some(vc) = self.voice_channel {
                    if self.channel(vc).is_none() {
                        self.leave_voice();
                    }
                }
            }
            ServerMsg::ServerRemoved { server_id } => {
                let channels: Vec<i64> =
                    self.server(server_id).map(|s| s.channels.iter().map(|c| c.id).collect()).unwrap_or_default();
                self.servers.retain(|s| s.id != server_id);
                if self.voice_channel.is_some_and(|v| channels.contains(&v)) {
                    self.leave_voice();
                }
                if self.view == View::Server(server_id) {
                    self.open_home();
                }
            }
            ServerMsg::InviteCreated { server_id, code } => {
                if let Some(Modal::Invite { server_id: s, code: c }) = &mut self.modal {
                    if *s == server_id {
                        *c = Some(code);
                    }
                }
            }
            ServerMsg::DmOpened { dm, focus } => {
                let id = dm.channel_id;
                if self.dm(id).is_none() {
                    self.dms.push(dm);
                }
                self.dm_last_activity.entry(id).or_insert(db_now());
                if focus {
                    self.view = View::Home;
                    self.open_channel(id);
                }
            }
            ServerMsg::UserUpdated { user } => {
                if self.me.as_ref().is_some_and(|m| m.id == user.id) {
                    self.me = Some(user.clone());
                }
                self.users.insert(user.id, user);
            }
            ServerMsg::Presence { user_id, status } => {
                if user_id == self.my_id() {
                    // we know our own preference; others see Offline when invisible
                    return;
                }
                if status == Status::Offline {
                    self.presence.remove(&user_id);
                } else {
                    self.presence.insert(user_id, status);
                }
            }
            ServerMsg::VoiceStates { voice } => {
                self.voice_states = voice.into_iter().collect();
                // if the server dropped us (kicked / channel deleted), stop audio
                if let Some(vc) = self.voice_channel {
                    let me = self.my_id();
                    let still = self.voice_states.get(&vc).is_some_and(|v| v.iter().any(|x| x.user_id == me));
                    if !still && self.connected {
                        self.voice_channel = None;
                        self.voice = None;
                        voice::stop(&self.mixer);
                    }
                }
            }
            ServerMsg::Info { message } => self.toast(localize_server_msg(&message), false),
            ServerMsg::Error { message } => self.toast(localize_server_msg(&message), true),
        }
    }

    fn on_new_message(&mut self, message: ChatMessage, ctx: &egui::Context) {
        let ch = message.channel_id;
        let me = self.my_id();
        if let Some(t) = self.typing.get_mut(&ch) {
            t.remove(&message.author_id);
        }
        self.dm_last_activity.insert(ch, message.timestamp);
        let viewing = Some(ch) == self.current_channel && self.window_focused;
        let is_dm = self.dm(ch).is_some();
        let mentioned = self.me.as_ref().is_some_and(|u| crate::markdown::mentions(&message.content, &u.username))
            || message.reply_to.as_ref().is_some_and(|r| r.author_id == me);
        if message.author_id != me {
            if !viewing {
                self.unread.insert(ch);
                if is_dm || mentioned {
                    *self.mention_counts.entry(ch).or_insert(0) += 1;
                }
            }
            let should_notify = self.settings.notifications_enabled
                && !viewing
                && self.my_status != Status::Dnd
                && ((is_dm && self.settings.notify_dm)
                    || (mentioned && self.settings.notify_mentions)
                    || self.settings.notify_all_messages);
            if should_notify {
                let title = if is_dm {
                    self.user_name(message.author_id)
                } else {
                    format!("{} ({})", self.user_name(message.author_id), self.channel_title(ch))
                };
                let body = if self.settings.hide_notif_preview {
                    "มีข้อความใหม่".to_string()
                } else if message.content.is_empty() {
                    message.attachment.as_ref().map(|a| format!("ไฟล์แนบ: {}", a.filename)).unwrap_or_default()
                } else {
                    message.content.clone()
                };
                notify(&title, &body);
            }
        } else if Some(ch) == self.current_channel {
            self.scroll_to_bottom = true;
        }
        if Some(ch) == self.current_channel {
            self.scroll_to_bottom = true;
        }
        if let Some(cm) = self.messages.get_mut(&ch) {
            cm.list.push(message);
        }
        ctx.request_repaint();
    }

    pub fn tick(&mut self) {
        let now = Instant::now();
        for t in self.typing.values_mut() {
            t.retain(|_, at| now.duration_since(*at) < Duration::from_secs(5));
        }
        if self.toast.as_ref().is_some_and(|(_, at, _)| at.elapsed() > Duration::from_secs(4)) {
            self.toast = None;
        }
        if self.window_focused {
            if let Some(c) = self.current_channel {
                self.unread.remove(&c);
                self.mention_counts.remove(&c);
            }
        }
    }
}

fn localize_server_msg(msg: &str) -> String {
    match msg {
        "Password changed" => "เปลี่ยนรหัสผ่านเรียบร้อยแล้ว".into(),
        "Email updated" => "อัปเดตอีเมลเรียบร้อยแล้ว".into(),
        "OTP sent to your email" => "ส่งรหัส OTP ไปยังอีเมลของคุณแล้ว (หมดอายุใน 10 นาที)".into(),
        "Password has been reset" => "ตั้งรหัสผ่านใหม่เรียบร้อยแล้ว กรุณาเข้าสู่ระบบด้วยรหัสผ่านใหม่".into(),
        "Wrong username or password" => "ชื่อผู้ใช้หรือรหัสผ่านไม่ถูกต้อง".into(),
        "That username is taken" => "ชื่อผู้ใช้นี้มีคนใช้งานแล้ว".into(),
        "That email is already in use" => "อีเมลนี้ถูกใช้งานกับบัญชีอื่นแล้ว".into(),
        "Invalid email address" => "รูปแบบอีเมลไม่ถูกต้อง".into(),
        "Account not found" => "ไม่พบบัญชีผู้ใช้หรืออีเมลนี้".into(),
        "No email is linked to this account" => "บัญชีนี้ยังไม่ได้ผูกอีเมลไว้".into(),
        "Please enter your username or email" => "กรุณากรอกชื่อผู้ใช้หรืออีเมล".into(),
        "Please enter your username/email and OTP code" => "กรุณากรอกชื่อผู้ใช้/อีเมล และรหัส OTP".into(),
        "Please wait 60 seconds before requesting a new code" => "กรุณารอ 60 วินาทีก่อนขอรหัส OTP ใหม่".into(),
        "No active reset code, please request a new code" => "ไม่มีรหัส OTP ที่ใช้งานอยู่ กรุณาขอรหัสใหม่".into(),
        "Reset code has expired" => "รหัส OTP หมดอายุแล้ว กรุณาขอรหัสใหม่".into(),
        "Too many wrong attempts, please request a new code" => "กรอกรหัส OTP ผิดเกินจำนวนครั้งที่กำหนด กรุณาขอรหัสใหม่".into(),
        "Invalid reset code" => "รหัส OTP ไม่ถูกต้อง".into(),
        "SMTP is not configured on this server" => "ระบบส่งอีเมลยังไม่ได้ตั้งค่าบนเซิร์ฟเวอร์".into(),
        "Failed to send verification email" => "ส่งอีเมลยืนยันไม่สำเร็จ กรุณาลองใหม่อีกครั้ง".into(),
        "Connection timed out" | "Request timed out" | "Cannot connect to server" | "Connection closed" => {
            "ไม่สามารถเชื่อมต่อเซิร์ฟเวอร์ได้ กรุณาลองใหม่อีกครั้ง".into()
        }
        "Username must be 2–32 characters" => "ชื่อผู้ใช้ต้องมีความยาว 2–32 ตัวอักษร".into(),
        "Username cannot contain spaces, @ or #" => "ชื่อผู้ใช้ห้ามมีช่องว่าง, @ หรือ #".into(),
        "Password must be at least 6 characters" => "รหัสผ่านต้องมีอย่างน้อย 6 ตัวอักษร".into(),
        "New password must be at least 6 characters" => "รหัสผ่านใหม่ต้องมีอย่างน้อย 6 ตัวอักษร".into(),
        "Current password is incorrect" => "รหัสผ่านปัจจุบันไม่ถูกต้อง".into(),
        "Session expired, please log in again" => "เซสชันหมดอายุ กรุณาเข้าสู่ระบบใหม่".into(),
        "Not logged in" => "กรุณาเข้าสู่ระบบก่อน".into(),
        "Channel not found" => "ไม่พบห้องนี้".into(),
        "You are not a member of this server" => "คุณไม่ได้เป็นสมาชิกของเซิร์ฟเวอร์นี้".into(),
        "No access" => "ไม่มีสิทธิ์เข้าถึง".into(),
        "Cannot send text to a voice channel" => "ไม่สามารถส่งข้อความในห้องเสียงได้".into(),
        "Message too long" => "ข้อความยาวเกินไป".into(),
        "Message not found" => "ไม่พบข้อความนี้".into(),
        "You can only edit your own messages" => "คุณสามารถแก้ไขได้เฉพาะข้อความของตัวเอง".into(),
        "Message cannot be empty" => "ข้อความต้องไม่ว่างเปล่า".into(),
        "You can only delete your own messages" => "คุณสามารถลบได้เฉพาะข้อความของตัวเอง".into(),
        "Only admins can pin messages" => "เฉพาะผู้ดูแลเท่านั้นที่ปักหมุดข้อความได้".into(),
        "Server name cannot be empty" => "กรุณากรอกชื่อเซิร์ฟเวอร์".into(),
        "The owner can't leave — delete the server instead" => "เจ้าของไม่สามารถออกได้ กรุณาลบเซิร์ฟเวอร์แทน".into(),
        "Invite is invalid or has expired" => "โค้ดเชิญไม่ถูกต้องหรือหมดอายุแล้ว".into(),
        "You are banned from this server" => "คุณถูกแบนจากเซิร์ฟเวอร์นี้".into(),
        "You are already a member of this server" => "คุณเป็นสมาชิกของเซิร์ฟเวอร์นี้อยู่แล้ว".into(),
        "Channel name cannot be empty" => "กรุณากรอกชื่อห้อง".into(),
        "Invalid channel type" => "ประเภทห้องไม่ถูกต้อง".into(),
        "Cannot edit a DM" => "ไม่สามารถแก้ไขแชทส่วนตัวได้".into(),
        "Cannot delete a DM" => "ไม่สามารถลบแชทส่วนตัวได้".into(),
        "A server needs at least one text channel" => "เซิร์ฟเวอร์ต้องมีห้องข้อความอย่างน้อย 1 ห้อง".into(),
        "Cannot change that role" => "ไม่สามารถเปลี่ยนบทบาทนี้ได้".into(),
        "Not a member" => "ไม่ได้เป็นสมาชิก".into(),
        "User not found" => "ไม่พบผู้ใช้นี้".into(),
        "Not a voice channel" => "ไม่ใช่ห้องเสียง".into(),
        "You can't remove someone with an equal or higher role" => "ไม่สามารถลบผู้ที่มีบทบาทเท่ากันหรือสูงกว่าได้".into(),
        "Bad request" => "คำขอไม่ถูกต้อง".into(),
        s if s.starts_with("File too large") => "ไฟล์มีขนาดใหญ่เกินไป".into(),
        s if s.starts_with("Message too long") => "ข้อความยาวเกินไป".into(),
        s if s.starts_with("You need the ") => "คุณไม่มีสิทธิ์ทำรายการนี้".into(),
        s if s.starts_with("Server error:") => "เกิดข้อผิดพลาด กรุณาลองใหม่อีกครั้ง".into(),
        other => other.to_string(),
    }
}

fn db_now() -> i64 {
    chrono::Utc::now().timestamp()
}

/// macOS notification banner (best effort).
pub fn notify(title: &str, body: &str) {
    let esc = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"").chars().take(200).collect::<String>();
    let script = format!("display notification \"{}\" with title \"Kora\" subtitle \"{}\"", esc(body), esc(title));
    let _ = std::process::Command::new("osascript").arg("-e").arg(script).spawn();
}
