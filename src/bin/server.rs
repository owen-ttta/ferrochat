//! Headless FerroChat server.
//! Usage: ferrochat-server [port] [db_path]
use ferrochat::{protocol::DEFAULT_PORT, server};
use std::net::SocketAddr;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let port: u16 = args.next().and_then(|p| p.parse().ok()).unwrap_or(DEFAULT_PORT);
    let db = args.next().map(Into::into).unwrap_or_else(server::default_db_path);
    server::run(SocketAddr::from(([0, 0, 0, 0], port)), &db).await
}
