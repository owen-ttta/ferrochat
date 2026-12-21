use ferrochat::{protocol::*, server};
use futures_util::{SinkExt, StreamExt};
use std::time::Duration;
use tokio_tungstenite::{connect_async, tungstenite::Message, MaybeTlsStream, WebSocketStream};

type Ws = WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>;

async fn send(ws: &mut Ws, m: ClientMsg) {
    ws.send(Message::Text(serde_json::to_string(&m).unwrap())).await.unwrap();
}

async fn recv(ws: &mut Ws) -> ServerMsg {
    loop {
        let m = tokio::time::timeout(Duration::from_secs(3), ws.next()).await.expect("timeout").unwrap().unwrap();
        if let Message::Text(t) = m {
            return serde_json::from_str(&t).unwrap();
        }
    }
}

/// Receive until a message matching `pred` arrives.
async fn until(ws: &mut Ws, pred: impl Fn(&ServerMsg) -> bool) -> ServerMsg {
    loop {
        let m = recv(ws).await;
        if pred(&m) {
            return m;
        }
    }
}

async fn login(url: &str, name: &str) -> (Ws, Vec<ServerInfo>) {
    let (mut ws, _) = connect_async(url).await.unwrap();
    send(&mut ws, ClientMsg::Hello { username: name.into() }).await;
    match recv(&mut ws).await {
        ServerMsg::Welcome { servers, .. } => (ws, servers),
        other => panic!("expected welcome, got {other:?}"),
    }
}

#[tokio::test]
async fn chat_flow() {
    let dir = std::env::temp_dir().join(format!("ferrochat-test-{}", std::process::id()));
    let db = dir.join("t.db");
    let _ = std::fs::remove_file(&db);
    let port = 47000 + (std::process::id() % 1000) as u16;
    let db2 = db.clone();
    tokio::spawn(async move { server::run(([127, 0, 0, 1], port).into(), &db2).await.unwrap() });
    tokio::time::sleep(Duration::from_millis(300)).await;
    let url = format!("ws://127.0.0.1:{port}/ws");

    let (mut a, servers) = login(&url, "alice").await;
    assert_eq!(servers[0].name, "Home");
    let general = servers[0].channels[0].id;
    let (mut b, _) = login(&url, "บ็อบ").await;

    // presence reaches alice
    let p = until(&mut a, |m| matches!(m, ServerMsg::Presence { online } if online.len() == 2)).await;
    println!("{p:?}");

    // alice sends, bob receives (Thai text)
    send(&mut a, ClientMsg::SendMessage { channel_id: general, content: "สวัสดีครับ 🦀".into() }).await;
    let ServerMsg::NewMessage { message } = until(&mut b, |m| matches!(m, ServerMsg::NewMessage { .. })).await else { unreachable!() };
    assert_eq!(message.author, "alice");
    assert_eq!(message.content, "สวัสดีครับ 🦀");

    // bob cannot edit alice's message
    send(&mut b, ClientMsg::EditMessage { message_id: message.id, content: "hacked".into() }).await;
    assert!(matches!(until(&mut b, |m| matches!(m, ServerMsg::Error { .. })).await, ServerMsg::Error { .. }));

    // alice edits
    send(&mut a, ClientMsg::EditMessage { message_id: message.id, content: "edited".into() }).await;
    let ServerMsg::MessageEdited { message: e } = until(&mut b, |m| matches!(m, ServerMsg::MessageEdited { .. })).await else { unreachable!() };
    assert!(e.edited && e.content == "edited");

    // typing is forwarded to others
    send(&mut b, ClientMsg::Typing { channel_id: general }).await;
    until(&mut a, |m| matches!(m, ServerMsg::Typing { username, .. } if username == "บ็อบ")).await;

    // create server + channel
    send(&mut b, ClientMsg::CreateServer { name: "Rust TH".into() }).await;
    let ServerMsg::ServerCreated { server: s } = until(&mut a, |m| matches!(m, ServerMsg::ServerCreated { .. })).await else { unreachable!() };
    send(&mut b, ClientMsg::CreateChannel { server_id: s.id, name: "Help Me".into(), topic: "ask".into() }).await;
    let ServerMsg::ChannelCreated { channel } = until(&mut a, |m| matches!(m, ServerMsg::ChannelCreated { .. })).await else { unreachable!() };
    assert_eq!(channel.name, "help-me");

    // history persists for a new client
    drop(b);
    let (mut c, servers) = login(&url, "carol").await;
    assert_eq!(servers.len(), 2);
    send(&mut c, ClientMsg::FetchHistory { channel_id: general }).await;
    let ServerMsg::History { messages, .. } = until(&mut c, |m| matches!(m, ServerMsg::History { .. })).await else { unreachable!() };
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].content, "edited");

    // alice deletes
    send(&mut a, ClientMsg::DeleteMessage { message_id: message.id }).await;
    until(&mut c, |m| matches!(m, ServerMsg::MessageDeleted { .. })).await;
    let _ = std::fs::remove_dir_all(&dir);
}
