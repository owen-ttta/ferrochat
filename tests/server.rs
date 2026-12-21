#![allow(clippy::unused_unit)] // `expect!(.. => ())` reads better in tests
use base64::Engine as _;
use ferrochat::{protocol::*, server};
use futures_util::{SinkExt, StreamExt};
use std::time::Duration;
use tokio_tungstenite::{connect_async, tungstenite::Message, MaybeTlsStream, WebSocketStream};

type Ws = WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>;

struct Client {
    ws: Ws,
    me: UserInfo,
    servers: Vec<ServerInfo>,
}

async fn send(ws: &mut Ws, m: ClientMsg) {
    ws.send(Message::Text(serde_json::to_string(&m).unwrap())).await.unwrap();
}

async fn recv_any(ws: &mut Ws) -> Message {
    tokio::time::timeout(Duration::from_secs(5), ws.next()).await.expect("timeout").unwrap().unwrap()
}

/// Receive JSON messages until one matches `pred` (binary frames are skipped).
async fn until(ws: &mut Ws, pred: impl Fn(&ServerMsg) -> bool) -> ServerMsg {
    loop {
        if let Message::Text(t) = recv_any(ws).await {
            let m: ServerMsg = serde_json::from_str(&t).unwrap();
            if pred(&m) {
                return m;
            }
        }
    }
}

async fn auth(url: &str, msg: ClientMsg) -> Result<Client, String> {
    let (mut ws, _) = connect_async(url).await.unwrap();
    send(&mut ws, msg).await;
    let me = match until(&mut ws, |m| matches!(m, ServerMsg::AuthOk { .. } | ServerMsg::AuthError { .. })).await {
        ServerMsg::AuthOk { me, .. } => me,
        ServerMsg::AuthError { message } => return Err(message),
        _ => unreachable!(),
    };
    let ServerMsg::Ready { servers, .. } = until(&mut ws, |m| matches!(m, ServerMsg::Ready { .. })).await else {
        unreachable!()
    };
    Ok(Client { ws, me, servers })
}

async fn register(url: &str, name: &str) -> Client {
    auth(url, ClientMsg::Register { username: name.into(), password: "secret123".into(), email: String::new() })
        .await
        .unwrap()
}

async fn next_json(ws: &mut Ws) -> ServerMsg {
    loop {
        if let Message::Text(t) = recv_any(ws).await {
            return serde_json::from_str(&t).unwrap();
        }
    }
}

/// Wait for a message matching the pattern (and optional guard), skipping others.
macro_rules! expect {
    ($ws:expr, $pat:pat $(if $guard:expr)? => $out:expr) => {
        loop {
            #[allow(unused_variables)]
            match next_json($ws).await {
                $pat $(if $guard)? => break $out,
                _ => continue,
            }
        }
    };
}

#[tokio::test]
async fn full_feature_flow() {
    let dir = std::env::temp_dir().join(format!("ferrochat-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let port = 47000 + (std::process::id() % 1000) as u16;
    let d2 = dir.clone();
    tokio::spawn(async move { server::run(([127, 0, 0, 1], port).into(), &d2).await.unwrap() });
    tokio::time::sleep(Duration::from_millis(400)).await;
    let url = format!("ws://127.0.0.1:{port}/ws");
    let http = format!("http://127.0.0.1:{port}");

    // ---------- accounts
    let mut a = register(&url, "alice").await;
    assert_eq!(a.servers.len(), 1, "first user creates Home");
    let home = a.servers[0].clone();
    assert_eq!(home.owner_id, a.me.id);
    let general = home.channels.iter().find(|c| c.name == "general").unwrap().id;
    let voice_ch = home.channels.iter().find(|c| c.kind == ChannelKind::Voice).unwrap().id;

    let mut b = register(&url, "บ็อบ").await;
    assert_eq!(b.servers[0].id, home.id, "later users auto-join Home");
    assert!(
        auth(
            &url,
            ClientMsg::Register { username: "ALICE".into(), password: "whatever1".into(), email: String::new() }
        )
        .await
        .is_err(),
        "usernames are case-insensitive unique"
    );
    assert!(auth(&url, ClientMsg::Login { username: "alice".into(), password: "wrong-pass".into() }).await.is_err());
    assert!(auth(
        &url,
        ClientMsg::Register { username: "x y".into(), password: "secret123".into(), email: String::new() }
    )
    .await
    .is_err());
    assert!(auth(&url, ClientMsg::Resume { token: "nope".into() }).await.is_err());

    // ---------- messaging + Thai + attachment
    let png = base64::engine::general_purpose::STANDARD.encode(b"\x89PNG fake image bytes");
    send(
        &mut a.ws,
        ClientMsg::SendMessage {
            channel_id: general,
            content: "สวัสดีครับ @บ็อบ 🦀".into(),
            reply_to: None,
            attachment: Some(NewAttachment { filename: "pic.png".into(), data: png }),
        },
    )
    .await;
    let m1 = expect!(&mut b.ws, ServerMsg::NewMessage { message } => message);
    assert_eq!(m1.author_id, a.me.id);
    assert_eq!(m1.content, "สวัสดีครับ @บ็อบ 🦀");
    let att = m1.attachment.clone().unwrap();
    assert!(att.is_image());
    let body = reqwest_get(&att.url(&http)).await;
    assert_eq!(body, b"\x89PNG fake image bytes");

    // reply
    send(
        &mut b.ws,
        ClientMsg::SendMessage {
            channel_id: general,
            content: "ตอบกลับ".into(),
            reply_to: Some(m1.id),
            attachment: None,
        },
    )
    .await;
    let m2 = expect!(&mut a.ws, ServerMsg::NewMessage { message } if message.author_id == b.me.id => message);
    assert_eq!(m2.reply_to.as_ref().unwrap().id, m1.id);

    // reactions toggle
    send(&mut b.ws, ClientMsg::React { message_id: m1.id, emoji: "🔥".into() }).await;
    let u = expect!(&mut a.ws, ServerMsg::MessageUpdated { message } => message);
    assert_eq!(u.reactions, vec![Reaction { emoji: "🔥".into(), user_ids: vec![b.me.id] }]);
    send(&mut b.ws, ClientMsg::React { message_id: m1.id, emoji: "🔥".into() }).await;
    let u = expect!(&mut a.ws, ServerMsg::MessageUpdated { message } => message);
    assert!(u.reactions.is_empty());

    // permissions: member can't edit others / pin / create channel
    send(&mut b.ws, ClientMsg::EditMessage { message_id: m1.id, content: "hacked".into() }).await;
    expect!(&mut b.ws, ServerMsg::Error { .. } => ());
    send(&mut b.ws, ClientMsg::SetPinned { message_id: m1.id, pinned: true }).await;
    expect!(&mut b.ws, ServerMsg::Error { .. } => ());
    send(
        &mut b.ws,
        ClientMsg::CreateChannel { server_id: home.id, name: "x".into(), topic: "".into(), kind: ChannelKind::Text },
    )
    .await;
    expect!(&mut b.ws, ServerMsg::Error { .. } => ());

    // owner pins; pins list
    send(&mut a.ws, ClientMsg::SetPinned { message_id: m1.id, pinned: true }).await;
    let p = expect!(&mut b.ws, ServerMsg::MessageUpdated { message } => message);
    assert!(p.pinned);
    send(&mut b.ws, ClientMsg::FetchPins { channel_id: general }).await;
    let pins = expect!(&mut b.ws, ServerMsg::Pins { messages, .. } => messages);
    assert_eq!(pins.len(), 1);

    // search
    send(&mut b.ws, ClientMsg::Search { server_id: Some(home.id), channel_id: None, query: "สวัสดี".into() }).await;
    let res = expect!(&mut b.ws, ServerMsg::SearchResults { messages, .. } => messages);
    assert_eq!(res.len(), 1);

    // promote bob -> admin, then bob can create channels
    send(&mut a.ws, ClientMsg::SetRole { server_id: home.id, user_id: b.me.id, role: Role::Admin }).await;
    let s = expect!(&mut b.ws, ServerMsg::ServerUpdated { server } => server);
    assert_eq!(s.members.iter().find(|m| m.user_id == b.me.id).unwrap().role, Role::Admin);
    send(
        &mut b.ws,
        ClientMsg::CreateChannel {
            server_id: home.id,
            name: "Help Me".into(),
            topic: "".into(),
            kind: ChannelKind::Text,
        },
    )
    .await;
    // (times out if the channel never appears; name is normalised to "help-me")
    expect!(&mut a.ws, ServerMsg::ServerUpdated { server } if server.channels.iter().any(|c| c.name == "help-me") => ());
    // admin can't kick the owner
    send(&mut b.ws, ClientMsg::Kick { server_id: home.id, user_id: a.me.id }).await;
    expect!(&mut b.ws, ServerMsg::Error { .. } => ());

    // ---------- invites, kick, ban
    send(&mut a.ws, ClientMsg::CreateServer { name: "Rust TH".into() }).await;
    let rust = expect!(&mut a.ws, ServerMsg::ServerUpdated { server } if server.name == "Rust TH" => server);
    let mut c = register(&url, "carol").await;
    send(&mut a.ws, ClientMsg::CreateInvite { server_id: rust.id }).await;
    let code = expect!(&mut a.ws, ServerMsg::InviteCreated { code, .. } => code);
    send(&mut c.ws, ClientMsg::JoinInvite { code: code.clone() }).await;
    let s = expect!(&mut c.ws, ServerMsg::ServerUpdated { server } => server);
    assert_eq!(s.id, rust.id);
    send(&mut a.ws, ClientMsg::Kick { server_id: rust.id, user_id: c.me.id }).await;
    expect!(&mut c.ws, ServerMsg::ServerRemoved { .. } => ());
    send(&mut c.ws, ClientMsg::JoinInvite { code: code.clone() }).await;
    expect!(&mut c.ws, ServerMsg::ServerUpdated { .. } => ());
    send(&mut a.ws, ClientMsg::Ban { server_id: rust.id, user_id: c.me.id }).await;
    expect!(&mut c.ws, ServerMsg::ServerRemoved { .. } => ());
    send(&mut c.ws, ClientMsg::JoinInvite { code }).await;
    let e = expect!(&mut c.ws, ServerMsg::Error { message } => message);
    assert!(e.contains("banned"));
    // carol can't read Rust TH anymore
    let rust_general = rust.channels[0].id;
    send(&mut c.ws, ClientMsg::FetchHistory { channel_id: rust_general, before: None }).await;
    expect!(&mut c.ws, ServerMsg::Error { .. } => ());

    // ---------- DMs (only the two participants receive them)
    send(&mut c.ws, ClientMsg::OpenDm { user_id: a.me.id }).await;
    let dm = expect!(&mut c.ws, ServerMsg::DmOpened { dm, focus: true } => dm);
    expect!(&mut a.ws, ServerMsg::DmOpened { .. } => ());
    send(
        &mut c.ws,
        ClientMsg::SendMessage { channel_id: dm.channel_id, content: "psst".into(), reply_to: None, attachment: None },
    )
    .await;
    let got = expect!(&mut a.ws, ServerMsg::NewMessage { message } if message.channel_id == dm.channel_id => message);
    assert_eq!(got.channel_id, dm.channel_id);
    send(&mut b.ws, ClientMsg::FetchHistory { channel_id: dm.channel_id, before: None }).await;
    expect!(&mut b.ws, ServerMsg::Error { .. } => ());
    // opening again reuses the same DM
    send(&mut a.ws, ClientMsg::OpenDm { user_id: c.me.id }).await;
    let again = expect!(&mut a.ws, ServerMsg::DmOpened { dm, focus: true } => dm);
    assert_eq!(again.channel_id, dm.channel_id);

    // ---------- pagination
    for i in 0..60 {
        send(
            &mut a.ws,
            ClientMsg::SendMessage {
                channel_id: general,
                content: format!("msg {i}"),
                reply_to: None,
                attachment: None,
            },
        )
        .await;
    }
    for _ in 0..60 {
        expect!(&mut a.ws, ServerMsg::NewMessage { .. } => ());
    }
    send(&mut a.ws, ClientMsg::FetchHistory { channel_id: general, before: None }).await;
    let (page1, more) = expect!(&mut a.ws, ServerMsg::History { messages, has_more, .. } => (messages, has_more));
    assert_eq!(page1.len(), HISTORY_PAGE as usize);
    assert!(more);
    send(&mut a.ws, ClientMsg::FetchHistory { channel_id: general, before: Some(page1[0].id) }).await;
    let (page2, more2) = expect!(&mut a.ws, ServerMsg::History { messages, has_more, .. } => (messages, has_more));
    assert_eq!(page2.len(), 12);
    assert!(!more2);

    // ---------- profile & presence
    send(
        &mut b.ws,
        ClientMsg::UpdateProfile {
            display_name: "Bob 🎸".into(),
            about: "hi".into(),
            custom_status: "coding".into(),
            color: 0x3BA55D,
        },
    )
    .await;
    let u = expect!(&mut a.ws, ServerMsg::UserUpdated { user } if user.id == b.me.id => user);
    assert_eq!(u.display_name, "Bob 🎸");
    send(&mut b.ws, ClientMsg::SetStatus { status: Status::Dnd }).await;
    let st = expect!(&mut a.ws, ServerMsg::Presence { user_id, status } if user_id == b.me.id => status);
    assert_eq!(st, Status::Dnd);
    send(&mut b.ws, ClientMsg::SetStatus { status: Status::Invisible }).await;
    let st = expect!(&mut a.ws, ServerMsg::Presence { user_id, status } if user_id == b.me.id => status);
    assert_eq!(st, Status::Offline, "invisible looks offline to others");
    send(&mut b.ws, ClientMsg::ChangePassword { old: "bad".into(), new: "newpass1".into() }).await;
    expect!(&mut b.ws, ServerMsg::Error { .. } => ());
    send(&mut b.ws, ClientMsg::ChangePassword { old: "secret123".into(), new: "newpass1".into() }).await;
    expect!(&mut b.ws, ServerMsg::Info { .. } => ());
    assert!(auth(&url, ClientMsg::Login { username: "บ็อบ".into(), password: "newpass1".into() }).await.is_ok());

    // ---------- email & forgot-password OTP reset
    send(&mut b.ws, ClientMsg::UpdateEmail { email: "bob@example.com".into(), password: "wrong".into() }).await;
    expect!(&mut b.ws, ServerMsg::Error { .. } => ());
    send(&mut b.ws, ClientMsg::UpdateEmail { email: "bob@example.com".into(), password: "newpass1".into() }).await;
    let updated_email = expect!(&mut b.ws, ServerMsg::EmailUpdated { email } => email);
    assert_eq!(updated_email, "bob@example.com");

    let otp_file = dir.join("test_otp.txt");
    std::env::set_var("FERROCHAT_TEST_OTP_FILE", &otp_file);
    let (mut rws, _) = connect_async(&url).await.unwrap();
    send(&mut rws, ClientMsg::RequestPasswordReset { identifier: "bob@example.com".into() }).await;
    expect!(&mut rws, ServerMsg::PasswordResetSent { .. } => ());
    let otp_raw = std::fs::read_to_string(&otp_file).unwrap();
    let (sent_to, otp_code) = otp_raw.split_once('|').unwrap();
    assert_eq!(sent_to, "bob@example.com");
    assert_eq!(otp_code.len(), 6);
    // wrong OTP fails
    send(
        &mut rws,
        ClientMsg::ResetPassword {
            identifier: "bob@example.com".into(),
            code: "000000".into(),
            new_password: "resetpass1".into(),
        },
    )
    .await;
    if otp_code != "000000" {
        expect!(&mut rws, ServerMsg::AuthError { .. } => ());
    }
    // valid OTP resets password
    send(
        &mut rws,
        ClientMsg::ResetPassword {
            identifier: "bob@example.com".into(),
            code: otp_code.into(),
            new_password: "resetpass1".into(),
        },
    )
    .await;
    expect!(&mut rws, ServerMsg::PasswordResetOk { .. } => ());
    std::env::remove_var("FERROCHAT_TEST_OTP_FILE");
    assert!(auth(&url, ClientMsg::Login { username: "บ็อบ".into(), password: "newpass1".into() }).await.is_err());
    assert!(auth(&url, ClientMsg::Login { username: "บ็อบ".into(), password: "resetpass1".into() }).await.is_ok());

    // ---------- voice relay
    send(&mut a.ws, ClientMsg::VoiceJoin { channel_id: voice_ch }).await;
    send(&mut b.ws, ClientMsg::VoiceJoin { channel_id: voice_ch }).await;
    expect!(&mut a.ws, ServerMsg::VoiceStates { voice } if voice.iter().any(|(c, v)| *c == voice_ch && v.len() == 2) => ());
    let pcm: Vec<u8> = (0..VOICE_FRAME as i16).flat_map(|s| (s * 50).to_le_bytes()).collect();
    b.ws.send(Message::Binary(pcm.clone())).await.unwrap();
    let frame = loop {
        if let Message::Binary(f) = recv_any(&mut a.ws).await {
            break f;
        }
    };
    assert_eq!(i64::from_le_bytes(frame[..8].try_into().unwrap()), b.me.id);
    assert_eq!(&frame[8..], &pcm[..]);
    // muted users are not relayed
    send(&mut b.ws, ClientMsg::VoiceState { muted: true, deafened: false }).await;
    expect!(&mut a.ws, ServerMsg::VoiceStates { voice } if voice.iter().any(|(c, v)| *c == voice_ch && v.iter().any(|x| x.muted)) => ());
    b.ws.send(Message::Binary(pcm.clone())).await.unwrap();
    send(&mut b.ws, ClientMsg::Typing { channel_id: general }).await;
    loop {
        match recv_any(&mut a.ws).await {
            Message::Binary(_) => panic!("muted audio was relayed"),
            Message::Text(t) if t.contains("\"Typing\"") => break,
            _ => {}
        }
    }

    // ---------- delete server (owner only)
    send(&mut b.ws, ClientMsg::DeleteServer { server_id: home.id }).await;
    expect!(&mut b.ws, ServerMsg::Error { .. } => ());
    send(&mut a.ws, ClientMsg::DeleteServer { server_id: rust.id }).await;
    expect!(&mut a.ws, ServerMsg::ServerRemoved { server_id } if server_id == rust.id => ());

    let _ = std::fs::remove_dir_all(&dir);
}

async fn reqwest_get(url: &str) -> Vec<u8> {
    // tiny HTTP/1.1 GET without extra deps
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let rest = url.strip_prefix("http://").unwrap();
    let (host, path) = rest.split_once('/').unwrap();
    let mut s = tokio::net::TcpStream::connect(host).await.unwrap();
    s.write_all(format!("GET /{path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n").as_bytes()).await.unwrap();
    let mut buf = vec![];
    s.read_to_end(&mut buf).await.unwrap();
    let pos = buf.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    assert!(buf.starts_with(b"HTTP/1.1 200"), "{}", String::from_utf8_lossy(&buf[..pos]));
    buf[pos + 4..].to_vec()
}
