//! WebSocket du temps réel : l'état complet à l'ouverture, puis chaque événement.
//! Le client n'écrit rien (ses commandes passent par l'API HTTPS) ; un client trop lent est
//! resynchronisé avec l'état complet, ou déconnecté s'il ne suit toujours pas.

use std::borrow::Cow;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Extension, Query, State};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use tokio::sync::broadcast::error::RecvError;

use protocol::wire::{self, ApiError, ErrorCode, ServerMessage};

use super::routes::ApiErr;
use super::AppState;
use crate::security::sessions::SessionInfo;

const PING_EVERY: Duration = Duration::from_secs(20);
/// Sans aucun signe de vie du client pendant ce temps, on ferme.
const IDLE_LIMIT: Duration = Duration::from_secs(60);
/// Le signe de vie, envoyé avec chaque « ping » à qui l'a demandé : ni état, ni numéro.
const ALIVE: &str = r#"{"type":"alive"}"#;
const SESSION_CHECK_EVERY: Duration = Duration::from_secs(2);
/// Un client resynchronisé plus de `MAX_LAGS` fois dans `LAG_WINDOW` est déconnecté.
const MAX_LAGS: usize = 3;
const LAG_WINDOW: Duration = Duration::from_secs(60);

#[derive(Deserialize)]
pub struct WsQuery {
    /// Version du protocole parlée par le client.
    protocol: Option<u32>,
    /// `alive=1` : le client veut un signe de vie régulier ([`ALIVE`]). L'app web en a besoin : un
    /// navigateur ne montre pas les « ping » du WebSocket. Sur demande seulement : un ancien client ne
    /// connaît pas ce message.
    alive: Option<u8>,
}

pub async fn upgrade(
    State(state): State<AppState>,
    Extension(session): Extension<SessionInfo>,
    query: Result<Query<WsQuery>, axum::extract::rejection::QueryRejection>,
    ws: WebSocketUpgrade,
) -> Response {
    let (protocol, alive) = query
        .map(|Query(q)| (q.protocol, q.alive == Some(1)))
        .unwrap_or_default();
    // Toujours explicite : la version 3 ou la 4. Le serveur salue dans celle que le client parle.
    let Some(protocol) = protocol.and_then(|p| super::routes::negotiate(Some(p))) else {
        return ApiErr(ApiError::with_detail(
            ErrorCode::VersionIncompatible,
            format!(
                "indiquez protocol={} (ou {}) dans l'URL du WebSocket",
                wire::PROTOCOL_VERSION,
                wire::MIN_PROTOCOL_VERSION
            ),
        ))
        .into_response();
    };
    let Ok(slot) = state.ws_slots.clone().try_acquire_owned() else {
        return ApiErr(ApiError::with_detail(
            ErrorCode::Unavailable,
            "trop de clients connectés",
        ))
        .into_response();
    };
    ws.protocols(super::routes::WS_SUBPROTOCOLS)
        .max_message_size(64 * 1024)
        .on_upgrade(move |socket| async move {
            let _slot = slot;
            client_loop(socket, state, session, protocol, alive).await;
        })
}

/// Envoie un message avec un délai : un client qui n'avance plus ne retient personne.
async fn send(socket: &mut WebSocket, message: Message, timeout: Duration) -> bool {
    match tokio::time::timeout(timeout, socket.send(message)).await {
        Ok(Ok(())) => true,
        Ok(Err(_)) => false,
        Err(_) => {
            log::warn!(
                "client WebSocket déconnecté : écriture bloquée depuis plus de {} ms",
                timeout.as_millis()
            );
            false
        }
    }
}

fn text(json: &str) -> Message {
    Message::text(json.to_string())
}

/// Un message du hub, tel que cette personne peut le voir : les adresses de webhook des règles sont
/// cachées à un membre. Le droit est relu à chaque message qui en porte.
fn seen_by<'a>(state: &AppState, user_id: &str, json: &'a str) -> Cow<'a, str> {
    if !json.contains("\"Webhook\"") || state.hub.rights().sees_webhooks(user_id) {
        return Cow::Borrowed(json);
    }
    match serde_json::from_str::<serde_json::Value>(json) {
        Ok(mut value) => {
            crate::rights::hide_webhooks(&mut value);
            Cow::Owned(value.to_string())
        }
        // Illisible : rien n'en sort.
        Err(_) => Cow::Borrowed(ALIVE),
    }
}

async fn close(socket: &mut WebSocket, code: u16, reason: &'static str, timeout: Duration) {
    let frame = CloseFrame {
        code,
        reason: reason.into(),
    };
    let _ = send(socket, Message::Close(Some(frame)), timeout).await;
}

async fn client_loop(
    mut socket: WebSocket,
    state: AppState,
    session: SessionInfo,
    protocol: u32,
    alive: bool,
) {
    let timeout = state.client_write_timeout;
    let hello = ServerMessage::Hello {
        protocol_version: protocol,
        server_version: crate::version::full().to_string(),
    };
    let Ok(hello) = serde_json::to_string(&hello) else {
        return;
    };
    if !send(&mut socket, text(&hello), timeout).await {
        return;
    }
    let role = state.hub.rights().role(&session.user_id);
    let subscription = state.hub.subscribe();
    let mut rx = subscription.rx;
    if !send(
        &mut socket,
        text(&seen_by(&state, &session.user_id, &subscription.snapshot)),
        timeout,
    )
    .await
    {
        return;
    }

    let mut ping = tokio::time::interval(PING_EVERY);
    let mut session_check = tokio::time::interval(SESSION_CHECK_EVERY);
    let mut shutdown = state.shutdown.clone();
    let mut last_heard = Instant::now();
    let mut lags: VecDeque<Instant> = VecDeque::new();
    loop {
        tokio::select! {
            message = rx.recv() => match message {
                Ok(json) => {
                    if !send(&mut socket, text(&seen_by(&state, &session.user_id, &json)), timeout).await {
                        return;
                    }
                }
                Err(RecvError::Lagged(missed)) => {
                    let now = Instant::now();
                    lags.push_back(now);
                    while lags.front().is_some_and(|t| now.duration_since(*t) > LAG_WINDOW) {
                        lags.pop_front();
                    }
                    if lags.len() > MAX_LAGS {
                        log::warn!("client trop lent ({missed} messages perdus) : déconnecté");
                        close(&mut socket, 1013, "client trop lent", timeout).await;
                        return;
                    }
                    // Les messages perdus ne se rattrapent pas : on repart de l'état complet.
                    let fresh = state.hub.subscribe();
                    rx = fresh.rx;
                    if !send(&mut socket, text(&seen_by(&state, &session.user_id, &fresh.snapshot)), timeout).await {
                        return;
                    }
                }
                Err(RecvError::Closed) => return,
            },
            incoming = socket.recv() => match incoming {
                None | Some(Err(_)) | Some(Ok(Message::Close(_))) => return,
                // Pong, ou tout autre message : le client est vivant. Le contenu est ignoré.
                Some(Ok(_)) => last_heard = Instant::now(),
            },
            _ = ping.tick() => {
                if last_heard.elapsed() > IDLE_LIMIT {
                    return;
                }
                if !send(&mut socket, Message::Ping(Vec::new().into()), timeout).await {
                    return;
                }
                if alive && !send(&mut socket, text(ALIVE), timeout).await {
                    return;
                }
            }
            _ = session_check.tick() => {
                // Déconnexion, expiration ou remplacement du compte : le flux s'arrête.
                if !state.auth.is_live(&session) {
                    close(&mut socket, 1008, "session terminée", timeout).await;
                    return;
                }
                // Devenue administratrice ou membre : l'app rouvre le flux, relit `/api/me` et reçoit
                // les règles telles que cette personne peut maintenant les voir.
                if state.hub.rights().role(&session.user_id) != role {
                    close(&mut socket, 1001, "droits changés", timeout).await;
                    return;
                }
            }
            _ = shutdown.changed() => {
                close(&mut socket, 1001, "arrêt du serveur", timeout).await;
                return;
            }
        }
    }
}
