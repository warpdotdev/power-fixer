//! Standalone WebSocket client for receiving server updates.
//!
//! Provides an alternative WebSocket connection that can be used independently
//! of the main AgentClient.

use futures_util::{SinkExt, StreamExt};
use std::sync::mpsc;
use tokio_tungstenite::{connect_async, tungstenite::Message};

use crate::server::ws_types::WsMessage;

/// Events received from the WebSocket connection.
pub enum WsEvent {
    Connected,
    Disconnected,
    Error(String),
}

/// Spawns a WebSocket client that reconnects automatically on disconnect.
pub fn spawn_ws_client(ws_url: String, tx: mpsc::Sender<WsEvent>) {
    std::thread::spawn(move || {
        let rt = match tokio::runtime::Runtime::new() {
            Ok(rt) => rt,
            Err(e) => {
                let _ = tx.send(WsEvent::Error(format!("Failed to create runtime: {}", e)));
                return;
            }
        };

        rt.block_on(async {
            loop {
                match connect_ws(&ws_url, &tx).await {
                    Ok(_) => {
                        let _ = tx.send(WsEvent::Disconnected);
                    }
                    Err(e) => {
                        let _ = tx.send(WsEvent::Error(format!("WebSocket error: {}", e)));
                    }
                }
                tokio::time::sleep(tokio::time::Duration::from_secs(5)).await;
            }
        });
    });
}

async fn connect_ws(
    url: &str,
    tx: &mpsc::Sender<WsEvent>,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let (ws_stream, _) = connect_async(url).await?;
    let _ = tx.send(WsEvent::Connected);

    let (mut write, mut read) = ws_stream.split();

    let ping_handle = tokio::spawn(async move {
        let mut interval = tokio::time::interval(tokio::time::Duration::from_secs(30));
        loop {
            interval.tick().await;
            if let Ok(json) = serde_json::to_string(&WsMessage::Ping) {
                if write.send(Message::Text(json)).await.is_err() {
                    break;
                }
            }
        }
    });

    while let Some(msg_result) = read.next().await {
        match msg_result {
            Ok(Message::Text(text)) => {
                if let Ok(ws_msg) = serde_json::from_str::<WsMessage>(&text) {
                    match ws_msg {
                        WsMessage::Pong => {}
                        WsMessage::Ping => {}
                        _ => {}
                    }
                }
            }
            Ok(Message::Close(_)) => {
                break;
            }
            Ok(Message::Ping(_)) => {}
            Ok(Message::Pong(_)) => {}
            Ok(_) => {}
            Err(e) => {
                let _ = tx.send(WsEvent::Error(format!("WebSocket read error: {}", e)));
                break;
            }
        }
    }

    ping_handle.abort();
    Ok(())
}
