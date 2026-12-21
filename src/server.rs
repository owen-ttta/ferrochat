//! Realtime chat server: WebSocket (axum) + SQLite persistence.

use crate::protocol::*;
use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        State,
    },
    response::IntoResponse,
    routing::get,
    Router,
};
use futures_util::{SinkExt, StreamExt};
use rusqlite::{params, Connection, OptionalExtension};
use std::{
    collections::HashMap,
    net::SocketAddr,
    path::Path,
    sync::{Arc, Mutex},
};
use tokio::sync::{broadcast, mpsc};

const HISTORY_LIMIT: i64 = 200;
const MAX_MESSAGE_LEN: usize = 4000;

pub struct AppState {
    db: Mutex<Connection>,
    tx: broadcast::Sender<ServerMsg>,
    online: Mutex<HashMap<String, usize>>,
}

impl AppState {
    fn online_list(&self) -> Vec<String> {
        let mut v: Vec<String> = self.online.lock().unwrap().keys().cloned().collect();
        v.sort_by_key(|s| s.to_lowercase());
        v
    }
}

pub fn open_db(path: &Path) -> anyhow::Result<Connection> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let conn = Connection::open(path)?;
    conn.execute_batch(
        "PRAGMA journal_mode=WAL;
         PRAGMA foreign_keys=ON;
         CREATE TABLE IF NOT EXISTS servers (
             id INTEGER PRIMARY KEY AUTOINCREMENT,
             name TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS channels (
             id INTEGER PRIMARY KEY AUTOINCREMENT,
             server_id INTEGER NOT NULL REFERENCES servers(id) ON DELETE CASCADE,
             name TEXT NOT NULL,
             topic TEXT NOT NULL DEFAULT ''
         );
         CREATE TABLE IF NOT EXISTS messages (
             id INTEGER PRIMARY KEY AUTOINCREMENT,
             channel_id INTEGER NOT NULL REFERENCES channels(id) ON DELETE CASCADE,
             author TEXT NOT NULL,
             content TEXT NOT NULL,
             ts INTEGER NOT NULL,
             edited INTEGER NOT NULL DEFAULT 0
         );
         CREATE INDEX IF NOT EXISTS idx_messages_channel ON messages(channel_id, id);",
    )?;
    let count: i64 = conn.query_row("SELECT COUNT(*) FROM servers", [], |r| r.get(0))?;
    if count == 0 {
        conn.execute("INSERT INTO servers (name) VALUES ('Home')", [])?;
        let sid = conn.last_insert_rowid();
        for (name, topic) in [
            ("general", "คุยทั่วไป / General chat"),
            ("random", "อะไรก็ได้"),
            ("dev", "Rust & programming"),
        ] {
            conn.execute(
                "INSERT INTO channels (server_id, name, topic) VALUES (?1, ?2, ?3)",
                params![sid, name, topic],
            )?;
        }
    }
    Ok(conn)
}

fn load_servers(conn: &Connection) -> rusqlite::Result<Vec<ServerInfo>> {
    let mut stmt = conn.prepare("SELECT id, name FROM servers ORDER BY id")?;
    let mut servers: Vec<ServerInfo> = stmt
        .query_map([], |r| {
            Ok(ServerInfo { id: r.get(0)?, name: r.get(1)?, channels: vec![] })
        })?
        .collect::<Result<_, _>>()?;
    let mut stmt = conn.prepare("SELECT id, server_id, name, topic FROM channels ORDER BY id")?;
    let channels = stmt.query_map([], |r| {
        Ok(ChannelInfo { id: r.get(0)?, server_id: r.get(1)?, name: r.get(2)?, topic: r.get(3)? })
    })?;
    for ch in channels {
        let ch = ch?;
        if let Some(s) = servers.iter_mut().find(|s| s.id == ch.server_id) {
            s.channels.push(ch);
        }
    }
    Ok(servers)
}

fn row_to_msg(r: &rusqlite::Row) -> rusqlite::Result<ChatMessage> {
    Ok(ChatMessage {
        id: r.get(0)?,
        channel_id: r.get(1)?,
        author: r.get(2)?,
        content: r.get(3)?,
        timestamp: r.get(4)?,
        edited: r.get::<_, i64>(5)? != 0,
    })
}

fn load_history(conn: &Connection, channel_id: i64) -> rusqlite::Result<Vec<ChatMessage>> {
    let mut stmt = conn.prepare(
        "SELECT id, channel_id, author, content, ts, edited FROM messages
         WHERE channel_id = ?1 ORDER BY id DESC LIMIT ?2",
    )?;
    let mut msgs: Vec<ChatMessage> =
        stmt.query_map(params![channel_id, HISTORY_LIMIT], row_to_msg)?.collect::<Result<_, _>>()?;
    msgs.reverse();
    Ok(msgs)
}

fn get_message(conn: &Connection, id: i64) -> rusqlite::Result<Option<ChatMessage>> {
    conn.query_row(
        "SELECT id, channel_id, author, content, ts, edited FROM messages WHERE id = ?1",
        params![id],
        row_to_msg,
    )
    .optional()
}

fn clean_name(s: &str) -> String {
    s.trim()
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("-")
        .chars()
        .take(32)
        .collect()
}

pub fn router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/", get(|| async { "FerroChat server is running" }))
        .route("/ws", get(ws_handler))
        .with_state(state)
}

/// Run the server forever on the given address.
pub async fn run(addr: SocketAddr, db_path: &Path) -> anyhow::Result<()> {
    let conn = open_db(db_path)?;
    let (tx, _) = broadcast::channel(1024);
    let state = Arc::new(AppState { db: Mutex::new(conn), tx, online: Mutex::new(HashMap::new()) });
    let listener = tokio::net::TcpListener::bind(addr).await?;
    eprintln!("FerroChat server listening on ws://{addr}/ws (db: {})", db_path.display());
    axum::serve(listener, router(state)).await?;
    Ok(())
}

pub fn default_db_path() -> std::path::PathBuf {
    dirs::data_dir()
        .unwrap_or_else(|| std::path::PathBuf::from("."))
        .join("FerroChat")
        .join("ferrochat.db")
}

async fn ws_handler(ws: WebSocketUpgrade, State(state): State<Arc<AppState>>) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_socket(socket, state))
}

async fn handle_socket(socket: WebSocket, state: Arc<AppState>) {
    let (mut sink, mut stream) = socket.split();

    // 1. Wait for Hello
    let username = loop {
        match stream.next().await {
            Some(Ok(Message::Text(t))) => match serde_json::from_str::<ClientMsg>(&t) {
                Ok(ClientMsg::Hello { username }) => {
                    let u: String = username.trim().chars().take(32).collect();
                    if u.is_empty() {
                        let _ = sink
                            .send(Message::Text(to_json(&ServerMsg::Error {
                                message: "Username cannot be empty".into(),
                            })))
                            .await;
                        return;
                    }
                    break u;
                }
                _ => continue,
            },
            Some(Ok(_)) => continue,
            _ => return,
        }
    };

    // 2. Register presence & send welcome
    *state.online.lock().unwrap().entry(username.clone()).or_insert(0) += 1;
    let servers = load_servers(&state.db.lock().unwrap()).unwrap_or_default();
    let welcome = ServerMsg::Welcome { username: username.clone(), servers, online: state.online_list() };
    if sink.send(Message::Text(to_json(&welcome))).await.is_err() {
        leave(&state, &username);
        return;
    }
    let _ = state.tx.send(ServerMsg::Presence { online: state.online_list() });

    // 3. Writer task: merges broadcast + direct replies
    let (direct_tx, mut direct_rx) = mpsc::unbounded_channel::<ServerMsg>();
    let mut bcast_rx = state.tx.subscribe();
    let me = username.clone();
    let writer = tokio::spawn(async move {
        loop {
            let msg = tokio::select! {
                m = direct_rx.recv() => match m { Some(m) => m, None => break },
                m = bcast_rx.recv() => match m {
                    Ok(ServerMsg::Typing { username, .. }) if username == me => continue,
                    Ok(m) => m,
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(_) => break,
                },
            };
            if sink.send(Message::Text(to_json(&msg))).await.is_err() {
                break;
            }
        }
    });

    // 4. Reader loop
    while let Some(Ok(msg)) = stream.next().await {
        let Message::Text(text) = msg else {
            if matches!(msg, Message::Close(_)) {
                break;
            }
            continue;
        };
        let Ok(cmsg) = serde_json::from_str::<ClientMsg>(&text) else {
            let _ = direct_tx.send(ServerMsg::Error { message: "Bad request".into() });
            continue;
        };
        if let Err(e) = handle_client_msg(&state, &username, cmsg, &direct_tx) {
            let _ = direct_tx.send(ServerMsg::Error { message: e.to_string() });
        }
    }

    writer.abort();
    leave(&state, &username);
}

fn leave(state: &AppState, username: &str) {
    {
        let mut online = state.online.lock().unwrap();
        if let Some(c) = online.get_mut(username) {
            *c -= 1;
            if *c == 0 {
                online.remove(username);
            }
        }
    }
    let _ = state.tx.send(ServerMsg::Presence { online: state.online_list() });
}

fn handle_client_msg(
    state: &AppState,
    username: &str,
    msg: ClientMsg,
    direct: &mpsc::UnboundedSender<ServerMsg>,
) -> anyhow::Result<()> {
    match msg {
        ClientMsg::Hello { .. } => {}
        ClientMsg::FetchHistory { channel_id } => {
            let messages = load_history(&state.db.lock().unwrap(), channel_id)?;
            let _ = direct.send(ServerMsg::History { channel_id, messages });
        }
        ClientMsg::SendMessage { channel_id, content } => {
            let content = content.trim().to_string();
            if content.is_empty() {
                return Ok(());
            }
            if content.chars().count() > MAX_MESSAGE_LEN {
                anyhow::bail!("Message too long (max {MAX_MESSAGE_LEN} characters)");
            }
            let ts = chrono::Utc::now().timestamp();
            let message = {
                let db = state.db.lock().unwrap();
                db.execute(
                    "INSERT INTO messages (channel_id, author, content, ts) VALUES (?1, ?2, ?3, ?4)",
                    params![channel_id, username, content, ts],
                )?;
                ChatMessage {
                    id: db.last_insert_rowid(),
                    channel_id,
                    author: username.to_string(),
                    content,
                    timestamp: ts,
                    edited: false,
                }
            };
            let _ = state.tx.send(ServerMsg::NewMessage { message });
        }
        ClientMsg::EditMessage { message_id, content } => {
            let content = content.trim().to_string();
            if content.is_empty() {
                return Ok(());
            }
            let db = state.db.lock().unwrap();
            let Some(m) = get_message(&db, message_id)? else { anyhow::bail!("Message not found") };
            if m.author != username {
                anyhow::bail!("You can only edit your own messages");
            }
            db.execute(
                "UPDATE messages SET content = ?1, edited = 1 WHERE id = ?2",
                params![content, message_id],
            )?;
            if let Some(m) = get_message(&db, message_id)? {
                let _ = state.tx.send(ServerMsg::MessageEdited { message: m });
            }
        }
        ClientMsg::DeleteMessage { message_id } => {
            let db = state.db.lock().unwrap();
            let Some(m) = get_message(&db, message_id)? else { return Ok(()) };
            if m.author != username {
                anyhow::bail!("You can only delete your own messages");
            }
            db.execute("DELETE FROM messages WHERE id = ?1", params![message_id])?;
            let _ = state.tx.send(ServerMsg::MessageDeleted { channel_id: m.channel_id, message_id });
        }
        ClientMsg::CreateServer { name } => {
            let name: String = name.trim().chars().take(40).collect();
            if name.is_empty() {
                anyhow::bail!("Server name cannot be empty");
            }
            let server = {
                let db = state.db.lock().unwrap();
                db.execute("INSERT INTO servers (name) VALUES (?1)", params![name])?;
                let sid = db.last_insert_rowid();
                db.execute(
                    "INSERT INTO channels (server_id, name, topic) VALUES (?1, 'general', '')",
                    params![sid],
                )?;
                let cid = db.last_insert_rowid();
                ServerInfo {
                    id: sid,
                    name,
                    channels: vec![ChannelInfo {
                        id: cid,
                        server_id: sid,
                        name: "general".into(),
                        topic: String::new(),
                    }],
                }
            };
            let _ = state.tx.send(ServerMsg::ServerCreated { server });
        }
        ClientMsg::CreateChannel { server_id, name, topic } => {
            let name = clean_name(&name);
            if name.is_empty() {
                anyhow::bail!("Channel name cannot be empty");
            }
            let channel = {
                let db = state.db.lock().unwrap();
                let exists: bool = db
                    .query_row("SELECT 1 FROM servers WHERE id = ?1", params![server_id], |_| Ok(()))
                    .optional()?
                    .is_some();
                if !exists {
                    anyhow::bail!("Server not found");
                }
                let topic: String = topic.trim().chars().take(200).collect();
                db.execute(
                    "INSERT INTO channels (server_id, name, topic) VALUES (?1, ?2, ?3)",
                    params![server_id, name, topic],
                )?;
                ChannelInfo { id: db.last_insert_rowid(), server_id, name, topic }
            };
            let _ = state.tx.send(ServerMsg::ChannelCreated { channel });
        }
        ClientMsg::Typing { channel_id } => {
            let _ = state.tx.send(ServerMsg::Typing { channel_id, username: username.to_string() });
        }
    }
    Ok(())
}

fn to_json(m: &ServerMsg) -> String {
    serde_json::to_string(m).unwrap_or_default()
}
