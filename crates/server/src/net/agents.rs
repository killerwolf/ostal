//! « Mes agents » : une personne connectée crée, voit et révoque **ses** agents d'IA (Claude Code,
//! Cursor…) depuis l'app web. Sous le jeton de **session** comme le reste de l'API : un jeton
//! d'agent, de mode ou de lecture n'ouvre aucune de ces routes (un agent ne se crée pas d'agent
//! et ne se donne pas de droits).
//!
//! | route | réponse |
//! |---|---|
//! | `GET /api/agents` | `{enabled, default_days, max_days, agents: [AgentView], never, sensitive}` : les agents **de cette personne** |
//! | `POST /api/agents` | `201 {agent, token}` : le jeton en clair, **cette seule fois** (`Cache-Control: no-store`) |
//! | `DELETE /api/agents/{id}` | `202` : révoqué ; `404` pour un agent inconnu **ou à quelqu'un d'autre** (même réponse) |
//!
//! L'interrupteur général, les listes « jamais » et « sensible » et « Tout couper » ne se règlent
//! **pas** d'ici : seulement dans la fenêtre d'Ostal Server (Réglages › Agents IA) ou en ligne de
//! commande, c'est-à-dire par quelqu'un qui est devant le Mac du serveur. L'app web les montre.
//! L'écran de création d'un agent est dans cette fenêtre ; cette route reste pour qui la
//! appelle directement (et pour les essais).
//!
//! La validation de la création est partagée avec la fenêtre d'Ostal Server (`agent_create`).
//! Chaque droit demandé doit être **un droit du compte lui-même** (on ne donne pas à un agent ce
//! qu'on n'a pas) : « commandes » demande de pouvoir commander, « mode » de pouvoir changer le mode.
//! Les appareils permis existent, sont des prises, des lampes ou des volets, et ne sont pas dans la
//! liste « jamais ». Jamais le jeton ni son empreinte dans une réponse de lecture ni au journal.

use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get};
use axum::{Extension, Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

use protocol::wire::{ApiError, ErrorCode};

use super::routes::{require, ApiErr, ApiJson, Ctx};
use super::AppState;
use crate::agent_create;
use crate::audit::{Action, Entry};
use crate::rights::Capability;
use crate::security::agent_tokens::{
    self, AgentInfo, Scope, DEFAULT_DAYS, MAX_DAYS, MAX_DEVICES_PER_AGENT,
};
use crate::security::sessions::SessionInfo;

/// Un corps de création tient dans quelques centaines d'octets (20 appareils au plus).
const BODY_LIMIT: usize = 4 * 1024;

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/api/agents",
            get(list)
                .post(create)
                .layer(DefaultBodyLimit::max(BODY_LIMIT)),
        )
        .route("/api/agents/{id}", delete(revoke))
}

/// Ce que l'app web montre d'un agent : jamais le jeton ni son empreinte.
fn view(agent: &AgentInfo, state: &AppState) -> Value {
    let scopes: Vec<&str> = agent
        .scopes
        .iter()
        .filter(|s| **s != Scope::Unknown)
        .map(|s| s.word())
        .collect();
    let usage = state.auth.agents.usage(&agent.id);
    json!({
        "id": agent.id,
        "label": agent.label,
        "scopes": scopes,
        "devices": agent.devices,
        "created": agent.created,
        "expires": agent.expires,
        "expired": agent.is_expired(),
        // Depuis le démarrage du serveur seulement (compteurs en mémoire).
        "last_used": usage.map(|u| u.last),
        "calls_today": usage.map_or(0, |u| u.today),
    })
}

async fn list(
    State(state): State<AppState>,
    Extension(session): Extension<SessionInfo>,
) -> Json<Value> {
    let agents: Vec<Value> = state
        .auth
        .agents
        .agents_of(&session.user_id)
        .iter()
        .map(|a| view(a, &state))
        .collect();
    let (never, sensitive) = state.auth.agents.lists();
    Json(json!({
        "enabled": state.auth.agents.enabled(),
        "default_days": DEFAULT_DAYS,
        "max_days": MAX_DAYS,
        "max_devices": MAX_DEVICES_PER_AGENT,
        "agents": agents,
        // Les appareils que l'app ne propose pas (« jamais ») ou qui demanderont toujours l'accord
        // (« sensible ») : des identifiants, rien d'autre.
        "never": never.iter().map(u64::to_string).collect::<Vec<_>>(),
        "sensitive": sensitive.iter().map(u64::to_string).collect::<Vec<_>>(),
        // Ce que ce compte peut donner : jamais plus que ce qu'il a lui-même.
        "can": {
            "create": state.hub.rights().can(&session.user_id, Capability::UseAgents),
            "control": state.hub.rights().can(&session.user_id, Capability::ControlDevices),
            "mode": state.hub.rights().can(&session.user_id, Capability::ChangeMode),
        },
    }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateRequest {
    label: String,
    #[serde(default = "default_days")]
    days: u32,
    /// Les droits cochés. Un mot inconnu est refusé.
    scopes: Vec<Scope>,
    /// Les appareils permis (identifiants décimaux), avec le droit « commandes » seulement.
    #[serde(default)]
    devices: Vec<String>,
}

fn default_days() -> u32 {
    DEFAULT_DAYS
}

fn bad(text: &str) -> ApiErr {
    ApiErr(ApiError::with_detail(ErrorCode::BadRequest, text))
}

fn forbidden(text: &str) -> ApiErr {
    ApiErr(ApiError::with_detail(ErrorCode::Forbidden, text))
}

async fn create(
    State(state): State<AppState>,
    Ctx(who): Ctx,
    Extension(session): Extension<SessionInfo>,
    ApiJson(request): ApiJson<CreateRequest>,
) -> Result<Response, ApiErr> {
    require(&state, &session.user_id, Capability::UseAgents)?;
    // La validation est celle de la fenêtre d'Ostal Server : `agent_create`.
    let wanted = agent_create::Request {
        label: request.label,
        days: request.days,
        scopes: request.scopes,
        devices: request.devices,
    };
    let plan = agent_create::plan(
        &wanted,
        &session.user_id,
        state.hub.rights(),
        &agent_create::commandable_ids(&state.hub.current_snapshot()),
        &state.auth.agents,
    )
    .map_err(refusal)?;
    let (user_id, user_name) = (
        session.user_id.clone(),
        state.auth.accounts.display_name(&session.user_id),
    );
    let dir = state.auth.accounts.dir().to_path_buf();
    let auth = state.auth.clone();
    let created = tokio::task::spawn_blocking(move || {
        // La connexion qui le crée : la couper le révoquera.
        let connection = auth.sessions.connection_of(&session.id);
        let origin = agent_tokens::Origin {
            connection_id: connection.as_deref().unwrap_or_default(),
            // Une session déjà coupée n'a plus de connexion : la sonde dit non.
            still_live: &|| connection.is_some() && auth.is_live(&session),
        };
        agent_create::commit(&dir, &user_id, &plan, Some(origin))
    })
    .await
    .map_err(|_| ApiErr(ApiError::new(ErrorCode::Internal)))?;
    let (agent, token) = created.map_err(refusal)?;
    let log = state.hub.audit().clone();
    let entry = agent_create::audit_entry(&who, &agent, user_name.as_deref());
    let _ = tokio::task::spawn_blocking(move || log.record(entry)).await;
    let mut response = (
        StatusCode::CREATED,
        Json(json!({"agent": view(&agent, &state), "token": token})),
    )
        .into_response();
    // Un jeton ne se garde dans aucun cache.
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(response)
}

fn refusal(r: agent_create::Refusal) -> ApiErr {
    match r.kind {
        agent_create::Kind::BadRequest => bad(&r.text),
        agent_create::Kind::Forbidden => forbidden(&r.text),
        agent_create::Kind::Internal => ApiErr(ApiError::new(ErrorCode::Internal)),
    }
}

async fn revoke(
    State(state): State<AppState>,
    Ctx(who): Ctx,
    Extension(session): Extension<SessionInfo>,
    Path(id): Path<String>,
) -> Result<Response, ApiErr> {
    let unknown = || ApiErr(ApiError::with_detail(ErrorCode::NotFound, "agent inconnu"));
    // Un identifiant d'agent : 32 chiffres hexadécimaux. Tout le reste n'existe pas.
    if id.len() != 32
        || !id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(unknown());
    }
    let dir = state.auth.accounts.dir().to_path_buf();
    let user_id = session.user_id.clone();
    let gone = tokio::task::spawn_blocking(move || agent_tokens::revoke_owned(&dir, &user_id, &id))
        .await
        .map_err(|_| ApiErr(ApiError::new(ErrorCode::Internal)))?
        .map_err(|e| {
            log::warn!("agent d'IA non révoqué : {e:#}");
            ApiErr(ApiError::new(ErrorCode::Internal))
        })?;
    let Some(gone) = gone else {
        return Err(unknown());
    };
    let log = state.hub.audit().clone();
    let entry = Entry::new(Action::AgentRevoked, &who).target(&gone.label);
    let _ = tokio::task::spawn_blocking(move || log.record(entry)).await;
    Ok((StatusCode::ACCEPTED, Json(json!({"accepted": true}))).into_response())
}
