//! Client-side networking: a background task that keeps a WebSocket
//! connection alive (auto-reconnect) and bridges it to the UI thread.

use ferrochat::protocol::{ClientMsg, ServerMsg};
use futures_util::{SinkExt, StreamExt};
use std::sync::mpsc as std_mpsc;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;

pub enum NetEvent {
    Connected,
    Msg(ServerMsg),
    Disconnected(String),
}

pub struct NetClient {
    tx: mpsc::UnboundedSender<ClientMsg>,
    pub rx: std_mpsc::Receiver<NetEvent>,
    task: tokio::task::JoinHandle<()>,
}

impl NetClient {
    pub fn start(
        rt: &tokio::runtime::Runtime,
        url: String,
        username: String,
        ctx: eframe::egui::Context,
    ) -> Self {
        let (tx, mut out_rx) = mpsc::unbounded_channel::<ClientMsg>();
        let (ev_tx, rx) = std_mpsc::channel::<NetEvent>();

        let task = rt.spawn(async move {
            let mut backoff = 1u64;
            loop {
                match tokio_tungstenite::connect_async(url.as_str()).await {
                    Ok((ws, _)) => {
                        backoff = 1;
                        let (mut sink, mut stream) = ws.split();
                        let hello = ClientMsg::Hello { username: username.clone() };
                        if sink
                            .send(Message::Text(serde_json::to_string(&hello).unwrap()))
                            .await
                            .is_err()
                        {
                            continue;
                        }
                        let _ = ev_tx.send(NetEvent::Connected);
                        ctx.request_repaint();

                        let reason = loop {
                            tokio::select! {
                                out = out_rx.recv() => match out {
                                    Some(m) => {
                                        let s = serde_json::to_string(&m).unwrap();
                                        if let Err(e) = sink.send(Message::Text(s)).await {
                                            break e.to_string();
                                        }
                                    }
                                    None => return, // UI dropped the client
                                },
                                inc = stream.next() => match inc {
                                    Some(Ok(Message::Text(t))) => {
                                        if let Ok(m) = serde_json::from_str::<ServerMsg>(&t) {
                                            if ev_tx.send(NetEvent::Msg(m)).is_err() { return; }
                                            ctx.request_repaint();
                                        }
                                    }
                                    Some(Ok(Message::Close(_))) | None => break "Connection closed".to_string(),
                                    Some(Ok(_)) => {}
                                    Some(Err(e)) => break e.to_string(),
                                },
                            }
                        };
                        let _ = ev_tx.send(NetEvent::Disconnected(reason));
                        ctx.request_repaint();
                    }
                    Err(e) => {
                        let _ = ev_tx.send(NetEvent::Disconnected(e.to_string()));
                        ctx.request_repaint();
                    }
                }
                if out_rx.is_closed() {
                    return;
                }
                tokio::time::sleep(Duration::from_secs(backoff)).await;
                backoff = (backoff * 2).min(10);
            }
        });

        Self { tx, rx, task }
    }

    pub fn send(&self, m: ClientMsg) {
        let _ = self.tx.send(m);
    }
}

impl Drop for NetClient {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Turn user input like "192.168.1.5", "host:7878" or "ws://host:7878/ws" into a ws URL.
pub fn normalize_url(addr: &str, default_port: u16) -> String {
    let a = addr.trim().trim_end_matches('/');
    if a.starts_with("ws://") || a.starts_with("wss://") {
        let after_scheme = a.split_once("://").map(|x| x.1).unwrap_or("");
        return if after_scheme.contains('/') { a.to_string() } else { format!("{a}/ws") };
    }
    let a = a.trim_start_matches("http://").trim_start_matches("https://");
    let host_port = if a.contains(':') { a.to_string() } else { format!("{a}:{default_port}") };
    format!("ws://{host_port}/ws")
}

/// Best-effort LAN IP of this machine (no packets are actually sent).
pub fn local_ip() -> Option<String> {
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("8.8.8.8:80").ok()?;
    Some(s.local_addr().ok()?.ip().to_string())
}
