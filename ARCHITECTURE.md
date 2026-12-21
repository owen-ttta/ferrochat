# FerroChat architecture

This document is the map of the codebase. If you want to add a feature, read
[Adding a feature end-to-end](#adding-a-feature-end-to-end) — almost every change
follows the same four steps.

## Crate layout

One Cargo package, a library plus two binaries:

```
src/
├── lib.rs            library: shared by the app, the headless server and tests
├── protocol.rs       ★ wire types: ClientMsg, ServerMsg, ChatMessage, ServerInfo…
├── server.rs         axum WebSocket server: auth, permissions, fan-out, voice relay, /files
├── db.rs             SQLite schema + queries (rusqlite)
├── bin/server.rs     `ferrochat-server` – headless server entry point
│
├── main.rs           `ferrochat` – desktop app entry point, fonts, theme setup
├── app.rs            client state (App), server-event handling, user actions
├── ui.rs             all rendering (egui): panels, messages, popups, modals
├── markdown.rs       Discord-flavoured markdown + @mention parsing
├── net.rs            WebSocket client task: reconnect, re-auth, JSON + binary voice
├── voice.rs          microphone capture, resampling, jitter-buffered mixer (cpal)
├── theme.rs          colours, avatars, small formatting helpers
└── ui_tests.rs       headless UI tests (egui_kittest): screenshots + glyph coverage
tests/server.rs       end-to-end server test (real sockets, real SQLite)
packaging/            macOS Info.plist + icon generator used by install.sh
```

## Runtime picture

```
            UI thread (eframe)                        tokio runtime (in the app)
 ┌────────────────────────────────────┐        ┌─────────────────────────────────┐
 │ ui.rs   draws from App state       │        │ net.rs task                     │
 │ app.rs  App::handle_events() ◄─────┼─ mpsc ─┤  ws read  → NetEvent::Msg       │
 │         App::send(ClientMsg) ──────┼─ mpsc ─►  ws write ← Outgoing::Json/Voice│
 │                                    │        │  binary frames → Mixer::push    │
 │ voice.rs  cpal input  ─────────────┼────────►  (NetSender::voice)             │
 │           cpal output ◄── Mixer ◄──┼────────┤                                 │
 └────────────────────────────────────┘        │ embedded server (optional)      │
                                               └─────────────────────────────────┘
```

* The UI thread never blocks on the network. `net.rs` owns the socket; the UI
  drains a channel of `NetEvent`s once per frame (`App::handle_events`) and calls
  `ctx.request_repaint()` when something arrives.
* Audio callbacks run on cpal's real-time threads. They talk to the network task
  directly (`NetSender` is `Clone + Send`) and to the UI only via atomics
  (`CaptureCtl`), so a slow frame never glitches audio.
* "Host a server on this computer" simply spawns `server::run` on the app's own
  tokio runtime and connects to `127.0.0.1`.

## The protocol (`src/protocol.rs`)

Everything on the wire is defined here and nowhere else.

* **JSON text frames**: `ClientMsg` (client → server) and `ServerMsg`
  (server → client), both `#[serde(tag = "type")]`.
* **Binary frames**: voice only.
  * client → server: raw PCM (16 kHz, mono, i16 little-endian, 320 samples = 20 ms)
  * server → client: `[speaker user_id: i64 LE][PCM…]`
* **HTTP**: `GET /files/{key}/{filename}` serves attachments (key = random 128-bit hex).

> ⚠️ Gotcha: JSON object keys are always strings, and serde can't turn them back
> into integer keys inside an internally tagged enum. Don't put `HashMap<i64, _>`
> in a message — use `Vec<(i64, _)>` (see `Ready::presence`).

### Connection lifecycle

```
client                                   server
  │ Register | Login | Resume{token} ──────►│  argon2 verify / create user
  │◄────────────────────── AuthOk{token,me} │  (or AuthError → client stops retrying)
  │◄─ Ready{servers,dms,users,presence,voice}│  full snapshot
  │ FetchHistory{channel,before} ──────────►│
  │◄──────────── History{messages,has_more} │  50 per page
  │ …requests…                              │
  │◄───── pushes: NewMessage, MessageUpdated, ServerUpdated, Presence, VoiceStates…
```

On reconnect `net.rs` automatically sends `Resume{token}` (it swaps the auth
message after the first `AuthOk`), the server answers with a fresh `Ready`, and
`App` re-requests history for the open channel and re-joins voice.

### Design choices

* **Snapshots over deltas for servers.** Any change to a server (channel added,
  member kicked, role changed…) pushes a full `ServerUpdated{server}` to its
  members. Simple and hard to get out of sync; fine for community-sized servers.
* **Messages are deltas** (`NewMessage`, `MessageUpdated`, `MessageDeleted`)
  because channels can be long. Reactions/pins/edits all reuse `MessageUpdated`.
* **The server is the authority.** Clients show/hide buttons based on role, but
  every permission is re-checked in `server.rs` (`check_access`, `require_role`).

## Server (`src/server.rs`)

* `AppState` holds the SQLite connection (behind a `Mutex`), the table of live
  connections (`conns: conn_id → {user_id, tx}`) and voice slots.
* Each WebSocket gets a **writer task** (drains an mpsc into the socket) and a
  **reader loop**. Requests are handled in `handle_msg` inside `spawn_blocking`,
  because SQLite and argon2 are blocking.
* Fan-out helpers: `send_conn`, `send_users`, `send_all`, `push_server`,
  `channel_audience` (who may see a channel: server members or DM participants).
* Lock order is always **db → conns/voice**, never the reverse.

### Permissions

| Action | Required |
|---|---|
| read/send in a server channel | member |
| read/send in a DM | participant |
| edit message | author |
| delete message | author, or Admin+ (server channels) |
| pin / unpin | Admin+ (anyone in DMs) |
| create / edit / delete channel, rename server | Admin+ |
| kick / ban | Admin+, and target's role must be lower |
| promote / demote admin, delete server | Owner |
| leave server | anyone except Owner |

## Database (`src/db.rs`)

SQLite, WAL mode, foreign keys on. Tables:

`users` · `sessions` · `servers` · `members(server_id, user_id, role)` · `bans` ·
`invites` · `channels(server_id NULL for DMs, kind Text|Voice|Dm)` · `dm_members` ·
`messages(reply_to, pinned, attachment_key)` · `reactions(message_id, user_id, emoji)` ·
`attachments(key, filename, mime, size)`

Schema is created with `CREATE TABLE IF NOT EXISTS`. There is no migration
framework yet — if you change the schema, add an idempotent migration in
`db::open` (e.g. check `PRAGMA user_version`) and mention it in your PR.

## Client

### `app.rs` — state and logic
`App` holds everything the UI shows: users, presence, servers, DMs, cached
messages per channel, unread/mention counters, the composer, open popups/modals.

* `handle_server_msg` applies each `ServerMsg` to the state.
* Navigation: `open_server`, `open_home`, `open_channel` (fetches history on first open).
* Actions: `send_current`, `attach_path`, `join_voice`, `leave_voice`, …

### `ui.rs` — rendering
Pure egui, immediate mode. Layout, left to right:
`guild_bar` → `sidebar` (`server_sidebar` / `dm_sidebar`, `voice_panel`, `user_panel`)
→ `chat_header` / `message_list` / `composer` → `member_list` / `dm_profile_panel` /
`search_panel`. Overlays: `popups` (profile card, emoji picker, status menu, pins),
`modals` (driven by the `Modal` enum in `app.rs`).

Rendering code collects user intents into locals (`action`, `reply`, …) and
applies them after the closure, to keep the borrow checker happy.

### Fonts & text
`main.rs::setup_fonts` makes **Thonburi** the primary font (Thai + Latin) with a
`bold` family from the same `.ttc`. eframe adds a system-font fallback, which
provides colour emoji (Apple Color Emoji, via epaint's `color_fonts`).
`ui_tests::all_ui_glyphs_exist` fails if the UI uses a character no installed
font can draw — run it when you add icons/symbols.

### Voice (`voice.rs`)
* **Capture**: default input device → downmix to mono → box-filter resample to
  16 kHz → 20 ms frames → RMS voice-activity detection with 400 ms hang-over →
  `NetSender::voice`.
* **Playback**: per-speaker queues with a 60 ms pre-buffer and a 300 ms cap,
  mixed and linearly resampled to the output device rate.

## Adding a feature end-to-end

Example: *"let admins set a slow-mode on a channel"*.

1. **Protocol** – add `ClientMsg::SetSlowmode { channel_id, seconds }`; add the field
   to `ChannelInfo`.
2. **Server** – column in `channels` (+ migration in `db::open`), handle the message
   in `handle_msg` with `require_role(.., Role::Admin)`, enforce it in `SendMessage`,
   then `push_server(sid)` so everyone gets the new state.
3. **Client state** – nothing to do if it arrives inside `ServerUpdated`; otherwise
   handle the new `ServerMsg` in `App::handle_server_msg`.
4. **UI** – a field in `Modal::EditChannel` (ui.rs → `modals`).
5. **Tests** – extend `tests/server.rs` (happy path **and** permission denial);
   if the UI changed, re-run the UI tests and look at the screenshots.
