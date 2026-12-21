use serde::{Deserialize, Serialize};

pub const DEFAULT_PORT: u16 = 7878;
pub const DEFAULT_SERVER: &str = "wss://ferrochat.owenx.shop";
pub const MAX_ATTACHMENT_BYTES: usize = 10 * 1024 * 1024;
pub const HISTORY_PAGE: i64 = 50;

/// Voice transport: 16 kHz mono signed 16-bit little-endian PCM.
pub const VOICE_RATE: u32 = 16_000;
pub const VOICE_FRAME: usize = 320; // 20 ms

pub type UserId = i64;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash, Default)]
pub enum Status {
    #[default]
    Online,
    Idle,
    Dnd,
    Invisible,
    Offline,
}

impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Status::Online => "ออนไลน์",
            Status::Idle => "ไม่อยู่",
            Status::Dnd => "ห้ามรบกวน",
            Status::Invisible => "ซ่อนตัว",
            Status::Offline => "ออฟไลน์",
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Role {
    Member = 0,
    Admin = 2,
    Owner = 3,
}

impl Role {
    pub fn from_i64(v: i64) -> Role {
        match v {
            3 => Role::Owner,
            2 => Role::Admin,
            _ => Role::Member,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Role::Owner => "เจ้าของ",
            Role::Admin => "ผู้ดูแล",
            Role::Member => "สมาชิก",
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum ChannelKind {
    Text,
    Voice,
    Dm,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct UserInfo {
    pub id: UserId,
    pub username: String,
    pub display_name: String,
    pub about: String,
    pub custom_status: String,
    pub color: u32, // 0xRRGGBB
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ChannelInfo {
    pub id: i64,
    pub server_id: Option<i64>,
    pub name: String,
    pub topic: String,
    pub kind: ChannelKind,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MemberInfo {
    pub user_id: UserId,
    pub role: Role,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ServerInfo {
    pub id: i64,
    pub name: String,
    pub owner_id: UserId,
    pub channels: Vec<ChannelInfo>,
    pub members: Vec<MemberInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DmInfo {
    pub channel_id: i64,
    pub user_ids: Vec<UserId>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Attachment {
    pub key: String,
    pub filename: String,
    pub size: i64,
    pub mime: String,
}

impl Attachment {
    pub fn is_image(&self) -> bool {
        self.mime.starts_with("image/")
    }
    pub fn url(&self, http_base: &str) -> String {
        format!("{http_base}/files/{}/{}", self.key, urlencode(&self.filename))
    }
}

pub fn urlencode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ReplyPreview {
    pub id: i64,
    pub author_id: UserId,
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Reaction {
    pub emoji: String,
    pub user_ids: Vec<UserId>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ChatMessage {
    pub id: i64,
    pub channel_id: i64,
    pub author_id: UserId,
    pub content: String,
    /// Unix timestamp (seconds, UTC)
    pub timestamp: i64,
    pub edited: bool,
    pub pinned: bool,
    pub reply_to: Option<ReplyPreview>,
    pub attachment: Option<Attachment>,
    pub reactions: Vec<Reaction>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct NewAttachment {
    pub filename: String,
    /// base64-encoded file bytes
    pub data: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct VoiceMember {
    pub user_id: UserId,
    pub muted: bool,
    pub deafened: bool,
}

/// Messages sent from client -> server
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum ClientMsg {
    // auth
    Register {
        username: String,
        password: String,
        #[serde(default)]
        email: String,
    },
    Login {
        username: String,
        password: String,
    },
    Resume {
        token: String,
    },
    RequestPasswordReset {
        identifier: String,
    },
    ResetPassword {
        identifier: String,
        code: String,
        new_password: String,
    },
    // messages
    SendMessage {
        channel_id: i64,
        content: String,
        reply_to: Option<i64>,
        attachment: Option<NewAttachment>,
    },
    EditMessage {
        message_id: i64,
        content: String,
    },
    DeleteMessage {
        message_id: i64,
    },
    FetchHistory {
        channel_id: i64,
        before: Option<i64>,
    },
    React {
        message_id: i64,
        emoji: String,
    },
    SetPinned {
        message_id: i64,
        pinned: bool,
    },
    FetchPins {
        channel_id: i64,
    },
    Search {
        server_id: Option<i64>,
        channel_id: Option<i64>,
        query: String,
    },
    Typing {
        channel_id: i64,
    },
    // servers
    CreateServer {
        name: String,
    },
    RenameServer {
        server_id: i64,
        name: String,
    },
    DeleteServer {
        server_id: i64,
    },
    LeaveServer {
        server_id: i64,
    },
    CreateInvite {
        server_id: i64,
    },
    JoinInvite {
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
    DeleteChannel {
        channel_id: i64,
    },
    Kick {
        server_id: i64,
        user_id: UserId,
    },
    Ban {
        server_id: i64,
        user_id: UserId,
    },
    SetRole {
        server_id: i64,
        user_id: UserId,
        role: Role,
    },
    // dms & profile
    OpenDm {
        user_id: UserId,
    },
    UpdateProfile {
        display_name: String,
        about: String,
        custom_status: String,
        color: u32,
    },
    SetStatus {
        status: Status,
    },
    ChangePassword {
        old: String,
        new: String,
    },
    UpdateEmail {
        email: String,
        password: String,
    },
    // voice (audio itself travels as binary frames)
    VoiceJoin {
        channel_id: i64,
    },
    VoiceLeave,
    VoiceState {
        muted: bool,
        deafened: bool,
    },
}

/// Messages sent from server -> client
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum ServerMsg {
    AuthOk {
        token: String,
        me: UserInfo,
        #[serde(default)]
        email: String,
    },
    AuthError {
        message: String,
    },
    PasswordResetSent {
        message: String,
    },
    PasswordResetOk {
        message: String,
    },
    EmailUpdated {
        email: String,
    },
    Ready {
        servers: Vec<ServerInfo>,
        dms: Vec<DmInfo>,
        users: Vec<UserInfo>,
        /// (user, status) for everyone not offline. (Pairs, not a map: JSON keys must be strings.)
        presence: Vec<(UserId, Status)>,
        voice: Vec<(i64, Vec<VoiceMember>)>,
    },
    History {
        channel_id: i64,
        before: Option<i64>,
        messages: Vec<ChatMessage>,
        has_more: bool,
    },
    NewMessage {
        message: ChatMessage,
    },
    MessageUpdated {
        message: ChatMessage,
    },
    MessageDeleted {
        channel_id: i64,
        message_id: i64,
    },
    Pins {
        channel_id: i64,
        messages: Vec<ChatMessage>,
    },
    SearchResults {
        query: String,
        messages: Vec<ChatMessage>,
    },
    Typing {
        channel_id: i64,
        user_id: UserId,
    },

    ServerUpdated {
        server: ServerInfo,
    },
    ServerRemoved {
        server_id: i64,
    },
    InviteCreated {
        server_id: i64,
        code: String,
    },
    DmOpened {
        dm: DmInfo,
        focus: bool,
    },

    UserUpdated {
        user: UserInfo,
    },
    Presence {
        user_id: UserId,
        status: Status,
    },
    VoiceStates {
        voice: Vec<(i64, Vec<VoiceMember>)>,
    },

    Info {
        message: String,
    },
    Error {
        message: String,
    },
}
