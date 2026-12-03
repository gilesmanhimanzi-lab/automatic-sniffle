use futures_util::{
    SinkExt, StreamExt
};

use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering}
    },
    time::{SystemTime, UNIX_EPOCH}
};

use axum::{
    self, Router, extract::{
        State, WebSocketUpgrade, ws::{Message, WebSocket}
    }, response::IntoResponse, routing::{ get}
};
use tokio::sync::broadcast;

const MAX_TEXT_LEN: usize = 1000;

#[derive(Clone)]
struct AppState {
    tx: broadcast::Sender<String>,
    next_id: Arc<AtomicU64>,
}

#[derive(serde::Deserialize)]
struct Incoming {
    username: String,
    text: String,
}

#[derive(serde::Serialize)]
struct Outgoing {
    id: String,
    username: String,
    text: String,
    timestamp: u64,
}


async fn handle_socket(socket: WebSocket, state: AppState) {
    let (mut sender, mut receiver) = socket.split();
    let mut rx = state.tx.subscribe();

    // Group -> this client
    let mut send_task = tokio::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(json) => {
                    if sender.send(Message::Text(json.into())).await.is_err() {
                        break;
                    }
                }
                // Client was too slow and missed some messages; keep going.
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    });

    // This client -> group
    let tx = state.tx.clone();
    let next_id = state.next_id.clone();
    let mut recv_task = tokio::spawn(async move {
        while let Some(Ok(msg)) = receiver.next().await {
            match msg {
                Message::Text(raw) => {
                    let Ok(incoming) = serde_json::from_str::<Incoming>(raw.as_str()) else {
                        continue;
                    };

                    let text = incoming.text.trim();
                    if text.is_empty() {
                        continue;
                    }

                    let out = Outgoing {
                        id: next_id.fetch_add(1, Ordering::Relaxed).to_string(),
                        username: incoming.username.trim().chars().take(32).collect(),
                        text: text.chars().take(MAX_TEXT_LEN).collect(),
                        timestamp: SystemTime::now()
                            .duration_since(UNIX_EPOCH)
                            .unwrap()
                            .as_millis() as u64,
                    };

                    if let Ok(json) = serde_json::to_string(&out) {
                        // Errors only when nobody is subscribed; safe to ignore.
                        let _ = tx.send(json);
                    }
                }
                Message::Close(_) => break,
                _ => {}
            }
        }
    });

    // When either direction ends, tear down the other.
    tokio::select! {
        _ = &mut send_task => recv_task.abort(),
        _ = &mut recv_task => send_task.abort(),
    }
}


async fn ws_handler(
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_socket(socket, state))
}

async fn health_check() -> &'static str {
    "Server is running..Sanganai"
}
#[tokio::main]
async fn main() {
    let port: u16 = std::env::var("PORT")
        .unwrap_or_else(|_| "3000".into())
        .parse()
        .expect("Invalid port");

    let address = format!("0.0.0.0:{}", port);

    let (tx, _rx) = broadcast::channel::<String>(100);

    let state= AppState {
        tx,
        next_id: Arc::new(AtomicU64::new(1)),
    };

    let app = Router::new()
        .route("/health", get(health_check))
        .route("/ws", get(ws_handler))
        .with_state(state);

    let listener = tokio::net::TcpListener::bind(&address).await.expect("Failed to bind to address");
    println!("Server is running on {}...", address);

    axum::serve(
        listener,
        app
    )
    .await
    .unwrap();
}

