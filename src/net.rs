//! Client-side networking: a background task that keeps a WebSocket
//! connection alive (auto-reconnect + re-auth) and bridges it to the UI thread.

use crate::voice::Mixer;
use ferrochat::protocol::{ClientMsg, ServerMsg};
use futures_util::{SinkExt, StreamExt};
use std::sync::{mpsc as std_mpsc, Arc, Mutex};
use std::time::Duration;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;

pub enum NetEvent {
    Connected,
    Msg(Box<ServerMsg>),
    Disconnected(String),
}

pub enum Outgoing {
    Json(ClientMsg),
    Voice(Vec<u8>),
}

#[derive(Clone)]
pub struct NetSender(mpsc::UnboundedSender<Outgoing>);

impl NetSender {
    pub fn send(&self, m: ClientMsg) {
        let _ = self.0.send(Outgoing::Json(m));
    }
    pub fn voice(&self, pcm: Vec<u8>) {
        let _ = self.0.send(Outgoing::Voice(pcm));
    }
}

pub struct NetClient {
    pub tx: NetSender,
    pub rx: std_mpsc::Receiver<NetEvent>,
    task: tokio::task::JoinHandle<()>,
}

impl NetClient {
    pub fn start(
        rt: &tokio::runtime::Runtime,
        url: String,
        auth: ClientMsg,
        mixer: Arc<Mixer>,
        ctx: eframe::egui::Context,
    ) -> Self {
        let (tx, mut out_rx) = mpsc::unbounded_channel::<Outgoing>();
        let (ev_tx, rx) = std_mpsc::channel::<NetEvent>();
        let auth = Arc::new(Mutex::new(auth));

        let task = rt.spawn(async move {
            let mut backoff = 1u64;
            loop {
                let config = tokio_tungstenite::tungstenite::protocol::WebSocketConfig {
                    max_message_size: Some(64 << 20),
                    ..Default::default()
                };
                match tokio_tungstenite::connect_async_with_config(url.as_str(), Some(config), true).await {
                    Ok((ws, _)) => {
                        backoff = 1;
                        let (mut sink, mut stream) = ws.split();
                        let hello = auth.lock().unwrap().clone();
                        if sink.send(Message::Text(serde_json::to_string(&hello).unwrap())).await.is_err() {
                            continue;
                        }
                        let _ = ev_tx.send(NetEvent::Connected);
                        ctx.request_repaint();
                        // drop stale voice frames queued while disconnected
                        let reason = loop {
                            tokio::select! {
                                out = out_rx.recv() => {
                                    let r = match out {
                                        Some(Outgoing::Json(m)) => sink.send(Message::Text(serde_json::to_string(&m).unwrap())).await,
                                        Some(Outgoing::Voice(b)) => sink.send(Message::Binary(b)).await,
                                        None => return, // UI dropped the client
                                    };
                                    if let Err(e) = r { break e.to_string(); }
                                }
                                inc = stream.next() => match inc {
                                    Some(Ok(Message::Text(t))) => {
                                        match serde_json::from_str::<ServerMsg>(&t) {
                                            Ok(m) => {
                                                if let ServerMsg::AuthOk { token, .. } = &m {
                                                    *auth.lock().unwrap() = ClientMsg::Resume { token: token.clone() };
                                                }
                                                let fatal = matches!(m, ServerMsg::AuthError { .. });
                                                if ev_tx.send(NetEvent::Msg(Box::new(m))).is_err() { return; }
                                                ctx.request_repaint();
                                                if fatal { return; }
                                            }
                                            Err(e) => eprintln!("bad server message: {e}"),
                                        }
                                    }
                                    Some(Ok(Message::Binary(b))) => {
                                        if b.len() > 8 {
                                            let uid = i64::from_le_bytes(b[..8].try_into().unwrap());
                                            mixer.push(uid, &b[8..]);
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
                while let Ok(Outgoing::Voice(_)) = out_rx.try_recv() {}
            }
        });

        Self { tx: NetSender(tx), rx, task }
    }
}

impl Drop for NetClient {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Turn user input like "wss://ferrochat.owenx.shop", "ferrochat.owenx.shop:443",
/// "192.168.1.5", or "host:7878" into (ws_url, http_base).
pub fn normalize_url(addr: &str, default_port: u16) -> (String, String) {
    let a = addr.trim().trim_end_matches('/');
    let (explicit_tls, rest) = if let Some(r) = a.strip_prefix("wss://").or_else(|| a.strip_prefix("https://")) {
        (true, r)
    } else {
        (false, a.trim_start_matches("ws://").trim_start_matches("http://"))
    };
    let host = rest.split('/').next().unwrap_or(rest);
    let secure = explicit_tls || host.ends_with(":443");
    let host_port = if host.contains(':') || secure { host.to_string() } else { format!("{host}:{default_port}") };
    let (ws, http) = if secure { ("wss", "https") } else { ("ws", "http") };
    (format!("{ws}://{host_port}/ws"), format!("{http}://{host_port}"))
}

/// Best-effort LAN IP of this machine (no packets are actually sent).
pub fn local_ip() -> Option<String> {
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("8.8.8.8:80").ok()?;
    Some(s.local_addr().ok()?.ip().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_url_variants() {
        assert_eq!(
            normalize_url("wss://ferrochat.owenx.shop", 7878),
            ("wss://ferrochat.owenx.shop/ws".into(), "https://ferrochat.owenx.shop".into())
        );
        assert_eq!(
            normalize_url("https://ferrochat.owenx.shop/", 7878),
            ("wss://ferrochat.owenx.shop/ws".into(), "https://ferrochat.owenx.shop".into())
        );
        assert_eq!(
            normalize_url("ferrochat.owenx.shop:443", 7878),
            ("wss://ferrochat.owenx.shop:443/ws".into(), "https://ferrochat.owenx.shop:443".into())
        );
        assert_eq!(
            normalize_url("192.168.1.10", 7878),
            ("ws://192.168.1.10:7878/ws".into(), "http://192.168.1.10:7878".into())
        );
        assert_eq!(
            normalize_url("127.0.0.1:7878", 7878),
            ("ws://127.0.0.1:7878/ws".into(), "http://127.0.0.1:7878".into())
        );
    }
}
