# Contributing to FerroChat

Thanks for wanting to help! 🦀 FerroChat is a friendly, beginner-welcoming
project — if you're new to Rust or open source, you're in the right place.

*ภาษาไทยอยู่ด้านล่าง → [วิธีร่วมพัฒนา (ภาษาไทย)](#วิธีร่วมพัฒนา-ภาษาไทย)*

## Ways to help

* 🐛 **Report bugs** – open an issue with steps to reproduce, your OS, and a screenshot if it's visual.
* 💡 **Suggest features** – open an issue describing the problem first, then the idea.
* 📝 **Docs & translations** – README, ARCHITECTURE, UI text (Thai ↔ English).
* 🧑‍💻 **Code** – pick an issue labelled
  [`good first issue`](https://github.com/owen-ttta/ferrochat/labels/good%20first%20issue) or
  [`help wanted`](https://github.com/owen-ttta/ferrochat/labels/help%20wanted).
  Comment on it so nobody duplicates work. For anything large, discuss the approach in the issue before writing lots of code.

## Development setup

1. Install Rust **1.95 or newer**: <https://rustup.rs> (`rustup update` if you already have it).
2. Platform dependencies:
   * **macOS** – Xcode command-line tools (`xcode-select --install`).
   * **Debian/Ubuntu** – `sudo apt install pkg-config libasound2-dev libgtk-3-dev libxkbcommon-dev`
   * **Windows** – should build with the MSVC toolchain; not regularly tested yet (help wanted!).
3. Clone and run:

   ```bash
   git clone https://github.com/<you>/ferrochat && cd ferrochat
   cargo run --release --bin ferrochat
   ```

   To test with several users on one machine, run the headless server and open
   multiple app windows pointing at it:

   ```bash
   cargo run --release --bin ferrochat-server -- 7878 /tmp/ferrochat-dev
   cargo run --release --bin ferrochat     # untick "host", address 127.0.0.1:7878
   ```

   (Each app instance stores its login in the eframe app storage; use different
   accounts per window.)

Read **[ARCHITECTURE.md](ARCHITECTURE.md)** — it explains where everything lives
and walks through adding a feature end-to-end.

## Before you open a pull request

CI runs exactly these; please run them locally first:

```bash
cargo fmt --all                               # formatting (rustfmt.toml: 120 columns)
cargo clippy --all-targets -- -D warnings     # lints, warnings are errors
cargo test --release                          # unit tests + server end-to-end test
```

If you touched the UI (macOS, or any machine with a GPU):

```bash
cargo test --release --bin ferrochat -- --ignored     # glyph coverage + screenshot test
SNAP_DIR=docs/screenshots cargo test --release --bin ferrochat ui_screenshots -- --ignored
```

Look at the PNGs; include before/after screenshots in your PR. Commit updated
`docs/screenshots/` only if the change is intentional and visible.

## Guidelines

* **Protocol first.** Wire types live only in `src/protocol.rs`. Adding a
  message means: protocol → `server.rs` → `app.rs` → `ui.rs` → tests.
* **The server enforces permissions.** Hiding a button in the UI is never enough;
  add the check in `server.rs` and a test that a non-permitted user gets `ServerMsg::Error`.
* **Test the server end-to-end.** `tests/server.rs` drives real WebSocket
  clients — add both the happy path and the denied path for new features.
* **Never block the UI thread** on I/O. Use the `net.rs` task / tokio runtime.
* **Audio callbacks must stay real-time safe**: no blocking I/O, no long locks.
* **Text**: UI strings may be English or Thai (proper i18n is on the roadmap).
  Check Thai rendering when you change fonts or text layout. Use symbols that
  `all_ui_glyphs_exist` accepts (it fails on characters no font can draw).
* **Schema changes** need an idempotent migration in `db::open`.
* **Dependencies**: prefer well-maintained crates; explain new ones in the PR.
* Keep PRs focused — one feature or fix per PR is much easier to review.

## Commit messages & PRs

* Write commit messages in the imperative: *"Add slow-mode to channels"*.
* Reference issues: *"Fixes #12"*.
* Fill in the PR template: what/why, how you tested, screenshots for UI changes.
* A maintainer will review; please be patient and open to feedback. Small follow-up
  commits are fine — we squash on merge.

## License of contributions

FerroChat is dual-licensed under MIT OR Apache-2.0. Unless you explicitly state
otherwise, any contribution you intentionally submit is licensed the same way,
without additional terms or conditions.

## Code of conduct

Be kind. See [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md).

---

## วิธีร่วมพัฒนา (ภาษาไทย)

ขอบคุณที่อยากมาช่วยครับ 🙏 มือใหม่ Rust หรือเพิ่งเริ่มทำ open source ก็มาร่วมได้เลย

### ช่วยอะไรได้บ้าง
- 🐛 **แจ้งบั๊ก**: เปิด issue บอกขั้นตอนที่ทำให้เกิดบั๊ก ระบบปฏิบัติการที่ใช้ และแนบภาพหน้าจอ
- 💡 **เสนอฟีเจอร์**: เล่าปัญหาที่เจอก่อน แล้วค่อยบอกไอเดีย
- 📝 **เอกสารและการแปล**: ช่วยแก้ README หรือข้อความในแอป ไทย/อังกฤษ
- 🧑‍💻 **เขียนโค้ด**: เลือก issue ที่ติดป้าย `good first issue` หรือ `help wanted` แล้วคอมเมนต์บอกไว้ก่อนว่ากำลังทำ งานใหญ่ให้คุยแนวทางใน issue ก่อนลงมือ

### เตรียมเครื่อง
1. ติดตั้ง Rust เวอร์ชัน 1.95 ขึ้นไป จาก https://rustup.rs
2. macOS ต้องมี Xcode command-line tools (รัน `xcode-select --install`)
3. รันแอป: `cargo run --release --bin ferrochat`
4. ถ้าจะทดสอบหลายคนบนเครื่องเดียว ให้เปิดเซิร์ฟเวอร์แยกด้วย `cargo run --release --bin ferrochat-server -- 7878 /tmp/ferrochat-dev` แล้วเปิดแอปหลายหน้าต่าง โดยใส่ address เป็น `127.0.0.1:7878`

อ่าน [ARCHITECTURE.md](ARCHITECTURE.md) ก่อน จะรู้ว่าโค้ดแต่ละส่วนอยู่ไฟล์ไหน และมีตัวอย่างการเพิ่มฟีเจอร์ครบทุกขั้น

### ก่อนเปิด Pull Request
```bash
cargo fmt --all
cargo clippy --all-targets -- -D warnings
cargo test --release
```
ถ้าแก้ส่วนหน้าจอ ให้รันเพิ่ม `cargo test --release --bin ferrochat -- --ignored` แล้วแนบภาพหน้าจอก่อน/หลังแก้ใน PR

### หลักสำคัญ
- **เริ่มจาก protocol**: ข้อความที่รับส่งระหว่าง client กับ server ต้องประกาศใน `src/protocol.rs` ที่เดียว
- **เช็คสิทธิ์ที่ server เสมอ**: แค่ซ่อนปุ่มใน UI ไม่พอ ต้องเช็คใน `server.rs` และเขียน test ว่าคนที่ไม่มีสิทธิ์ทำแล้วโดนปฏิเสธ
- **ห้าม block UI thread**: งาน network ให้ทำใน tokio
- **ภาษาไทย**: ถ้าแก้ฟอนต์หรือการจัดวางข้อความ ให้เช็คว่าสระและวรรณยุกต์ยังแสดงถูกต้อง
- **PR ละหนึ่งเรื่อง**: รีวิวได้ง่ายกว่ามาก

เขียน issue, PR หรือคอมเมนต์เป็นภาษาไทยได้เลยครับ 😊
