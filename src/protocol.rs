use serde::{Deserialize, Serialize};

pub const DEFAULT_PORT: u16 = 7878;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ChannelInfo {
    pub id: i64,
    pub server_id: i64,
    pub name: String,
    pub topic: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ServerInfo {
    pub id: i64,
    pub name: String,
    pub channels: Vec<ChannelInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ChatMessage {
    pub id: i64,
    pub channel_id: i64,
    pub author: String,
    pub content: String,
    /// Unix timestamp (seconds, UTC)
    pub timestamp: i64,
    pub edited: bool,
}

/// Messages sent from client -> server
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum ClientMsg {
    Hello { username: String },
    SendMessage { channel_id: i64, content: String },
    EditMessage { message_id: i64, content: String },
    DeleteMessage { message_id: i64 },
    FetchHistory { channel_id: i64 },
    CreateServer { name: String },
    CreateChannel { server_id: i64, name: String, topic: String },
    Typing { channel_id: i64 },
}

/// Messages sent from server -> client
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum ServerMsg {
    Welcome { username: String, servers: Vec<ServerInfo>, online: Vec<String> },
    History { channel_id: i64, messages: Vec<ChatMessage> },
    NewMessage { message: ChatMessage },
    MessageEdited { message: ChatMessage },
    MessageDeleted { channel_id: i64, message_id: i64 },
    ServerCreated { server: ServerInfo },
    ChannelCreated { channel: ChannelInfo },
    Presence { online: Vec<String> },
    Typing { channel_id: i64, username: String },
    Error { message: String },
}
