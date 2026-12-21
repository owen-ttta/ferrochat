//! Realtime chat server: WebSocket (axum) + SQLite persistence + voice relay.

use crate::db::{self, Access, Db};
use crate::protocol::*;
use anyhow::{bail, Context as _};
use axum::{
    body::Body,
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        Path as AxPath, State,
    },
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
    Router,
};
use base64::Engine as _;
use futures_util::{SinkExt, StreamExt};
use rusqlite::params;
use std::{
    collections::HashMap,
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
};
use tokio::sync::mpsc;

const MAX_MESSAGE_LEN: usize = 4000;

enum Out {
    Json(String),
    Bin(Vec<u8>),
    Close,
}

struct Conn {
    user_id: UserId,
    tx: mpsc::UnboundedSender<Out>,
}

#[derive(Clone)]
struct VoiceSlot {
    channel_id: i64,
    conn_id: u64,
    muted: bool,
    deafened: bool,
}

pub struct AppState {
    db: Mutex<Db>,
    files_dir: PathBuf,
    conns: Mutex<HashMap<u64, Conn>>,
    next_conn: AtomicU64,
    voice: Mutex<HashMap<UserId, VoiceSlot>>,
}

type St = Arc<AppState>;

// ---------------------------------------------------------------- startup

pub fn default_data_dir() -> PathBuf {
    dirs::data_dir().unwrap_or_else(|| PathBuf::from(".")).join("FerroChat")
}

pub fn router(state: St) -> Router {
    Router::new()
        .route("/", get(|| async { "FerroChat server is running" }))
        .route("/ws", get(ws_handler))
        .route("/files/:key/:name", get(file_handler))
        .with_state(state)
}

/// Run the server forever. `data_dir` holds the database and uploaded files.
pub async fn run(addr: SocketAddr, data_dir: &Path) -> anyhow::Result<()> {
    let conn = db::open(&data_dir.join("ferrochat-v2.db"))?;
    let files_dir = data_dir.join("files");
    std::fs::create_dir_all(&files_dir)?;
    let state = Arc::new(AppState {
        db: Mutex::new(conn),
        files_dir,
        conns: Mutex::new(HashMap::new()),
        next_conn: AtomicU64::new(1),
        voice: Mutex::new(HashMap::new()),
    });
    let listener = tokio::net::TcpListener::bind(addr).await?;
    eprintln!("FerroChat server listening on ws://{addr}/ws (data: {})", data_dir.display());
    axum::serve(listener, router(state)).await?;
    Ok(())
}

async fn file_handler(State(st): State<St>, AxPath((key, _name)): AxPath<(String, String)>) -> Response {
    if key.is_empty() || !key.chars().all(|c| c.is_ascii_hexdigit()) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let mime: Option<String> =
        st.db.lock().unwrap().query_row("SELECT mime FROM attachments WHERE key = ?1", [&key], |r| r.get(0)).ok();
    let Some(mime) = mime else { return StatusCode::NOT_FOUND.into_response() };
    match tokio::fs::read(st.files_dir.join(&key)).await {
        Ok(bytes) => Response::builder()
            .header(header::CONTENT_TYPE, mime)
            .header(header::CACHE_CONTROL, "public, max-age=31536000, immutable")
            .body(Body::from(bytes))
            .unwrap(),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

pub fn mime_for(filename: &str) -> &'static str {
    let ext = filename.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "txt" | "md" | "rs" | "log" | "csv" => "text/plain; charset=utf-8",
        "pdf" => "application/pdf",
        "zip" => "application/zip",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "mp4" => "video/mp4",
        "mov" => "video/quicktime",
        "json" => "application/json",
        _ => "application/octet-stream",
    }
}

// ---------------------------------------------------------------- fan-out helpers

impl AppState {
    fn send_conn(&self, conn_id: u64, msg: &ServerMsg) {
        if let Some(c) = self.conns.lock().unwrap().get(&conn_id) {
            let _ = c.tx.send(Out::Json(json(msg)));
        }
    }

    fn send_users(&self, users: &[UserId], msg: &ServerMsg) {
        let s = json(msg);
        for c in self.conns.lock().unwrap().values() {
            if users.contains(&c.user_id) {
                let _ = c.tx.send(Out::Json(s.clone()));
            }
        }
    }

    fn send_all(&self, msg: &ServerMsg) {
        let s = json(msg);
        for c in self.conns.lock().unwrap().values() {
            let _ = c.tx.send(Out::Json(s.clone()));
        }
    }

    fn is_connected(&self, user: UserId) -> bool {
        self.conns.lock().unwrap().values().any(|c| c.user_id == user)
    }

    fn effective_status(&self, db: &Db, user: UserId) -> Status {
        if !self.is_connected(user) {
            return Status::Offline;
        }
        match db::user_status(db, user).unwrap_or_default() {
            Status::Invisible => Status::Offline,
            s => s,
        }
    }

    fn broadcast_presence(&self, user: UserId) {
        let status = self.effective_status(&self.db.lock().unwrap(), user);
        self.send_all(&ServerMsg::Presence { user_id: user, status });
    }

    fn voice_map(&self) -> Vec<(i64, Vec<VoiceMember>)> {
        let mut m: HashMap<i64, Vec<VoiceMember>> = HashMap::new();
        for (uid, s) in self.voice.lock().unwrap().iter() {
            m.entry(s.channel_id).or_default().push(VoiceMember {
                user_id: *uid,
                muted: s.muted,
                deafened: s.deafened,
            });
        }
        let mut out: Vec<(i64, Vec<VoiceMember>)> = m.into_iter().collect();
        for (_, v) in out.iter_mut() {
            v.sort_by_key(|x| x.user_id);
        }
        out.sort_by_key(|(c, _)| *c);
        out
    }

    fn broadcast_voice(&self) {
        self.send_all(&ServerMsg::VoiceStates { voice: self.voice_map() });
    }

    /// Send an updated server snapshot to all its members.
    fn push_server(&self, server_id: i64) -> anyhow::Result<()> {
        let (server, members) = {
            let db = self.db.lock().unwrap();
            (db::server(&db, server_id)?, db::server_member_ids(&db, server_id)?)
        };
        if let Some(server) = server {
            self.send_users(&members, &ServerMsg::ServerUpdated { server });
        }
        Ok(())
    }

    /// Users that may see a channel's events.
    fn channel_audience(&self, db: &Db, channel_id: i64) -> anyhow::Result<Vec<UserId>> {
        Ok(match db::channel_access(db, channel_id)? {
            Some((_, Access::Server(sid))) => db::server_member_ids(db, sid)?,
            Some((_, Access::Dm(users))) => users,
            None => vec![],
        })
    }

    fn drop_voice_in_server(&self, db: &Db, server_id: i64, only_user: Option<UserId>) {
        let mut changed = false;
        self.voice.lock().unwrap().retain(|uid, slot| {
            let in_server =
                db::channel(db, slot.channel_id).ok().flatten().and_then(|c| c.server_id) == Some(server_id);
            let hit = in_server && only_user.is_none_or(|u| u == *uid);
            changed |= hit;
            !hit
        });
        if changed {
            self.broadcast_voice();
        }
    }
}

fn json(m: &ServerMsg) -> String {
    serde_json::to_string(m).unwrap_or_default()
}

/// Check the user can read/write a channel; returns channel + its server role (None for DMs).
fn check_access(db: &Db, user: UserId, channel_id: i64) -> anyhow::Result<(ChannelInfo, Option<Role>)> {
    let Some((ch, access)) = db::channel_access(db, channel_id)? else { bail!("Channel not found") };
    match access {
        Access::Server(sid) => match db::role(db, sid, user)? {
            Some(r) => Ok((ch, Some(r))),
            None => bail!("You are not a member of this server"),
        },
        Access::Dm(users) if users.contains(&user) => Ok((ch, None)),
        Access::Dm(_) => bail!("No access"),
    }
}

fn require_role(db: &Db, server_id: i64, user: UserId, min: Role) -> anyhow::Result<Role> {
    match db::role(db, server_id, user)? {
        Some(r) if r >= min => Ok(r),
        Some(_) => bail!("You need the {} role to do that", min.label()),
        None => bail!("You are not a member of this server"),
    }
}

fn hash_password(pw: &str) -> anyhow::Result<String> {
    use argon2::password_hash::{rand_core::OsRng, PasswordHasher, SaltString};
    let salt = SaltString::generate(&mut OsRng);
    Ok(argon2::Argon2::default().hash_password(pw.as_bytes(), &salt).map_err(|e| anyhow::anyhow!("{e}"))?.to_string())
}

fn verify_password(pw: &str, hash: &str) -> bool {
    use argon2::password_hash::{PasswordHash, PasswordVerifier};
    PasswordHash::new(hash).is_ok_and(|h| argon2::Argon2::default().verify_password(pw.as_bytes(), &h).is_ok())
}

fn new_token() -> String {
    format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple())
}

fn generate_otp() -> String {
    use argon2::password_hash::rand_core::{OsRng, RngCore};
    format!("{:06}", OsRng.next_u32() % 1_000_000)
}

fn valid_username(u: &str) -> Result<(), &'static str> {
    let n = u.chars().count();
    if !(2..=32).contains(&n) {
        return Err("Username must be 2–32 characters");
    }
    if u.chars().any(|c| c.is_whitespace() || c == '@' || c == '#' || c.is_control()) {
        return Err("Username cannot contain spaces, @ or #");
    }
    Ok(())
}

fn valid_email(e: &str) -> Result<(), &'static str> {
    let n = e.chars().count();
    if n == 0 || n > 120 || e.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("Invalid email address");
    }
    let Some((local, domain)) = e.split_once('@') else {
        return Err("Invalid email address");
    };
    if local.is_empty()
        || domain.is_empty()
        || domain.contains('@')
        || !domain.contains('.')
        || domain.starts_with('.')
        || domain.ends_with('.')
    {
        return Err("Invalid email address");
    }
    Ok(())
}

// ---------------------------------------------------------------- websocket

async fn ws_handler(ws: WebSocketUpgrade, State(state): State<St>) -> impl IntoResponse {
    ws.max_message_size(MAX_ATTACHMENT_BYTES * 2).on_upgrade(move |socket| handle_socket(socket, state))
}

async fn request_password_reset(state: &St, identifier: String) -> Result<String, String> {
    let identifier = identifier.trim().to_string();
    if identifier.is_empty() {
        return Err("Please enter your username or email".into());
    }
    let st = state.clone();
    let prep =
        tokio::task::spawn_blocking(move || -> anyhow::Result<Result<(UserId, String, String, String), String>> {
            let db = st.db.lock().unwrap();
            let Some((uid, username, email)) = db::user_by_identifier(&db, &identifier)? else {
                return Ok(Err("Account not found".into()));
            };
            if email.is_empty() {
                return Ok(Err("No email is linked to this account".into()));
            }
            let now = db::now();
            if let Some((_, _, _, last_sent_at)) = db::get_password_reset(&db, uid)? {
                if last_sent_at + 60 > now {
                    return Ok(Err("Please wait 60 seconds before requesting a new code".into()));
                }
            }
            let code = generate_otp();
            let code_hash = hash_password(&code)?;
            db::upsert_password_reset(&db, uid, &code_hash, now + 600, now)?;
            Ok(Ok((uid, username, email, code)))
        })
        .await;

    let (uid, username, email, code) = match prep {
        Ok(Ok(Ok(v))) => v,
        Ok(Ok(Err(msg))) => return Err(msg),
        Ok(Err(e)) => return Err(format!("Server error: {e}")),
        Err(e) => return Err(format!("Server error: {e}")),
    };

    if let Err(e) = crate::mail::send_reset_otp(&email, &username, &code).await {
        let _ = db::delete_password_reset(&state.db.lock().unwrap(), uid);
        return Err(e);
    }
    Ok("OTP sent to your email".into())
}

async fn reset_password(state: &St, identifier: String, code: String, new_password: String) -> Result<String, String> {
    let identifier = identifier.trim().to_string();
    let code = code.trim().to_string();
    if identifier.is_empty() || code.is_empty() {
        return Err("Please enter your username/email and OTP code".into());
    }
    if new_password.chars().count() < 6 {
        return Err("New password must be at least 6 characters".into());
    }
    let st = state.clone();
    let res = tokio::task::spawn_blocking(move || -> anyhow::Result<Result<String, String>> {
        let db = st.db.lock().unwrap();
        let Some((uid, _, _)) = db::user_by_identifier(&db, &identifier)? else {
            return Ok(Err("Account not found".into()));
        };
        let Some((code_hash, expires_at, attempts, _)) = db::get_password_reset(&db, uid)? else {
            return Ok(Err("No active reset code, please request a new code".into()));
        };
        let now = db::now();
        if expires_at < now {
            db::delete_password_reset(&db, uid)?;
            return Ok(Err("Reset code has expired".into()));
        }
        if attempts >= 5 {
            db::delete_password_reset(&db, uid)?;
            return Ok(Err("Too many wrong attempts, please request a new code".into()));
        }
        if !verify_password(&code, &code_hash) {
            db::inc_password_reset_attempts(&db, uid)?;
            return Ok(Err("Invalid reset code".into()));
        }
        let new_hash = hash_password(&new_password)?;
        db.execute("UPDATE users SET password_hash = ?1 WHERE id = ?2", params![new_hash, uid])?;
        db::delete_password_reset(&db, uid)?;
        db.execute("DELETE FROM sessions WHERE user_id = ?1", [uid])?;
        Ok(Ok("Password has been reset".into()))
    })
    .await;
    match res {
        Ok(Ok(r)) => r,
        Ok(Err(e)) => Err(format!("Server error: {e}")),
        Err(e) => Err(format!("Server error: {e}")),
    }
}

async fn authenticate(state: &St, msg: ClientMsg) -> Result<(UserId, String), String> {
    let st = state.clone();
    let res = tokio::task::spawn_blocking(move || -> anyhow::Result<Result<(UserId, String), String>> {
        match msg {
            ClientMsg::Register { username, password, email } => {
                let username = username.trim().to_string();
                let email = email.trim().to_lowercase();
                if let Err(e) = valid_username(&username) {
                    return Ok(Err(e.into()));
                }
                if !email.is_empty() {
                    if let Err(e) = valid_email(&email) {
                        return Ok(Err(e.into()));
                    }
                }
                if password.chars().count() < 6 {
                    return Ok(Err("Password must be at least 6 characters".into()));
                }
                let hash = hash_password(&password)?;
                let db = st.db.lock().unwrap();
                if db::user_by_name(&db, &username)?.is_some() {
                    return Ok(Err("That username is taken".into()));
                }
                if !email.is_empty() && db::user_by_email(&db, &email)?.is_some() {
                    return Ok(Err("That email is already in use".into()));
                }
                let color = {
                    let h = username.bytes().fold(5381u32, |h, b| h.wrapping_mul(33) ^ b as u32);
                    [0x5865F2, 0xEB459E, 0x3BA55D, 0xFAA61A, 0xED4245, 0x1ABC9C, 0x9B59B6, 0xE67E22][(h % 8) as usize]
                };
                db.execute(
                    "INSERT INTO users (username, email, password_hash, display_name, color, created_at) VALUES (?1, ?2, ?3, ?1, ?4, ?5)",
                    params![username, email, hash, color, db::now()],
                )?;
                let uid = db.last_insert_rowid();
                // Everyone lands in the first ("Home") server; the very first user creates & owns it.
                let home: Option<i64> = db.query_row("SELECT MIN(id) FROM servers", [], |r| r.get(0))?;
                match home {
                    Some(sid) => db::add_member(&db, sid, uid, Role::Member)?,
                    None => {
                        let sid = db::create_server(&db, "Home", uid)?;
                        db.execute(
                            "INSERT INTO channels (server_id, name, topic, kind) VALUES (?1, 'random', 'อะไรก็ได้', 'Text')",
                            [sid],
                        )?;
                    }
                }
                let token = new_token();
                db.execute("INSERT INTO sessions (token, user_id, created_at) VALUES (?1, ?2, ?3)", params![token, uid, db::now()])?;
                Ok(Ok((uid, token)))
            }
            ClientMsg::Login { username, password } => {
                let found = db::user_by_name(&st.db.lock().unwrap(), username.trim())?;
                let Some((uid, hash)) = found else { return Ok(Err("Wrong username or password".into())) };
                if !verify_password(&password, &hash) {
                    return Ok(Err("Wrong username or password".into()));
                }
                let token = new_token();
                st.db.lock().unwrap().execute(
                    "INSERT INTO sessions (token, user_id, created_at) VALUES (?1, ?2, ?3)",
                    params![token, uid, db::now()],
                )?;
                Ok(Ok((uid, token)))
            }
            ClientMsg::Resume { token } => {
                let uid: Option<i64> = st
                    .db
                    .lock()
                    .unwrap()
                    .query_row("SELECT user_id FROM sessions WHERE token = ?1", [&token], |r| r.get(0))
                    .ok();
                Ok(uid.map(|u| (u, token)).ok_or_else(|| "Session expired, please log in again".to_string()))
            }
            _ => Ok(Err("Not logged in".into())),
        }
    })
    .await;
    match res {
        Ok(Ok(r)) => r,
        Ok(Err(e)) => Err(format!("Server error: {e}")),
        Err(e) => Err(format!("Server error: {e}")),
    }
}

async fn handle_socket(socket: WebSocket, state: St) {
    let (mut sink, mut stream) = socket.split();

    // ---- 1. authenticate (also handles pre-auth password reset requests)
    let (user_id, token) = loop {
        let Some(Ok(msg)) = stream.next().await else { return };
        let Message::Text(t) = msg else { continue };
        let Ok(cm) = serde_json::from_str::<ClientMsg>(&t) else { continue };
        match cm {
            ClientMsg::RequestPasswordReset { identifier } => {
                let reply = match request_password_reset(&state, identifier).await {
                    Ok(message) => ServerMsg::PasswordResetSent { message },
                    Err(message) => ServerMsg::AuthError { message },
                };
                if sink.send(Message::Text(json(&reply))).await.is_err() {
                    return;
                }
            }
            ClientMsg::ResetPassword { identifier, code, new_password } => {
                let reply = match reset_password(&state, identifier, code, new_password).await {
                    Ok(message) => ServerMsg::PasswordResetOk { message },
                    Err(message) => ServerMsg::AuthError { message },
                };
                if sink.send(Message::Text(json(&reply))).await.is_err() {
                    return;
                }
            }
            other => match authenticate(&state, other).await {
                Ok(ok) => break ok,
                Err(message) => {
                    if sink.send(Message::Text(json(&ServerMsg::AuthError { message }))).await.is_err() {
                        return;
                    }
                }
            },
        }
    };

    // ---- 2. register connection
    let conn_id = state.next_conn.fetch_add(1, Ordering::Relaxed);
    let (tx, mut rx) = mpsc::unbounded_channel::<Out>();
    let was_online = state.is_connected(user_id);
    state.conns.lock().unwrap().insert(conn_id, Conn { user_id, tx: tx.clone() });

    let writer = tokio::spawn(async move {
        while let Some(out) = rx.recv().await {
            let r = match out {
                Out::Json(s) => sink.send(Message::Text(s)).await,
                Out::Bin(b) => sink.send(Message::Binary(b)).await,
                Out::Close => break,
            };
            if r.is_err() {
                break;
            }
        }
        let _ = sink.close().await;
    });

    // ---- 3. initial state
    let ready = (|| -> anyhow::Result<(ServerMsg, ServerMsg)> {
        let db = state.db.lock().unwrap();
        let me = db::user(&db, user_id)?.context("user vanished")?;
        let servers = db::user_server_ids(&db, user_id)?
            .into_iter()
            .filter_map(|sid| db::server(&db, sid).ok().flatten())
            .collect();
        let users = db::all_users(&db)?;
        let mut presence = vec![];
        for u in &users {
            let s = if u.id == user_id { db::user_status(&db, u.id)? } else { state.effective_status(&db, u.id) };
            if s != Status::Offline {
                presence.push((u.id, s));
            }
        }
        let email = db::user_email(&db, user_id)?;
        Ok((
            ServerMsg::AuthOk { token: token.clone(), me, email },
            ServerMsg::Ready { servers, dms: db::user_dms(&db, user_id)?, users, presence, voice: state.voice_map() },
        ))
    })();
    match ready {
        Ok((a, b)) => {
            state.send_conn(conn_id, &a);
            state.send_conn(conn_id, &b);
        }
        Err(e) => {
            state.send_conn(conn_id, &ServerMsg::Error { message: e.to_string() });
        }
    }
    if !was_online {
        state.broadcast_presence(user_id);
    }

    // ---- 4. main loop
    while let Some(Ok(msg)) = stream.next().await {
        match msg {
            Message::Text(text) => {
                let Ok(cm) = serde_json::from_str::<ClientMsg>(&text) else {
                    state.send_conn(conn_id, &ServerMsg::Error { message: "Bad request".into() });
                    continue;
                };
                let st = state.clone();
                // DB + hashing work is blocking; keep it off the async workers.
                let res = tokio::task::spawn_blocking(move || handle_msg(&st, user_id, conn_id, cm)).await;
                match res {
                    Ok(Err(e)) => state.send_conn(conn_id, &ServerMsg::Error { message: e.to_string() }),
                    Err(e) => state.send_conn(conn_id, &ServerMsg::Error { message: e.to_string() }),
                    Ok(Ok(())) => {}
                }
            }
            Message::Binary(pcm) => relay_voice(&state, user_id, conn_id, &pcm),
            Message::Close(_) => break,
            _ => {}
        }
    }

    // ---- 5. cleanup
    let _ = tx.send(Out::Close);
    writer.abort();
    state.conns.lock().unwrap().remove(&conn_id);
    let left_voice = {
        let mut v = state.voice.lock().unwrap();
        if v.get(&user_id).is_some_and(|s| s.conn_id == conn_id) {
            v.remove(&user_id);
            true
        } else {
            false
        }
    };
    if left_voice {
        state.broadcast_voice();
    }
    if !state.is_connected(user_id) {
        state.broadcast_presence(user_id);
    }
}

fn relay_voice(state: &AppState, user_id: UserId, conn_id: u64, pcm: &[u8]) {
    if pcm.len() > VOICE_FRAME * 2 * 8 {
        return;
    }
    let voice = state.voice.lock().unwrap();
    let Some(me) = voice.get(&user_id) else { return };
    if me.conn_id != conn_id || me.muted || me.deafened {
        return;
    }
    let mut frame = Vec::with_capacity(8 + pcm.len());
    frame.extend_from_slice(&user_id.to_le_bytes());
    frame.extend_from_slice(pcm);
    let conns = state.conns.lock().unwrap();
    for (uid, slot) in voice.iter() {
        if *uid != user_id && slot.channel_id == me.channel_id && !slot.deafened {
            if let Some(c) = conns.get(&slot.conn_id) {
                let _ = c.tx.send(Out::Bin(frame.clone()));
            }
        }
    }
}

// ---------------------------------------------------------------- request handling

fn handle_msg(st: &AppState, me: UserId, conn_id: u64, msg: ClientMsg) -> anyhow::Result<()> {
    match msg {
        ClientMsg::Register { .. }
        | ClientMsg::Login { .. }
        | ClientMsg::Resume { .. }
        | ClientMsg::RequestPasswordReset { .. }
        | ClientMsg::ResetPassword { .. } => {}

        // ------------------------------------------------ messages
        ClientMsg::FetchHistory { channel_id, before } => {
            let db = st.db.lock().unwrap();
            check_access(&db, me, channel_id)?;
            let (messages, has_more) = db::history(&db, channel_id, before)?;
            drop(db);
            st.send_conn(conn_id, &ServerMsg::History { channel_id, before, messages, has_more });
        }
        ClientMsg::SendMessage { channel_id, content, reply_to, attachment } => {
            let content = content.trim().to_string();
            if content.is_empty() && attachment.is_none() {
                return Ok(());
            }
            if content.chars().count() > MAX_MESSAGE_LEN {
                bail!("Message too long (max {MAX_MESSAGE_LEN} characters)");
            }
            let db = st.db.lock().unwrap();
            let (ch, _) = check_access(&db, me, channel_id)?;
            if ch.kind == ChannelKind::Voice {
                bail!("Cannot send text to a voice channel");
            }
            let reply_to = match reply_to {
                Some(r) => db::message(&db, r)?.filter(|m| m.channel_id == channel_id).map(|m| m.id),
                None => None,
            };
            let key = match attachment {
                Some(a) => {
                    let bytes = base64::engine::general_purpose::STANDARD
                        .decode(a.data.as_bytes())
                        .context("bad attachment")?;
                    if bytes.len() > MAX_ATTACHMENT_BYTES {
                        bail!("File too large (max {} MB)", MAX_ATTACHMENT_BYTES / 1024 / 1024);
                    }
                    let filename: String =
                        a.filename.chars().filter(|c| !matches!(c, '/' | '\\' | '\0')).take(100).collect();
                    let filename = if filename.is_empty() { "file".to_string() } else { filename };
                    let key = uuid::Uuid::new_v4().simple().to_string();
                    std::fs::write(st.files_dir.join(&key), &bytes)?;
                    db.execute(
                        "INSERT INTO attachments (key, filename, mime, size) VALUES (?1, ?2, ?3, ?4)",
                        params![key, filename, mime_for(&filename), bytes.len() as i64],
                    )?;
                    Some(key)
                }
                None => None,
            };
            let id = db::insert_message(&db, channel_id, me, &content, reply_to, key.as_deref())?;
            let message = db::message(&db, id)?.context("insert failed")?;
            let audience = st.channel_audience(&db, channel_id)?;
            drop(db);
            st.send_users(&audience, &ServerMsg::NewMessage { message });
        }
        ClientMsg::EditMessage { message_id, content } => {
            let content = content.trim().to_string();
            if content.chars().count() > MAX_MESSAGE_LEN {
                bail!("Message too long");
            }
            let db = st.db.lock().unwrap();
            let Some(m) = db::message(&db, message_id)? else { bail!("Message not found") };
            if m.author_id != me {
                bail!("You can only edit your own messages");
            }
            if content.is_empty() && m.attachment.is_none() {
                bail!("Message cannot be empty");
            }
            db.execute("UPDATE messages SET content = ?1, edited = 1 WHERE id = ?2", params![content, message_id])?;
            let message = db::message(&db, message_id)?.context("gone")?;
            let audience = st.channel_audience(&db, m.channel_id)?;
            drop(db);
            st.send_users(&audience, &ServerMsg::MessageUpdated { message });
        }
        ClientMsg::DeleteMessage { message_id } => {
            let db = st.db.lock().unwrap();
            let Some(m) = db::message(&db, message_id)? else { return Ok(()) };
            let (_, role) = check_access(&db, me, m.channel_id)?;
            if m.author_id != me && role.is_none_or(|r| r < Role::Admin) {
                bail!("You can only delete your own messages");
            }
            db.execute("DELETE FROM messages WHERE id = ?1", [message_id])?;
            let audience = st.channel_audience(&db, m.channel_id)?;
            drop(db);
            st.send_users(&audience, &ServerMsg::MessageDeleted { channel_id: m.channel_id, message_id });
        }
        ClientMsg::React { message_id, emoji } => {
            let emoji: String = emoji.trim().chars().take(8).collect();
            if emoji.is_empty() {
                return Ok(());
            }
            let db = st.db.lock().unwrap();
            let Some(m) = db::message(&db, message_id)? else { bail!("Message not found") };
            check_access(&db, me, m.channel_id)?;
            let removed = db.execute(
                "DELETE FROM reactions WHERE message_id = ?1 AND user_id = ?2 AND emoji = ?3",
                params![message_id, me, emoji],
            )?;
            if removed == 0 {
                db.execute(
                    "INSERT INTO reactions (message_id, user_id, emoji, created_at) VALUES (?1, ?2, ?3, ?4)",
                    params![message_id, me, emoji, db::now()],
                )?;
            }
            let message = db::message(&db, message_id)?.context("gone")?;
            let audience = st.channel_audience(&db, m.channel_id)?;
            drop(db);
            st.send_users(&audience, &ServerMsg::MessageUpdated { message });
        }
        ClientMsg::SetPinned { message_id, pinned } => {
            let db = st.db.lock().unwrap();
            let Some(m) = db::message(&db, message_id)? else { bail!("Message not found") };
            let (_, role) = check_access(&db, me, m.channel_id)?;
            if role.is_some_and(|r| r < Role::Admin) {
                bail!("Only admins can pin messages");
            }
            db.execute("UPDATE messages SET pinned = ?1 WHERE id = ?2", params![pinned as i64, message_id])?;
            let message = db::message(&db, message_id)?.context("gone")?;
            let audience = st.channel_audience(&db, m.channel_id)?;
            drop(db);
            st.send_users(&audience, &ServerMsg::MessageUpdated { message });
        }
        ClientMsg::FetchPins { channel_id } => {
            let db = st.db.lock().unwrap();
            check_access(&db, me, channel_id)?;
            let messages = db::pins(&db, channel_id)?;
            drop(db);
            st.send_conn(conn_id, &ServerMsg::Pins { channel_id, messages });
        }
        ClientMsg::Search { server_id, channel_id, query } => {
            let q = query.trim().to_string();
            if q.is_empty() {
                return Ok(());
            }
            let db = st.db.lock().unwrap();
            let channels: Vec<i64> = match (server_id, channel_id) {
                (Some(sid), _) => {
                    require_role(&db, sid, me, Role::Member)?;
                    db::server(&db, sid)?.map(|s| s.channels.into_iter().map(|c| c.id).collect()).unwrap_or_default()
                }
                (None, Some(cid)) => {
                    check_access(&db, me, cid)?;
                    vec![cid]
                }
                _ => vec![],
            };
            let messages = db::search(&db, &channels, &q)?;
            drop(db);
            st.send_conn(conn_id, &ServerMsg::SearchResults { query: q, messages });
        }
        ClientMsg::Typing { channel_id } => {
            let db = st.db.lock().unwrap();
            check_access(&db, me, channel_id)?;
            let mut audience = st.channel_audience(&db, channel_id)?;
            drop(db);
            audience.retain(|u| *u != me);
            st.send_users(&audience, &ServerMsg::Typing { channel_id, user_id: me });
        }

        // ------------------------------------------------ servers
        ClientMsg::CreateServer { name } => {
            let name: String = name.trim().chars().take(40).collect();
            if name.is_empty() {
                bail!("Server name cannot be empty");
            }
            let sid = db::create_server(&st.db.lock().unwrap(), &name, me)?;
            st.push_server(sid)?;
        }
        ClientMsg::RenameServer { server_id, name } => {
            let name: String = name.trim().chars().take(40).collect();
            if name.is_empty() {
                bail!("Server name cannot be empty");
            }
            {
                let db = st.db.lock().unwrap();
                require_role(&db, server_id, me, Role::Admin)?;
                db.execute("UPDATE servers SET name = ?1 WHERE id = ?2", params![name, server_id])?;
            }
            st.push_server(server_id)?;
        }
        ClientMsg::DeleteServer { server_id } => {
            let db = st.db.lock().unwrap();
            require_role(&db, server_id, me, Role::Owner)?;
            let members = db::server_member_ids(&db, server_id)?;
            st.drop_voice_in_server(&db, server_id, None);
            db.execute("DELETE FROM servers WHERE id = ?1", [server_id])?;
            drop(db);
            st.send_users(&members, &ServerMsg::ServerRemoved { server_id });
        }
        ClientMsg::LeaveServer { server_id } => {
            let db = st.db.lock().unwrap();
            if require_role(&db, server_id, me, Role::Member)? == Role::Owner {
                bail!("The owner can't leave — delete the server instead");
            }
            st.drop_voice_in_server(&db, server_id, Some(me));
            db.execute("DELETE FROM members WHERE server_id = ?1 AND user_id = ?2", params![server_id, me])?;
            drop(db);
            st.send_users(&[me], &ServerMsg::ServerRemoved { server_id });
            st.push_server(server_id)?;
        }
        ClientMsg::CreateInvite { server_id } => {
            let code: String = uuid::Uuid::new_v4().simple().to_string().chars().take(8).collect();
            {
                let db = st.db.lock().unwrap();
                require_role(&db, server_id, me, Role::Member)?;
                db.execute(
                    "INSERT INTO invites (code, server_id, creator_id, created_at) VALUES (?1, ?2, ?3, ?4)",
                    params![code, server_id, me, db::now()],
                )?;
            }
            st.send_conn(conn_id, &ServerMsg::InviteCreated { server_id, code });
        }
        ClientMsg::JoinInvite { code } => {
            let code = code.trim().rsplit('/').next().unwrap_or("").to_string();
            let sid = {
                let db = st.db.lock().unwrap();
                let sid: Option<i64> =
                    db.query_row("SELECT server_id FROM invites WHERE code = ?1", [&code], |r| r.get(0)).ok();
                let Some(sid) = sid else { bail!("Invite is invalid or has expired") };
                let banned: bool = db
                    .query_row("SELECT 1 FROM bans WHERE server_id = ?1 AND user_id = ?2", params![sid, me], |_| Ok(()))
                    .is_ok();
                if banned {
                    bail!("You are banned from this server");
                }
                if db::role(&db, sid, me)?.is_some() {
                    bail!("You are already a member of this server");
                }
                db::add_member(&db, sid, me, Role::Member)?;
                sid
            };
            st.push_server(sid)?;
        }
        ClientMsg::CreateChannel { server_id, name, topic, kind } => {
            let name = clean_channel_name(&name, kind);
            if name.is_empty() {
                bail!("Channel name cannot be empty");
            }
            if kind == ChannelKind::Dm {
                bail!("Invalid channel type");
            }
            {
                let db = st.db.lock().unwrap();
                require_role(&db, server_id, me, Role::Admin)?;
                let topic: String = topic.trim().chars().take(200).collect();
                db.execute(
                    "INSERT INTO channels (server_id, name, topic, kind) VALUES (?1, ?2, ?3, ?4)",
                    params![server_id, name, topic, db::kind_str(kind)],
                )?;
            }
            st.push_server(server_id)?;
        }
        ClientMsg::EditChannel { channel_id, name, topic } => {
            let sid = {
                let db = st.db.lock().unwrap();
                let Some(ch) = db::channel(&db, channel_id)? else { bail!("Channel not found") };
                let Some(sid) = ch.server_id else { bail!("Cannot edit a DM") };
                require_role(&db, sid, me, Role::Admin)?;
                let name = clean_channel_name(&name, ch.kind);
                if name.is_empty() {
                    bail!("Channel name cannot be empty");
                }
                let topic: String = topic.trim().chars().take(200).collect();
                db.execute(
                    "UPDATE channels SET name = ?1, topic = ?2 WHERE id = ?3",
                    params![name, topic, channel_id],
                )?;
                sid
            };
            st.push_server(sid)?;
        }
        ClientMsg::DeleteChannel { channel_id } => {
            let sid = {
                let db = st.db.lock().unwrap();
                let Some(ch) = db::channel(&db, channel_id)? else { bail!("Channel not found") };
                let Some(sid) = ch.server_id else { bail!("Cannot delete a DM") };
                require_role(&db, sid, me, Role::Admin)?;
                let n: i64 =
                    db.query_row("SELECT COUNT(*) FROM channels WHERE server_id = ?1 AND kind = 'Text'", [sid], |r| {
                        r.get(0)
                    })?;
                if ch.kind == ChannelKind::Text && n <= 1 {
                    bail!("A server needs at least one text channel");
                }
                db.execute("DELETE FROM channels WHERE id = ?1", [channel_id])?;
                sid
            };
            let had_voice = {
                let mut v = st.voice.lock().unwrap();
                let before = v.len();
                v.retain(|_, s| s.channel_id != channel_id);
                before != v.len()
            };
            if had_voice {
                st.broadcast_voice();
            }
            st.push_server(sid)?;
        }
        ClientMsg::Kick { server_id, user_id } => remove_member(st, me, server_id, user_id, false)?,
        ClientMsg::Ban { server_id, user_id } => remove_member(st, me, server_id, user_id, true)?,
        ClientMsg::SetRole { server_id, user_id, role } => {
            {
                let db = st.db.lock().unwrap();
                require_role(&db, server_id, me, Role::Owner)?;
                if user_id == me || role == Role::Owner {
                    bail!("Cannot change that role");
                }
                if db::role(&db, server_id, user_id)?.is_none() {
                    bail!("Not a member");
                }
                db.execute(
                    "UPDATE members SET role = ?1 WHERE server_id = ?2 AND user_id = ?3",
                    params![role as i64, server_id, user_id],
                )?;
            }
            st.push_server(server_id)?;
        }

        // ------------------------------------------------ DMs & profile
        ClientMsg::OpenDm { user_id } => {
            let db = st.db.lock().unwrap();
            if db::user(&db, user_id)?.is_none() {
                bail!("User not found");
            }
            let (cid, created) = db::find_or_create_dm(&db, me, user_id)?;
            let dm = DmInfo { channel_id: cid, user_ids: db::dm_members(&db, cid)? };
            drop(db);
            st.send_users(&[me], &ServerMsg::DmOpened { dm: dm.clone(), focus: false });
            st.send_conn(conn_id, &ServerMsg::DmOpened { dm: dm.clone(), focus: true });
            if created && user_id != me {
                st.send_users(&[user_id], &ServerMsg::DmOpened { dm, focus: false });
            }
        }
        ClientMsg::UpdateProfile { display_name, about, custom_status, color } => {
            let display_name: String = display_name.trim().chars().take(32).collect();
            let about: String = about.trim().chars().take(190).collect();
            let custom_status: String = custom_status.trim().chars().take(60).collect();
            let db = st.db.lock().unwrap();
            db.execute(
                "UPDATE users SET display_name = ?1, about = ?2, custom_status = ?3, color = ?4 WHERE id = ?5",
                params![display_name, about, custom_status, (color & 0xFFFFFF) as i64, me],
            )?;
            let user = db::user(&db, me)?.context("gone")?;
            drop(db);
            st.send_all(&ServerMsg::UserUpdated { user });
        }
        ClientMsg::SetStatus { status } => {
            let s = match status {
                Status::Offline => Status::Invisible,
                s => s,
            };
            st.db
                .lock()
                .unwrap()
                .execute("UPDATE users SET status = ?1 WHERE id = ?2", params![format!("{s:?}"), me])?;
            st.broadcast_presence(me);
        }
        ClientMsg::ChangePassword { old, new } => {
            if new.chars().count() < 6 {
                bail!("New password must be at least 6 characters");
            }
            let hash = db::password_hash(&st.db.lock().unwrap(), me)?;
            if !verify_password(&old, &hash) {
                bail!("Current password is incorrect");
            }
            let h = hash_password(&new)?;
            st.db.lock().unwrap().execute("UPDATE users SET password_hash = ?1 WHERE id = ?2", params![h, me])?;
            st.send_conn(conn_id, &ServerMsg::Info { message: "Password changed".into() });
        }
        ClientMsg::UpdateEmail { email, password } => {
            let email = email.trim().to_lowercase();
            if let Err(e) = valid_email(&email) {
                bail!("{e}");
            }
            let db = st.db.lock().unwrap();
            let hash = db::password_hash(&db, me)?;
            if !verify_password(&password, &hash) {
                bail!("Current password is incorrect");
            }
            if let Some(other) = db::user_by_email(&db, &email)? {
                if other != me {
                    bail!("That email is already in use");
                }
            }
            db.execute("UPDATE users SET email = ?1 WHERE id = ?2", params![email, me])?;
            drop(db);
            st.send_conn(conn_id, &ServerMsg::EmailUpdated { email });
            st.send_conn(conn_id, &ServerMsg::Info { message: "Email updated".into() });
        }

        // ------------------------------------------------ voice
        ClientMsg::VoiceJoin { channel_id } => {
            {
                let db = st.db.lock().unwrap();
                let (ch, _) = check_access(&db, me, channel_id)?;
                if ch.kind != ChannelKind::Voice {
                    bail!("Not a voice channel");
                }
            }
            st.voice.lock().unwrap().insert(me, VoiceSlot { channel_id, conn_id, muted: false, deafened: false });
            st.broadcast_voice();
        }
        ClientMsg::VoiceLeave => {
            let removed = {
                let mut v = st.voice.lock().unwrap();
                if v.get(&me).is_some_and(|s| s.conn_id == conn_id) {
                    v.remove(&me);
                    true
                } else {
                    false
                }
            };
            if removed {
                st.broadcast_voice();
            }
        }
        ClientMsg::VoiceState { muted, deafened } => {
            if let Some(s) = st.voice.lock().unwrap().get_mut(&me) {
                s.muted = muted;
                s.deafened = deafened;
            }
            st.broadcast_voice();
        }
    }
    Ok(())
}

fn remove_member(st: &AppState, me: UserId, server_id: i64, user_id: UserId, is_ban: bool) -> anyhow::Result<()> {
    let db = st.db.lock().unwrap();
    let my_role = require_role(&db, server_id, me, Role::Admin)?;
    let Some(their_role) = db::role(&db, server_id, user_id)? else { bail!("Not a member") };
    if user_id == me || their_role >= my_role {
        bail!("You can't remove someone with an equal or higher role");
    }
    st.drop_voice_in_server(&db, server_id, Some(user_id));
    db.execute("DELETE FROM members WHERE server_id = ?1 AND user_id = ?2", params![server_id, user_id])?;
    if is_ban {
        db.execute("INSERT OR IGNORE INTO bans (server_id, user_id) VALUES (?1, ?2)", params![server_id, user_id])?;
    }
    drop(db);
    st.send_users(&[user_id], &ServerMsg::ServerRemoved { server_id });
    let message = if is_ban { "You were banned from a server" } else { "You were kicked from a server" };
    st.send_users(&[user_id], &ServerMsg::Error { message: message.into() });
    st.push_server(server_id)
}

fn clean_channel_name(name: &str, kind: ChannelKind) -> String {
    let n = name.trim().trim_start_matches('#');
    if kind == ChannelKind::Voice {
        return n.chars().take(32).collect();
    }
    n.to_lowercase().split_whitespace().collect::<Vec<_>>().join("-").chars().take(32).collect()
}
