use std::time::Duration;
use futures::SinkExt;
use futures_util::StreamExt;
use tungstenite::{protocol::{WebSocketConfig, frame::Utf8Bytes}, handshake::client::Request};
use tokio_tungstenite::Connector::NativeTls;
use iced::futures::channel::mpsc::Sender;

use crate::{basic_encode, Message, model::MessagingEvent, readfile::read_lockfile};

const RETRY_DELAY: Duration = Duration::from_secs(3);
const SUBSCRIBE_MSG: &str = "[5, \"OnJsonApiEvent_riot-messaging-service_v1_message\"]";

pub async fn connect(mut output: Sender<Message>) {
    let mut was_up = false;

    loop {
        let (port, password) = match read_lockfile() {
            Ok(pair) => pair,
            Err(_) => {
                if was_up {
                    was_up = false;
                    let _ = output.send(Message::ClientLost).await;
                }
                tokio::time::sleep(RETRY_DELAY).await;
                continue;
            }
        };

        if !was_up {
            was_up = true;
            if output.send(Message::LockfileFound(port, password.clone())).await.is_err() {
                return;
            }
        }

        run_session(port, basic_encode(&password), &mut output).await;

        tokio::time::sleep(RETRY_DELAY).await;
    }
}

pub async fn run_session(port: u32, basic_auth: String, output: &mut Sender<Message>) {
    let Ok(connector) = native_tls::TlsConnector::builder().danger_accept_invalid_certs(true).build()
        else { return };

    let Ok(request) = Request::builder().method("GET").uri(format!("wss://127.0.0.1:{port}/"))
        .header("Sec-Websocket-Key", "some")
        .header("Sec-Websocket-Version", "13")
        .header("Host", "local-tool")
        .header("Connection", "Upgrade")
        .header("Upgrade", "websocket")
        .header("Authorization", format!("{basic_auth}"))
        .body(())
        else { return };

    let Ok((mut socket, _)) = tokio_tungstenite::connect_async_tls_with_config(
        request, 
        Some(WebSocketConfig::default()), 
        false, 
        Some(NativeTls(connector))
        ).await else { return };

    if socket.send(tungstenite::Message::Text(Utf8Bytes::from_static(SUBSCRIBE_MSG))).await.is_err() { 
        return; 
    }

    const PREGAME_URI_PREFIX: &str  = "ares-pregame/pregame/v1/matches/";
    const MATCH_DETAILS_URI_PREFIX: &str = "ares-match-details/match-details/v1/matches";

    while let Some(Ok(msg)) = socket.next().await {
        let tungstenite::Message::Text(txt) = msg else { continue };

        let Ok(frame) = serde_json::from_str::<serde_json::Value>(&txt) 
            else { continue };

        let Some(payload) = frame.get(2) else { continue };

        let matches_topic = payload["uri"].as_str().is_some_and(
            |uri| uri.contains(PREGAME_URI_PREFIX) || uri.contains(MATCH_DETAILS_URI_PREFIX)
        );

        if !matches_topic {
            continue;
        }

        let Ok(event) = serde_json::from_value::<MessagingEvent>(payload.clone())
            else { continue };

        if output.send(Message::WsEvent(event)).await.is_err() {
            return;
        }
    }
}
