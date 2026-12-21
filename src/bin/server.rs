//! Headless FerroChat server.
//! Usage: ferrochat-server [port] [data_dir]
use ferrochat::{protocol::DEFAULT_PORT, server};
use std::net::SocketAddr;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let port: u16 = args.next().and_then(|p| p.parse().ok()).unwrap_or(DEFAULT_PORT);
    let dir = args.next().map(Into::into).unwrap_or_else(server::default_data_dir);
    server::run(SocketAddr::from(([0, 0, 0, 0], port)), &dir).await
}
