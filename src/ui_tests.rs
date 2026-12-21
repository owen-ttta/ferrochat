//! Headless UI test: runs the real app against a real server, renders PNG screenshots.
//! Run with: SNAP_DIR=/some/dir cargo test --release ui_screenshots -- --ignored --nocapture

use crate::app::{App, AuthMode, Modal, Screen, SettingsTab};
use crate::FerroChat;
use base64::Engine as _;
use eframe::egui;
use egui_kittest::Harness;
use ferrochat::protocol::*;
use futures_util::{SinkExt, StreamExt};
use std::time::{Duration, Instant};
use tokio_tungstenite::tungstenite::Message;

type Ws = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn bot(url: &str, name: &str) -> (Ws, UserInfo, Vec<ServerInfo>) {
    let (mut ws, _) = tokio_tungstenite::connect_async(url).await.unwrap();
    let reg = ClientMsg::Register { username: name.into(), password: "secret123".into(), email: String::new() };
    ws.send(Message::Text(serde_json::to_string(&reg).unwrap())).await.unwrap();
    let mut me = None;
    loop {
        if let Some(Ok(Message::Text(t))) = ws.next().await {
            match serde_json::from_str::<ServerMsg>(&t).unwrap() {
                ServerMsg::AuthOk { me: m, .. } => me = Some(m),
                ServerMsg::Ready { servers, .. } => return (ws, me.unwrap(), servers),
                ServerMsg::AuthError { message } => panic!("{message}"),
                _ => {}
            }
        }
    }
}

async fn tx(ws: &mut Ws, m: ClientMsg) {
    ws.send(Message::Text(serde_json::to_string(&m).unwrap())).await.unwrap();
    tokio::time::sleep(Duration::from_millis(30)).await;
}

fn pump(h: &mut Harness<'_, FerroChat>, secs: f32, until: impl Fn(&App) -> bool) {
    let start = Instant::now();
    while start.elapsed().as_secs_f32() < secs {
        h.step();
        if until(&h.state().0) {
            for _ in 0..4 {
                h.step();
                std::thread::sleep(Duration::from_millis(30));
            }
            return;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
}

fn save(h: &mut Harness<'_, FerroChat>, name: &str) {
    let dir = std::env::var("SNAP_DIR").unwrap_or_else(|_| std::env::temp_dir().to_string_lossy().into());
    let img = h.render().expect("render");
    let path = format!("{dir}/{name}.png");
    img.save(&path).unwrap();
    println!("saved {path}");
}

#[test]
#[ignore]
fn ui_screenshots() {
    let dir = std::env::temp_dir().join(format!("ferrochat-ui-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let port = 48000 + (std::process::id() % 1000) as u16;
    let url = format!("ws://127.0.0.1:{port}/ws");

    // server + scripted users on their own runtime
    let rt = tokio::runtime::Runtime::new().unwrap();
    let d2 = dir.clone();
    rt.spawn(async move { ferrochat::server::run(([127, 0, 0, 1], port).into(), &d2).await.unwrap() });
    std::thread::sleep(Duration::from_millis(400));
    let (mut owner, owner_me, servers) = rt.block_on(bot(&url, "somchai"));
    let home = servers[0].clone();
    let general = home.channels.iter().find(|c| c.name == "general").unwrap().id;
    let voice_ch = home.channels.iter().find(|c| c.kind == ChannelKind::Voice).unwrap().id;
    let (mut nok, nok_me, _) = rt.block_on(bot(&url, "nok"));

    // the GUI user
    let mut h = Harness::builder().with_size(egui::vec2(1320.0, 820.0)).wgpu().build_eframe(|cc| {
        // eframe adds this automatically in the real app
        cc.egui_ctx.add_font_provider(std::sync::Arc::new(egui_system_font_provider::SystemFontProvider::new()));
        crate::setup_fonts(&cc.egui_ctx);
        crate::setup_style(&cc.egui_ctx);
        egui_extras::install_image_loaders(&cc.egui_ctx);
        FerroChat(App::new(cc))
    });
    {
        let app = &mut h.state_mut().0;
        app.address = format!("127.0.0.1:{port}");
        app.auth_mode = AuthMode::Register;
        app.username = "ploy".into();
        app.email = "ploy@example.com".into();
    }
    pump(&mut h, 1.0, |_| false);
    save(&mut h, "01_register");

    {
        let ctx = h.ctx.clone();
        let app = &mut h.state_mut().0;
        app.password = "secret123".into();
        app.password2 = "secret123".into();
        app.submit_auth(&ctx);
    }
    pump(&mut h, 8.0, |a| a.screen == Screen::Main);
    let me_id = h.state().0.my_id();
    assert!(me_id > 0, "GUI user logged in");

    // conversation from the bots
    rt.block_on(async {
        tx(
            &mut owner,
            ClientMsg::UpdateProfile {
                display_name: "สมชาย".into(),
                about: "Rustacean 🦀 จากโคราช".into(),
                custom_status: "กำลังเขียน Rust".into(),
                color: 0x5865F2,
            },
        )
        .await;
        tx(
            &mut nok,
            ClientMsg::UpdateProfile {
                display_name: "Nok".into(),
                about: "".into(),
                custom_status: "☕ coffee time".into(),
                color: 0xEB459E,
            },
        )
        .await;
        tx(
            &mut owner,
            ClientMsg::SendMessage {
                channel_id: general,
                content: "สวัสดีทุกคน! ยินดีต้อนรับสู่ **Kora** 🎉".into(),
                reply_to: None,
                attachment: None,
            },
        )
        .await;
        tx(
            &mut owner,
            ClientMsg::SendMessage {
                channel_id: general,
                content: "ลองพิมพ์ *ตัวเอียง*, ~~ขีดฆ่า~~, `inline code` หรือ link https://www.rust-lang.org ได้นะ".into(),
                reply_to: None,
                attachment: None,
            },
        )
        .await;
        tx(
            &mut nok,
            ClientMsg::SendMessage {
                channel_id: general,
                content: "@ploy มาเข้าห้องเสียงกัน 🔊".into(),
                reply_to: None,
                attachment: None,
            },
        )
        .await;
        tx(
            &mut nok,
            ClientMsg::SendMessage {
                channel_id: general,
                content: "```rust\nfn main() {\n    println!(\"สวัสดี ชาวโลก\");\n}\n```".into(),
                reply_to: None,
                attachment: None,
            },
        )
        .await;
        // a small generated PNG attachment
        let mut png = std::io::Cursor::new(Vec::new());
        let img = image::RgbaImage::from_fn(240, 140, |x, y| {
            image::Rgba([(x as u8).wrapping_mul(1), (y * 2) as u8, 160, 255])
        });
        img.write_to(&mut png, image::ImageFormat::Png).unwrap();
        tx(
            &mut owner,
            ClientMsg::SendMessage {
                channel_id: general,
                content: "ภาพจากทริปที่แล้ว 📷".into(),
                reply_to: None,
                attachment: Some(NewAttachment {
                    filename: "trip.png".into(),
                    data: base64::engine::general_purpose::STANDARD.encode(png.into_inner()),
                }),
            },
        )
        .await;
        tx(&mut owner, ClientMsg::SetStatus { status: Status::Idle }).await;
        tx(&mut owner, ClientMsg::VoiceJoin { channel_id: voice_ch }).await;
        tx(&mut nok, ClientMsg::VoiceJoin { channel_id: voice_ch }).await;
        tx(&mut nok, ClientMsg::VoiceState { muted: true, deafened: false }).await;
    });
    pump(&mut h, 3.0, |a| a.messages.get(&general).is_some_and(|m| m.list.len() >= 5));
    // reactions + reply (needs message ids)
    let ids: Vec<i64> = h.state().0.messages[&general].list.iter().map(|m| m.id).collect();
    rt.block_on(async {
        tx(&mut nok, ClientMsg::React { message_id: ids[0], emoji: "🔥".into() }).await;
        tx(&mut owner, ClientMsg::React { message_id: ids[0], emoji: "🔥".into() }).await;
        tx(&mut nok, ClientMsg::React { message_id: ids[0], emoji: "🦀".into() }).await;
        tx(&mut owner, ClientMsg::SetPinned { message_id: ids[0], pinned: true }).await;
        tx(
            &mut owner,
            ClientMsg::SendMessage {
                channel_id: general,
                content: "เห็นด้วย 👍".into(),
                reply_to: Some(ids[2]),
                attachment: None,
            },
        )
        .await;
        tx(&mut nok, ClientMsg::Typing { channel_id: general }).await;
    });
    pump(&mut h, 3.0, |_| false);
    {
        let app = &mut h.state_mut().0;
        app.input = "กำลังพิมพ์ข้อความภาษาไทย ที่นี่ ปั้น ที่ น้ำ".into();
    }
    pump(&mut h, 2.0, |_| false);
    save(&mut h, "02_server_chat");

    // DM view
    rt.block_on(async {
        tx(&mut nok, ClientMsg::OpenDm { user_id: me_id }).await;
    });
    pump(&mut h, 2.0, |a| !a.dms.is_empty());
    let dm = h.state().0.dms[0].channel_id;
    rt.block_on(async {
        tx(
            &mut nok,
            ClientMsg::SendMessage {
                channel_id: dm,
                content: "แอบมาคุยส่วนตัว 🤫 ว่างไหม?".into(),
                reply_to: None,
                attachment: None,
            },
        )
        .await;
    });
    pump(&mut h, 1.0, |_| false);
    h.state_mut().0.open_channel(dm);
    pump(&mut h, 2.0, |a| a.messages.get(&dm).is_some_and(|m| !m.list.is_empty()));
    save(&mut h, "03_dm");

    // profile popup + settings modal
    h.state_mut().0.open_channel(general);
    pump(&mut h, 1.5, |_| false);
    h.state_mut().0.profile_popup = Some((owner_me.id, egui::pos2(700.0, 120.0)));
    pump(&mut h, 1.0, |_| false);
    save(&mut h, "04_profile");
    {
        let app = &mut h.state_mut().0;
        app.profile_popup = None;
        app.modal = Some(Modal::Settings {
            tab: SettingsTab::Profile,
            display_name: "Ploy".into(),
            about: "".into(),
            custom_status: "".into(),
            color: 0xE56B2F,
            email: "ploy@example.com".into(),
            email_pw: String::new(),
            old_pw: String::new(),
            new_pw: String::new(),
        });
    }
    pump(&mut h, 1.0, |_| false);
    save(&mut h, "05_settings");

    // voice connected (UI state only; no real audio devices in tests) + pinned messages
    {
        let app = &mut h.state_mut().0;
        app.modal = None;
        app.voice_channel = Some(voice_ch);
        app.send(ClientMsg::VoiceJoin { channel_id: voice_ch });
        app.send(ClientMsg::FetchPins { channel_id: general });
        app.pins = Some((general, vec![]));
    }
    pump(&mut h, 2.0, |a| a.pins.as_ref().is_some_and(|p| !p.1.is_empty()));
    save(&mut h, "06_voice_pins");

    // reaction picker + server menu
    {
        let app = &mut h.state_mut().0;
        app.pins = None;
        app.emoji_picker = Some(crate::app::EmojiTarget::Reaction(ids[0]));
        app.emoji_pos = egui::pos2(370.0, 560.0);
        app.server_menu_open = true;
    }
    pump(&mut h, 1.0, |_| false);
    save(&mut h, "07_emoji_menu");
    let _ = nok_me;
    let _ = std::fs::remove_dir_all(&dir);
}

/// Every symbol the UI draws must exist in some installed font (otherwise it shows as a box).
#[test]
#[ignore]
fn all_ui_glyphs_exist() {
    let mut h = Harness::builder().with_size(egui::vec2(400.0, 300.0)).build_eframe(|cc| {
        cc.egui_ctx.add_font_provider(std::sync::Arc::new(egui_system_font_provider::SystemFontProvider::new()));
        crate::setup_fonts(&cc.egui_ctx);
        crate::FerroChat(App::new(cc))
    });
    h.step();
    let mut used = String::new();
    for f in ["src/ui.rs", "src/theme.rs", "src/markdown.rs", "src/app.rs"] {
        used.push_str(&std::fs::read_to_string(f).unwrap());
    }
    let mut chars: Vec<char> = used
        .chars()
        .filter(|c| (*c as u32) > 127 && !(0x0E00..=0x0E7F).contains(&(*c as u32)) && !"—…\u{fe0f}".contains(*c))
        .collect();
    chars.sort();
    chars.dedup();
    let missing: Vec<char> = chars
        .into_iter()
        .filter(|c| !h.ctx.fonts_mut(|f| f.has_glyph(&egui::FontId::proportional(14.0), *c)))
        .collect();
    assert!(
        missing.is_empty(),
        "missing glyphs: {:?}",
        missing.iter().map(|c| format!("{c} U+{:04X}", *c as u32)).collect::<Vec<_>>()
    );
}
