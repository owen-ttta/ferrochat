# FerroChat 🦀

แอปแชทสไตล์ Discord เขียนด้วย Rust ทั้งหมด (GUI: egui/eframe, เซิร์ฟเวอร์: axum WebSocket + SQLite)

## ฟีเจอร์
- แถบเซิร์ฟเวอร์ (ไอคอนกลม) + ปุ่ม "+" สร้างเซิร์ฟเวอร์
- ห้องแชท (#channels) + สร้างห้องใหม่พร้อม topic
- แชท real-time, จัดกลุ่มข้อความแบบ Discord, avatar สีตามชื่อ, เวลา "Today at 14:32"
- แก้ไข/ลบข้อความของตัวเอง, code block ```...```, ลิงก์, ปุ่ม emoji
- "xxx is typing…", รายชื่อ Online/Offline, ตัวบอกข้อความยังไม่ได้อ่าน
- รองรับภาษาไทย, ประวัติแชทเก็บใน SQLite, ต่อใหม่อัตโนมัติเมื่อหลุด

## วิธีใช้
1. เปิด **FerroChat** จาก Applications/Launchpad
2. ใส่ชื่อ แล้วติ๊ก "เปิดเซิร์ฟเวอร์บนเครื่องนี้" → Log In
3. เพื่อนในวง Wi-Fi เดียวกัน: เอาติ๊กออก แล้วใส่ address ที่แสดงมุมขวาบน (เช่น `192.168.1.10:7878`)

เซิร์ฟเวอร์อย่างเดียว (ไม่มี GUI): `ferrochat-server [port] [db_path]`
ข้อมูลอยู่ที่ `~/Library/Application Support/FerroChat/ferrochat.db`

## Build / ติดตั้งใหม่
```
./install.sh      # build + สร้าง .app + ติดตั้งลง /Applications
cargo test        # ทดสอบเซิร์ฟเวอร์ end-to-end
```
