//! SQLite persistence for the FerroChat server.

use crate::protocol::*;
use rusqlite::{params, Connection, OptionalExtension, Row};

pub type Db = Connection;

pub fn open(path: &std::path::Path) -> anyhow::Result<Db> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let conn = Connection::open(path)?;
    conn.execute_batch(
        "PRAGMA journal_mode=WAL;
         PRAGMA foreign_keys=ON;
         CREATE TABLE IF NOT EXISTS users (
             id INTEGER PRIMARY KEY AUTOINCREMENT,
             username TEXT NOT NULL UNIQUE COLLATE NOCASE,
             email TEXT NOT NULL DEFAULT '',
             password_hash TEXT NOT NULL,
             display_name TEXT NOT NULL DEFAULT '',
             about TEXT NOT NULL DEFAULT '',
             custom_status TEXT NOT NULL DEFAULT '',
             color INTEGER NOT NULL DEFAULT 0,
             status TEXT NOT NULL DEFAULT 'Online',
             created_at INTEGER NOT NULL
         );
         CREATE TABLE IF NOT EXISTS password_resets (
             user_id INTEGER PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
             code_hash TEXT NOT NULL,
             expires_at INTEGER NOT NULL,
             attempts INTEGER NOT NULL DEFAULT 0,
             last_sent_at INTEGER NOT NULL
         );
         CREATE TABLE IF NOT EXISTS sessions (
             token TEXT PRIMARY KEY,
             user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
             created_at INTEGER NOT NULL
         );
         CREATE TABLE IF NOT EXISTS servers (
             id INTEGER PRIMARY KEY AUTOINCREMENT,
             name TEXT NOT NULL,
             owner_id INTEGER NOT NULL REFERENCES users(id)
         );
         CREATE TABLE IF NOT EXISTS members (
             server_id INTEGER NOT NULL REFERENCES servers(id) ON DELETE CASCADE,
             user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
             role INTEGER NOT NULL DEFAULT 0,
             joined_at INTEGER NOT NULL,
             PRIMARY KEY (server_id, user_id)
         );
         CREATE TABLE IF NOT EXISTS bans (
             server_id INTEGER NOT NULL REFERENCES servers(id) ON DELETE CASCADE,
             user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
             PRIMARY KEY (server_id, user_id)
         );
         CREATE TABLE IF NOT EXISTS invites (
             code TEXT PRIMARY KEY,
             server_id INTEGER NOT NULL REFERENCES servers(id) ON DELETE CASCADE,
             creator_id INTEGER NOT NULL,
             created_at INTEGER NOT NULL
         );
         CREATE TABLE IF NOT EXISTS channels (
             id INTEGER PRIMARY KEY AUTOINCREMENT,
             server_id INTEGER REFERENCES servers(id) ON DELETE CASCADE,
             name TEXT NOT NULL,
             topic TEXT NOT NULL DEFAULT '',
             kind TEXT NOT NULL DEFAULT 'Text'
         );
         CREATE TABLE IF NOT EXISTS dm_members (
             channel_id INTEGER NOT NULL REFERENCES channels(id) ON DELETE CASCADE,
             user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
             PRIMARY KEY (channel_id, user_id)
         );
         CREATE TABLE IF NOT EXISTS attachments (
             key TEXT PRIMARY KEY,
             filename TEXT NOT NULL,
             mime TEXT NOT NULL,
             size INTEGER NOT NULL
         );
         CREATE TABLE IF NOT EXISTS messages (
             id INTEGER PRIMARY KEY AUTOINCREMENT,
             channel_id INTEGER NOT NULL REFERENCES channels(id) ON DELETE CASCADE,
             author_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
             content TEXT NOT NULL,
             ts INTEGER NOT NULL,
             edited INTEGER NOT NULL DEFAULT 0,
             pinned INTEGER NOT NULL DEFAULT 0,
             reply_to INTEGER,
             attachment_key TEXT REFERENCES attachments(key)
         );
         CREATE INDEX IF NOT EXISTS idx_messages_channel ON messages(channel_id, id);
         CREATE TABLE IF NOT EXISTS reactions (
             message_id INTEGER NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
             user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
             emoji TEXT NOT NULL,
             created_at INTEGER NOT NULL,
             PRIMARY KEY (message_id, user_id, emoji)
         );",
    )?;
    // Idempotent migration for existing databases created before `email` existed.
    let mut stmt = conn.prepare("PRAGMA table_info(users)")?;
    let cols: Vec<String> = stmt.query_map([], |r| r.get(1))?.collect::<Result<_, _>>()?;
    drop(stmt);
    if !cols.iter().any(|c| c == "email") {
        conn.execute("ALTER TABLE users ADD COLUMN email TEXT NOT NULL DEFAULT ''", [])?;
    }
    conn.execute(
        "CREATE UNIQUE INDEX IF NOT EXISTS idx_users_email ON users(email COLLATE NOCASE) WHERE email != ''",
        [],
    )?;
    Ok(conn)
}

pub fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

pub fn kind_str(k: ChannelKind) -> &'static str {
    match k {
        ChannelKind::Text => "Text",
        ChannelKind::Voice => "Voice",
        ChannelKind::Dm => "Dm",
    }
}

fn kind_from(s: &str) -> ChannelKind {
    match s {
        "Voice" => ChannelKind::Voice,
        "Dm" => ChannelKind::Dm,
        _ => ChannelKind::Text,
    }
}

pub fn status_from(s: &str) -> Status {
    match s {
        "Idle" => Status::Idle,
        "Dnd" => Status::Dnd,
        "Invisible" => Status::Invisible,
        _ => Status::Online,
    }
}

// ---------------- users ----------------

const USER_COLS: &str = "id, username, display_name, about, custom_status, color";

fn row_user(r: &Row) -> rusqlite::Result<UserInfo> {
    Ok(UserInfo {
        id: r.get(0)?,
        username: r.get(1)?,
        display_name: r.get(2)?,
        about: r.get(3)?,
        custom_status: r.get(4)?,
        color: r.get::<_, i64>(5)? as u32,
    })
}

pub fn user(db: &Db, id: UserId) -> rusqlite::Result<Option<UserInfo>> {
    db.query_row(&format!("SELECT {USER_COLS} FROM users WHERE id = ?1"), [id], row_user).optional()
}

pub fn all_users(db: &Db) -> rusqlite::Result<Vec<UserInfo>> {
    let mut st = db.prepare(&format!("SELECT {USER_COLS} FROM users ORDER BY id"))?;
    let v = st.query_map([], row_user)?.collect();
    v
}

pub fn user_by_name(db: &Db, name: &str) -> rusqlite::Result<Option<(UserId, String)>> {
    db.query_row("SELECT id, password_hash FROM users WHERE username = ?1", [name], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()
}

pub fn user_email(db: &Db, id: UserId) -> rusqlite::Result<String> {
    db.query_row("SELECT email FROM users WHERE id = ?1", [id], |r| r.get(0))
}

pub fn user_by_email(db: &Db, email: &str) -> rusqlite::Result<Option<UserId>> {
    db.query_row("SELECT id FROM users WHERE email = ?1 COLLATE NOCASE AND email != ''", [email], |r| r.get(0))
        .optional()
}

pub fn user_by_identifier(db: &Db, identifier: &str) -> rusqlite::Result<Option<(UserId, String, String)>> {
    db.query_row(
        "SELECT id, username, email FROM users WHERE username = ?1 COLLATE NOCASE OR (email != '' AND email = ?1 COLLATE NOCASE)",
        [identifier],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )
    .optional()
}

pub fn get_password_reset(db: &Db, user_id: UserId) -> rusqlite::Result<Option<(String, i64, i64, i64)>> {
    db.query_row(
        "SELECT code_hash, expires_at, attempts, last_sent_at FROM password_resets WHERE user_id = ?1",
        [user_id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )
    .optional()
}

pub fn upsert_password_reset(
    db: &Db,
    user_id: UserId,
    code_hash: &str,
    expires_at: i64,
    last_sent_at: i64,
) -> rusqlite::Result<()> {
    db.execute(
        "INSERT OR REPLACE INTO password_resets (user_id, code_hash, expires_at, attempts, last_sent_at) VALUES (?1, ?2, ?3, 0, ?4)",
        params![user_id, code_hash, expires_at, last_sent_at],
    )?;
    Ok(())
}

pub fn inc_password_reset_attempts(db: &Db, user_id: UserId) -> rusqlite::Result<()> {
    db.execute("UPDATE password_resets SET attempts = attempts + 1 WHERE user_id = ?1", [user_id])?;
    Ok(())
}

pub fn delete_password_reset(db: &Db, user_id: UserId) -> rusqlite::Result<()> {
    db.execute("DELETE FROM password_resets WHERE user_id = ?1", [user_id])?;
    Ok(())
}

pub fn password_hash(db: &Db, id: UserId) -> rusqlite::Result<String> {
    db.query_row("SELECT password_hash FROM users WHERE id = ?1", [id], |r| r.get(0))
}

pub fn user_status(db: &Db, id: UserId) -> rusqlite::Result<Status> {
    db.query_row("SELECT status FROM users WHERE id = ?1", [id], |r| r.get::<_, String>(0)).map(|s| status_from(&s))
}

// ---------------- servers ----------------

pub fn server(db: &Db, id: i64) -> rusqlite::Result<Option<ServerInfo>> {
    let Some((name, owner_id)) = db
        .query_row("SELECT name, owner_id FROM servers WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?
    else {
        return Ok(None);
    };
    let mut st =
        db.prepare("SELECT id, server_id, name, topic, kind FROM channels WHERE server_id = ?1 ORDER BY kind, id")?;
    let channels = st.query_map([id], row_channel)?.collect::<Result<_, _>>()?;
    let mut st = db.prepare("SELECT user_id, role FROM members WHERE server_id = ?1 ORDER BY joined_at")?;
    let members = st
        .query_map([id], |r| Ok(MemberInfo { user_id: r.get(0)?, role: Role::from_i64(r.get(1)?) }))?
        .collect::<Result<_, _>>()?;
    Ok(Some(ServerInfo { id, name, owner_id, channels, members }))
}

pub fn user_server_ids(db: &Db, user: UserId) -> rusqlite::Result<Vec<i64>> {
    let mut st = db.prepare("SELECT server_id FROM members WHERE user_id = ?1 ORDER BY joined_at")?;
    let v = st.query_map([user], |r| r.get(0))?.collect();
    v
}

pub fn role(db: &Db, server_id: i64, user: UserId) -> rusqlite::Result<Option<Role>> {
    db.query_row("SELECT role FROM members WHERE server_id = ?1 AND user_id = ?2", params![server_id, user], |r| {
        Ok(Role::from_i64(r.get(0)?))
    })
    .optional()
}

pub fn server_member_ids(db: &Db, server_id: i64) -> rusqlite::Result<Vec<UserId>> {
    let mut st = db.prepare("SELECT user_id FROM members WHERE server_id = ?1")?;
    let v = st.query_map([server_id], |r| r.get(0))?.collect();
    v
}

pub fn add_member(db: &Db, server_id: i64, user: UserId, role: Role) -> rusqlite::Result<()> {
    db.execute(
        "INSERT OR IGNORE INTO members (server_id, user_id, role, joined_at) VALUES (?1, ?2, ?3, ?4)",
        params![server_id, user, role as i64, now()],
    )?;
    Ok(())
}

pub fn create_server(db: &Db, name: &str, owner: UserId) -> rusqlite::Result<i64> {
    db.execute("INSERT INTO servers (name, owner_id) VALUES (?1, ?2)", params![name, owner])?;
    let sid = db.last_insert_rowid();
    add_member(db, sid, owner, Role::Owner)?;
    db.execute("INSERT INTO channels (server_id, name, topic, kind) VALUES (?1, 'general', '', 'Text')", [sid])?;
    db.execute("INSERT INTO channels (server_id, name, topic, kind) VALUES (?1, 'General', '', 'Voice')", [sid])?;
    Ok(sid)
}

// ---------------- channels ----------------

fn row_channel(r: &Row) -> rusqlite::Result<ChannelInfo> {
    Ok(ChannelInfo {
        id: r.get(0)?,
        server_id: r.get(1)?,
        name: r.get(2)?,
        topic: r.get(3)?,
        kind: kind_from(&r.get::<_, String>(4)?),
    })
}

pub fn channel(db: &Db, id: i64) -> rusqlite::Result<Option<ChannelInfo>> {
    db.query_row("SELECT id, server_id, name, topic, kind FROM channels WHERE id = ?1", [id], row_channel).optional()
}

pub fn dm_members(db: &Db, channel_id: i64) -> rusqlite::Result<Vec<UserId>> {
    let mut st = db.prepare("SELECT user_id FROM dm_members WHERE channel_id = ?1 ORDER BY user_id")?;
    let v = st.query_map([channel_id], |r| r.get(0))?.collect();
    v
}

pub fn user_dms(db: &Db, user: UserId) -> rusqlite::Result<Vec<DmInfo>> {
    let mut st = db.prepare("SELECT channel_id FROM dm_members WHERE user_id = ?1")?;
    let ids: Vec<i64> = st.query_map([user], |r| r.get(0))?.collect::<Result<_, _>>()?;
    ids.into_iter().map(|cid| Ok(DmInfo { channel_id: cid, user_ids: dm_members(db, cid)? })).collect()
}

pub fn find_or_create_dm(db: &Db, a: UserId, b: UserId) -> rusqlite::Result<(i64, bool)> {
    let existing: Option<i64> = db
        .query_row(
            "SELECT d1.channel_id FROM dm_members d1 JOIN dm_members d2 ON d1.channel_id = d2.channel_id
             WHERE d1.user_id = ?1 AND d2.user_id = ?2
             AND (SELECT COUNT(*) FROM dm_members d3 WHERE d3.channel_id = d1.channel_id) = ?3",
            params![a, b, if a == b { 1 } else { 2 }],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(id) = existing {
        return Ok((id, false));
    }
    db.execute("INSERT INTO channels (server_id, name, topic, kind) VALUES (NULL, '', '', 'Dm')", [])?;
    let cid = db.last_insert_rowid();
    db.execute("INSERT OR IGNORE INTO dm_members (channel_id, user_id) VALUES (?1, ?2)", params![cid, a])?;
    db.execute("INSERT OR IGNORE INTO dm_members (channel_id, user_id) VALUES (?1, ?2)", params![cid, b])?;
    Ok((cid, true))
}

/// Who can see this channel? Returns (server_id, member list for DMs)
pub enum Access {
    Server(i64),
    Dm(Vec<UserId>),
}

pub fn channel_access(db: &Db, channel_id: i64) -> rusqlite::Result<Option<(ChannelInfo, Access)>> {
    let Some(ch) = channel(db, channel_id)? else { return Ok(None) };
    let access = match ch.server_id {
        Some(sid) => Access::Server(sid),
        None => Access::Dm(dm_members(db, ch.id)?),
    };
    Ok(Some((ch, access)))
}

// ---------------- messages ----------------

const MSG_COLS: &str = "m.id, m.channel_id, m.author_id, m.content, m.ts, m.edited, m.pinned, m.reply_to,
     a.key, a.filename, a.size, a.mime,
     r.id, r.author_id, r.content";
const MSG_FROM: &str = "FROM messages m
     LEFT JOIN attachments a ON a.key = m.attachment_key
     LEFT JOIN messages r ON r.id = m.reply_to";

fn row_msg(row: &Row) -> rusqlite::Result<ChatMessage> {
    let attachment = match row.get::<_, Option<String>>(8)? {
        Some(key) => Some(Attachment { key, filename: row.get(9)?, size: row.get(10)?, mime: row.get(11)? }),
        None => None,
    };
    let reply_to = match row.get::<_, Option<i64>>(12)? {
        Some(id) => Some(ReplyPreview {
            id,
            author_id: row.get(13)?,
            content: row.get::<_, String>(14)?.chars().take(120).collect(),
        }),
        None => None,
    };
    Ok(ChatMessage {
        id: row.get(0)?,
        channel_id: row.get(1)?,
        author_id: row.get(2)?,
        content: row.get(3)?,
        timestamp: row.get(4)?,
        edited: row.get::<_, i64>(5)? != 0,
        pinned: row.get::<_, i64>(6)? != 0,
        reply_to,
        attachment,
        reactions: vec![],
    })
}

fn fill_reactions(db: &Db, msgs: &mut [ChatMessage]) -> rusqlite::Result<()> {
    let mut st = db.prepare("SELECT emoji, user_id FROM reactions WHERE message_id = ?1 ORDER BY created_at")?;
    for m in msgs.iter_mut() {
        let rows: Vec<(String, i64)> =
            st.query_map([m.id], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
        let mut out: Vec<Reaction> = vec![];
        for (emoji, uid) in rows {
            match out.iter_mut().find(|x| x.emoji == emoji) {
                Some(x) => x.user_ids.push(uid),
                None => out.push(Reaction { emoji, user_ids: vec![uid] }),
            }
        }
        m.reactions = out;
    }
    Ok(())
}

fn query_msgs(db: &Db, where_sql: &str, p: &[&dyn rusqlite::ToSql]) -> rusqlite::Result<Vec<ChatMessage>> {
    let mut st = db.prepare(&format!("SELECT {MSG_COLS} {MSG_FROM} {where_sql}"))?;
    let mut v: Vec<ChatMessage> = st.query_map(p, row_msg)?.collect::<Result<_, _>>()?;
    fill_reactions(db, &mut v)?;
    Ok(v)
}

pub fn message(db: &Db, id: i64) -> rusqlite::Result<Option<ChatMessage>> {
    Ok(query_msgs(db, "WHERE m.id = ?1", &[&id])?.into_iter().next())
}

pub fn history(db: &Db, channel_id: i64, before: Option<i64>) -> rusqlite::Result<(Vec<ChatMessage>, bool)> {
    let before = before.unwrap_or(i64::MAX);
    let mut v = query_msgs(
        db,
        "WHERE m.channel_id = ?1 AND m.id < ?2 ORDER BY m.id DESC LIMIT ?3",
        &[&channel_id, &before, &(HISTORY_PAGE + 1)],
    )?;
    let has_more = v.len() as i64 > HISTORY_PAGE;
    v.truncate(HISTORY_PAGE as usize);
    v.reverse();
    Ok((v, has_more))
}

pub fn pins(db: &Db, channel_id: i64) -> rusqlite::Result<Vec<ChatMessage>> {
    query_msgs(db, "WHERE m.channel_id = ?1 AND m.pinned = 1 ORDER BY m.id DESC", &[&channel_id])
}

pub fn search(db: &Db, channel_ids: &[i64], q: &str) -> rusqlite::Result<Vec<ChatMessage>> {
    if channel_ids.is_empty() {
        return Ok(vec![]);
    }
    let ids = channel_ids.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(",");
    let pattern = format!("%{}%", q.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
    query_msgs(
        db,
        &format!("WHERE m.channel_id IN ({ids}) AND m.content LIKE ?1 ESCAPE '\\' ORDER BY m.id DESC LIMIT 50"),
        &[&pattern],
    )
}

pub fn insert_message(
    db: &Db,
    channel_id: i64,
    author: UserId,
    content: &str,
    reply_to: Option<i64>,
    attachment_key: Option<&str>,
) -> rusqlite::Result<i64> {
    db.execute(
        "INSERT INTO messages (channel_id, author_id, content, ts, reply_to, attachment_key) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![channel_id, author, content, now(), reply_to, attachment_key],
    )?;
    Ok(db.last_insert_rowid())
}
