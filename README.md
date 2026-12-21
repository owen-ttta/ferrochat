# FerroChat 🦀

แอปแชทสไตล์ Discord เขียนด้วย Rust ทั้งหมด
(GUI: egui/eframe 0.38 · เซิร์ฟเวอร์: axum WebSocket + SQLite · เสียง: cpal)

## ฟีเจอร์
| หมวด | รายละเอียด |
|---|---|
| บัญชี | สมัคร/ล็อกอินด้วยรหัสผ่าน (argon2), จำการล็อกอิน, เปลี่ยนรหัสผ่าน |
| เซิร์ฟเวอร์ | สร้าง/เปลี่ยนชื่อ/ลบ, ชวนเพื่อนด้วย invite code, ออกจากเซิร์ฟเวอร์ |
| สิทธิ์ | Owner / Admin / Member, เตะ (kick), แบน (ban), แต่งตั้ง Admin |
| ห้อง | Text + Voice channels, สร้าง/แก้ไข/ลบ (คลิกขวาที่ห้อง), topic |
| ข้อความ | Markdown (**ตัวหนา** *เอียง* ~~ขีดฆ่า~~ `code` ```บล็อก``` > quote), ลิงก์, @mention (+@everyone), ตอบกลับ (reply), แก้ไข/ลบ, ปักหมุด, ค้นหา, โหลดข้อความเก่า |
| อีโมจิ | Emoji picker, reaction บนข้อความ (สี) |
| ไฟล์ | แนบไฟล์/รูป (ปุ่ม ⊕ หรือลากวาง) สูงสุด 10 MB, รูปแสดงในแชท |
| DM | ข้อความส่วนตัว 1:1, หน้า People รวมผู้ใช้ทั้งหมด |
| เสียง | ห้องเสียงแบบ real-time, Mute/Deafen, วงสีเขียวตอนพูด |
| สถานะ | Online / Idle / Do Not Disturb / Invisible, custom status, โปรไฟล์ + สี |
| แจ้งเตือน | แจ้งเตือน macOS เมื่อมี DM หรือมีคน @ถึงเรา, ตัวเลขแจ้งเตือนแดง, จุดยังไม่อ่าน |
| ภาษาไทย | ฟอนต์ Thonburi + text shaping ถูกต้อง (สระ/วรรณยุกต์ไม่ทับกัน) |

## วิธีใช้
1. เปิด **FerroChat** จาก Applications/Launchpad
2. เครื่องที่เป็นเซิร์ฟเวอร์: ติ๊ก "เปิดเซิร์ฟเวอร์บนเครื่องนี้" → Register (คนแรกจะเป็นเจ้าของเซิร์ฟเวอร์ "Home")
3. เพื่อนใน Wi-Fi/LAN เดียวกัน: เอาติ๊กออก ใส่ address ที่แสดงมุมขวาบน (เช่น `192.168.1.10:7878`) แล้ว Register
4. ทุกคนที่สมัครจะเข้า "Home" อัตโนมัติ — เซิร์ฟเวอร์อื่นเข้าได้ด้วย invite code (เมนู ⌄ ที่ชื่อเซิร์ฟเวอร์ → Invite People)
5. ห้องเสียง: คลิกห้อง 🔊 → ครั้งแรก macOS จะขอสิทธิ์ไมค์ → Allow (แนะนำใส่หูฟัง)

เซิร์ฟเวอร์อย่างเดียว (ไม่มี GUI): `ferrochat-server [port] [data_dir]`
ข้อมูลอยู่ที่ `~/Library/Application Support/FerroChat/` (`ferrochat-v2.db` + โฟลเดอร์ `files/`)

## Build / ทดสอบ
```
./install.sh                                    # build + สร้าง .app + ติดตั้งลง /Applications
cargo test --release                            # server end-to-end + markdown
cargo test --release --bin ferrochat -- --ignored   # UI: render screenshots (SNAP_DIR=...) + ตรวจว่าทุก glyph มีฟอนต์
```

## ยังไม่มี
วิดีโอคอล / แชร์หน้าจอ, เข้ารหัสการเชื่อมต่อ (ใช้ใน LAN หรือหลัง VPN/reverse proxy ที่มี TLS), group DM, ระบบเพื่อน (friend request)
