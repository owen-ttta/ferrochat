# FerroChat 🦀

**A Discord-style chat app — servers, channels, DMs and voice — written entirely in Rust.**

Self-hosted, a single binary, no accounts on anyone else's cloud. One person ticks *"host a server on this computer"*, friends on the same network connect, and you have text channels, DMs, file sharing and voice chat.

[ภาษาไทยอยู่ด้านล่าง ⬇](#ภาษาไทย)

> 🙌 **We're looking for contributors — beginners welcome!** See the [call for contributors](https://github.com/owen-ttta/ferrochat/discussions/13) · **กำลังหาคนมาร่วมพัฒนา มือใหม่ก็มาได้** → [อ่านรายละเอียด](https://github.com/owen-ttta/ferrochat/discussions/13)

![Server chat](docs/screenshots/02_server_chat.png)

| Direct messages | Profiles & roles | Voice + pinned messages |
|---|---|---|
| ![DM](docs/screenshots/03_dm.png) | ![Profile](docs/screenshots/04_profile.png) | ![Voice](docs/screenshots/06_voice_pins.png) |

> These screenshots are rendered by the automated UI test (`src/ui_tests.rs`), not mock-ups.

## Features

| Area | What works today |
|---|---|
| **Accounts** | Register / log in (argon2 password hashing), remembered sessions, change password |
| **Servers** | Create, rename, delete, leave; join with **invite codes** |
| **Roles & moderation** | Owner / Admin / Member, kick, ban, promote / demote admins |
| **Channels** | Text and voice channels, topics, create / edit / delete (right-click a channel) |
| **Messages** | Markdown (`**bold**`, `*italic*`, `__underline__`, `~~strike~~`, `` `code` ``, fenced code blocks, `> quotes`), links, `@mentions` + `@everyone`, replies, edit, delete, pins, search, infinite history ("load older") |
| **Reactions & emoji** | Colour emoji picker, reactions with who-reacted tooltips |
| **Files** | Attach with ⊕ or drag & drop (≤ 10 MB); images render inline |
| **Direct messages** | 1:1 DMs, a *People* page listing everyone |
| **Voice** | Real-time voice channels, mute / deafen, green "speaking" ring, voice-activity detection |
| **Presence** | Online / Idle / Do Not Disturb / Invisible, custom status, "about me", profile colour |
| **Notifications** | macOS banners for DMs and mentions, red mention badges, unread markers |
| **Thai & complex scripts** | Proper text shaping (HarfRust via egui 0.38); Thai vowels and tone marks render correctly |

## Quick start

### Install (macOS)

```bash
git clone https://github.com/owen-ttta/ferrochat
cd ferrochat
./install.sh          # builds, creates FerroChat.app in /Applications, installs ferrochat-server
```

Requires [Rust](https://rustup.rs) **1.95+** and Xcode command-line tools (for `swift`, `iconutil`, `codesign`).

### Use it

1. **Host:** open FerroChat → tick *"host a server on this computer"* → **Register**. The first account becomes the owner of the *Home* server.
2. **Friends on the same Wi-Fi/LAN:** untick hosting, enter the address shown at the top-right of the host's window (e.g. `192.168.1.10:7878`) → **Register**. Everyone automatically joins *Home*.
3. More servers: **+** in the left bar. Invite people via the server name menu → **Invite People**.
4. Voice: click a 🔊 channel. macOS asks for microphone permission the first time. Headphones recommended (there's no echo cancellation yet — [help wanted](#roadmap)!).

### Headless server

```bash
ferrochat-server [port=7878] [data_dir=~/Library/Application Support/FerroChat]
```

Data lives in `data_dir/ferrochat-v2.db` (SQLite) and `data_dir/files/` (attachments).

### Other platforms

The code is cross-platform Rust (egui, cpal, axum). CI builds it and runs the tests on **Linux** and **macOS**, but the desktop client has so far only been used on macOS. On Linux/Windows expect rough edges: no installer, Thai font paths are macOS-specific, and notifications use `osascript` ([#7](https://github.com/owen-ttta/ferrochat/issues/7)). Trying it and reporting back is a great first contribution.

Linux build dependencies (Debian/Ubuntu):

```bash
sudo apt install pkg-config libasound2-dev libgtk-3-dev libxkbcommon-dev
cargo run --release --bin ferrochat
```

## How it works

```
┌──────────────────────── FerroChat.app (client) ────────────────────────┐
│  egui UI (ui.rs) ── App state (app.rs) ── NetClient (net.rs) ──────────┼──► WebSocket /ws  (JSON + binary voice)
│                                   └──── VoiceEngine (voice.rs, cpal)   │    HTTP GET /files/{key}/{name}
│  optional: embedded server (same code as ferrochat-server)             │
└────────────────────────────────────────────────────────────────────────┘
                                                    ▼
┌──────────────────────── server (server.rs) ───────────────────────────┐
│  axum ─ per-connection tasks ─ permission checks ─ fan-out to members │
│  SQLite (db.rs): users, sessions, servers, members, channels,         │
│  messages, reactions, attachments, invites, bans                      │
└───────────────────────────────────────────────────────────────────────┘
```

* **Protocol** – `src/protocol.rs` is the single source of truth: `ClientMsg` / `ServerMsg` enums, serialised as tagged JSON.
* **Voice** – 16 kHz mono 16-bit PCM in 20 ms frames, sent as binary WebSocket frames; the server prefixes the speaker's user id and relays to others in the channel. The client mixes speakers through a small jitter buffer.

Read **[ARCHITECTURE.md](ARCHITECTURE.md)** for the full tour (modules, message flow, database schema, how to add a feature end-to-end).

## Development

```bash
cargo run --release --bin ferrochat          # the app
cargo run --release --bin ferrochat-server   # server only

cargo test --release                         # server end-to-end test + unit tests
cargo test --release --bin ferrochat -- --ignored     # headless UI tests (needs a GPU / Metal):
SNAP_DIR=docs/screenshots cargo test --release --bin ferrochat ui_screenshots -- --ignored   # re-render screenshots

cargo fmt && cargo clippy --all-targets -- -D warnings   # what CI checks
```

## Contributing

Contributions of every size are welcome: bug reports, Thai/English copy fixes, docs, features. Start with **[CONTRIBUTING.md](CONTRIBUTING.md)**, then pick an issue labelled [`good first issue`](https://github.com/owen-ttta/ferrochat/labels/good%20first%20issue) or [`help wanted`](https://github.com/owen-ttta/ferrochat/labels/help%20wanted).

## Roadmap

Bigger items where help is especially welcome — each has a detailed [issue](https://github.com/owen-ttta/ferrochat/issues) with file pointers:

- 🔒 **TLS (`wss://`)** for use over the internet
- 🎙️ **Better voice**: Opus codec, echo cancellation / noise suppression, device picker
- 📹 **Video calls & screen sharing**
- 👥 **Group DMs** and a **friends** system (requests, blocking)
- 🪟🐧 **Windows & Linux polish**: installers, fonts, notifications
- 📋 **Paste images** from the clipboard
- 🗂️ **Channel categories & reordering**
- ✅ **Server-side read state** (unreads synced across devices)
- 🛡️ **Rate limiting & session expiry**
- 🌐 **Proper i18n** (the UI currently mixes Thai and English)

## Security

FerroChat currently speaks plain `ws://` and is meant for trusted LANs or behind a TLS reverse proxy / VPN. See **[SECURITY.md](SECURITY.md)** for details and how to report vulnerabilities.

## License

Dual-licensed under either of [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE) at your option.
Unless you explicitly state otherwise, any contribution you submit is dual-licensed the same way, without additional terms.

FerroChat is an independent project and is not affiliated with Discord Inc.

---

## ภาษาไทย

**FerroChat** คือแอปแชทหน้าตาแบบ Discord เขียนด้วย Rust ทั้งหมด ติดตั้งเองได้ ไม่ต้องพึ่งคลาวด์ของใคร: มีเซิร์ฟเวอร์และห้องแชท ห้องเสียง DM ส่งไฟล์และรูป reaction ปักหมุด ค้นหา ระบบสิทธิ์ (Owner/Admin/Member) kick/ban และแสดงภาษาไทยได้ถูกต้อง สระและวรรณยุกต์ไม่ทับกัน

### เริ่มใช้งาน
1. ติดตั้ง Rust (https://rustup.rs) แล้วรัน `./install.sh` ตัวติดตั้งจะสร้าง FerroChat.app ใน Applications ให้
2. เครื่องที่เป็นเซิร์ฟเวอร์ให้ติ๊ก "เปิดเซิร์ฟเวอร์บนเครื่องนี้" แล้วสมัครบัญชี คนแรกที่สมัครจะเป็นเจ้าของ Home
3. เพื่อนที่อยู่ Wi-Fi เดียวกันให้ใส่ address ที่แสดงมุมขวาบนของเครื่องเซิร์ฟเวอร์ แล้วสมัครบัญชี
4. ห้องเสียง: กดห้อง 🔊 แล้วกด Allow ตอนที่ macOS ขอสิทธิ์ไมค์ (แนะนำให้ใส่หูฟัง)

### อยากร่วมพัฒนา?
ยินดีต้อนรับทุกคนครับ ไม่ว่าจะแก้คำผิด แปลข้อความ เขียนเอกสาร หรือทำฟีเจอร์ใหม่
- อ่าน [CONTRIBUTING.md](CONTRIBUTING.md) ก่อน มีขั้นตอนตั้งแต่ setup เครื่องไปจนถึงเปิด Pull Request และมีภาษาไทยด้วย
- ดูโครงสร้างโค้ดได้ที่ [ARCHITECTURE.md](ARCHITECTURE.md)
- ถ้าเพิ่งเริ่ม ให้เลือก issue ที่ติดป้าย `good first issue`
- เปิด issue หรือ discussion เป็นภาษาไทยได้เลย
