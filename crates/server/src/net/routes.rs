//! Les routes de l'API. Tout exige un jeton de session (`Authorization: Bearer …`, jamais
//! dans l'URL) sauf `GET /api/version` et `POST /api/login`. Deux jetons à part ouvrent chacun
//! une seule porte : le jeton de mode `PUT /api/mode`, le jeton de lecture `GET /api/state` et
//! `GET /api/events` (le widget de l'iPhone).

use axum::body::{Body, Bytes};
use axum::extract::{DefaultBodyLimit, FromRequest, FromRequestParts, Path, Query, Request, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Extension, Json, Router};
use serde::de::DeserializeOwned;

use protocol::automation::RuleSet;
use protocol::home::HomePlan;
use protocol::mode::ModeSource;
use protocol::wire::{
    self, Accepted, ApiError, CamerasResponse, CommandAccepted, CommandDeadline, CommandResult,
    ConnectionView, ConnectionsResponse, CoverRequest, CustomizeRequest, ErrorBody, ErrorCode,
    HistoryQuery, HistoryResponse, ImportResponse, LoginRequest, LoginResponse, ModeRequest,
    ModeResponse, OnOffRequest, PairRequest, Snapshot, TextIds, VersionInfo, Via,
};

use super::AppState;
use crate::audit::{Action, ConnRef, Entry, ModeCause, Origin, Outcome, Who};
use crate::cover_reply::End;
use crate::hub::Tracked;
use crate::rights::{hide_webhooks, Capability, HIDDEN_WEBHOOK};
use crate::security::account::Verdict;
use crate::security::network::ClientIp;
use crate::security::sessions::{clean_installation, ConnectionRecord, SessionInfo};
use crate::security::user_tokens::TokenInfo;

/// Taille maximale d'un corps JSON ordinaire (plan, règles, commandes).
const JSON_LIMIT: usize = 1024 * 1024;
const LOGIN_LIMIT: usize = 4 * 1024;
/// Une sauvegarde porte jusqu'à 5 Mo d'historique par appareil.
const IMPORT_LIMIT: usize = 128 * 1024 * 1024;
/// Pause avant de répondre à un échec de connexion.
const FAILURE_PAUSE: std::time::Duration = std::time::Duration::from_millis(250);

pub fn router(state: AppState) -> Router {
    let protected = Router::new()
        .route("/api/logout", post(logout))
        .route("/api/me", get(me))
        .route("/api/me/installations", get(my_connections))
        .route("/api/me/installations/{id}", delete(cut_connection))
        .route("/api/state", get(full_state))
        .route(protocol::presence::PEOPLE_PATH, get(get_people))
        .route(protocol::presence::PHONES_PATH, get(get_phones))
        .route(
            protocol::presence::PHONES_REFRESH_PATH,
            post(refresh_phones),
        )
        .route(protocol::presence::PHONE_PATH, put(put_phone))
        .route("/api/ws", get(super::ws::upgrade))
        .route("/api/rule-runs", get(rule_runs))
        .route("/api/cameras", get(get_cameras))
        .merge(super::camera_stream::router(state.hub.live().clone()))
        .merge(super::events::router())
        .merge(super::faces::router())
        .merge(super::push::router())
        .merge(super::extensions::router())
        .merge(super::agent_requests::router())
        .merge(super::agents::router())
        .merge(super::install::protected())
        .route("/api/plan", get(get_plan).put(put_plan))
        .route("/api/rules", get(get_rules).put(put_rules))
        .route("/api/rules/{id}/test", post(test_rule))
        .route("/api/pairing", post(pair))
        .route("/api/devices/{id}", delete(forget))
        .route("/api/devices/{id}/retry", post(retry))
        .route("/api/devices/{id}/customization", put(customize))
        .route("/api/devices/{id}/on-off", post(on_off))
        .route("/api/devices/{id}/cover", post(cover))
        .route(
            "/api/devices/{id}/history",
            get(history).delete(clear_history),
        )
        .route("/api/devices/{id}/history.csv", get(history_csv))
        .route("/api/export", get(export))
        .route(
            "/api/import",
            post(import).layer(DefaultBodyLimit::max(IMPORT_LIMIT)),
        )
        .layer(middleware::from_fn_with_state(
            state.clone(),
            require_session,
        ));
    Router::new()
        .merge(super::webapp::router())
        .merge(super::install::public())
        .route("/api/version", get(version))
        .route(
            "/api/login",
            post(login).layer(DefaultBodyLimit::max(LOGIN_LIMIT)),
        )
        // Hors des routes protégées : elle accepte aussi le jeton de mode (`put_mode`).
        .route(
            "/api/mode",
            put(put_mode).layer(DefaultBodyLimit::max(LOGIN_LIMIT)),
        )
        // Pareil : « Je pars » / « Je rentre » portent le jeton de mode de la personne.
        .route(
            "/api/presence",
            put(put_presence).layer(DefaultBodyLimit::max(LOGIN_LIMIT)),
        )
        // Le serveur MCP des agents d'IA : son propre jeton, 404 tant que l'interrupteur est éteint.
        .merge(super::mcp::router())
        .merge(protected)
        .fallback(|| async { ApiErr(ApiError::new(ErrorCode::NotFound)) })
        .layer(DefaultBodyLimit::max(JSON_LIMIT))
        .layer(middleware::map_response(json_errors))
        .layer(middleware::from_fn_with_state(state.clone(), deadline))
        // En dernier (donc à l'extérieur de tout) : les en-têtes communs couvrent aussi les
        // réponses refabriquées par `json_errors` et le 503 de `deadline`.
        .layer(middleware::from_fn(harden))
        .with_state(state)
}

/// Durée maximale d'une requête (corps compris) : un client qui envoie au compte-gouttes ne
/// retient pas une connexion indéfiniment. Sans effet sur un WebSocket, qui vit après la réponse 101.
async fn deadline(State(state): State<AppState>, request: Request, next: Next) -> Response {
    // Le corps a aussi son délai d'inactivité (15 s) : voir `body`.
    let request =
        request.map(|body| Body::new(super::body::IdleBody::new(body, state.body_idle_timeout)));
    match tokio::time::timeout(REQUEST_DEADLINE, next.run(request)).await {
        Ok(response) => response,
        Err(_) => ApiErr(ApiError::with_detail(
            ErrorCode::Unavailable,
            "délai dépassé",
        ))
        .into_response(),
    }
}

const REQUEST_DEADLINE: std::time::Duration = std::time::Duration::from_secs(120);

/// Les réponses que fabrique la bibliothèque (405 sans corps, 413 en texte) passent au format
/// du protocole : `{"error": {"code": …}}`, avec un code stable. `Allow` est conservé.
async fn json_errors(response: Response) -> Response {
    let code = match response.status() {
        StatusCode::METHOD_NOT_ALLOWED => ErrorCode::MethodNotAllowed,
        StatusCode::PAYLOAD_TOO_LARGE => ErrorCode::PayloadTooLarge,
        _ => return response,
    };
    let is_json = response
        .headers()
        .get(header::CONTENT_TYPE)
        .is_some_and(|v| v.as_bytes().starts_with(b"application/json"));
    if is_json {
        return response;
    }
    let allow = response.headers().get(header::ALLOW).cloned();
    let mut replaced = ApiErr(ApiError::new(code)).into_response();
    if let Some(allow) = allow {
        replaced.headers_mut().insert(header::ALLOW, allow);
    }
    replaced
}

/// En-têtes communs : jamais de mise en cache, pas de devinette de type.
async fn harden(request: Request, next: Next) -> Response {
    let is_api = request.uri().path().starts_with("/api/");
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    if is_api {
        // Une réponse d'API n'est jamais une page : rien ne doit s'y charger ni s'y encadrer.
        headers.insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static("default-src 'none'; frame-ancestors 'none'"),
        );
    }
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    response
}

// ---------------------------------------------------------------------------
// Erreurs et extracteurs
// ---------------------------------------------------------------------------

pub struct ApiErr(pub ApiError);

impl From<ApiError> for ApiErr {
    fn from(e: ApiError) -> Self {
        ApiErr(e)
    }
}

impl IntoResponse for ApiErr {
    fn into_response(self) -> Response {
        let status = StatusCode::from_u16(self.0.code.http_status())
            .unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        let retry_after = self.0.retry_after_s;
        let unauthorized = self.0.code == ErrorCode::Unauthorized;
        let mut response = (status, Json(ErrorBody { error: self.0 })).into_response();
        if let Some(s) = retry_after {
            if let Ok(v) = HeaderValue::from_str(&s.to_string()) {
                response.headers_mut().insert(header::RETRY_AFTER, v);
            }
        }
        if unauthorized {
            response
                .headers_mut()
                .insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
        }
        response
    }
}

type ApiResult<T> = Result<T, ApiErr>;

/// Corps JSON dont les erreurs sont des codes du protocole, pas du texte d'axum.
pub(super) struct ApiJson<T>(pub T);

impl<S: Send + Sync, T: DeserializeOwned> FromRequest<S> for ApiJson<T> {
    type Rejection = ApiErr;

    async fn from_request(req: Request, state: &S) -> Result<Self, ApiErr> {
        let ApiBytes(bytes) = ApiBytes::from_request(req, state).await?;
        serde_json::from_slice(&bytes).map(ApiJson).map_err(|_| {
            ApiErr(ApiError::with_detail(
                ErrorCode::BadRequest,
                "corps JSON invalide",
            ))
        })
    }
}

/// Corps brut dont les erreurs (trop gros, interrompu) sont des codes du protocole.
struct ApiBytes(Bytes);

impl<S: Send + Sync> FromRequest<S> for ApiBytes {
    type Rejection = ApiErr;

    async fn from_request(req: Request, state: &S) -> Result<Self, ApiErr> {
        Bytes::from_request(req, state)
            .await
            .map(ApiBytes)
            .map_err(|rejection| {
                if super::body::is_idle_timeout(&rejection) {
                    ApiErr(ApiError::new(ErrorCode::RequestTimeout))
                } else if rejection.into_response().status() == StatusCode::PAYLOAD_TOO_LARGE {
                    ApiErr(ApiError::new(ErrorCode::PayloadTooLarge))
                } else {
                    ApiErr(ApiError::new(ErrorCode::BadRequest))
                }
            })
    }
}

fn parse_id(text: &str) -> ApiResult<u64> {
    wire::parse_id(text)
        .map_err(|_| ApiError::with_detail(ErrorCode::BadRequest, "identifiant invalide").into())
}

fn accepted() -> Response {
    (StatusCode::ACCEPTED, Json(Accepted { accepted: true })).into_response()
}

/// Les opérations bloquantes (disque, argon2) ne tournent jamais sur les threads du réseau.
/// Partagé par `install` et `push`.
pub(super) async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, ApiError> + Send + 'static,
) -> ApiResult<T> {
    match tokio::task::spawn_blocking(work).await {
        Ok(result) => result.map_err(ApiErr),
        Err(_) => Err(ApiError::new(ErrorCode::Internal).into()),
    }
}

// ---------------------------------------------------------------------------
// Journal d'audit : qui agit, d'où
// ---------------------------------------------------------------------------

fn conn_ref(record: &ConnectionRecord) -> ConnRef {
    let id = (!record.unknown).then_some(record.id.as_str());
    ConnRef::new(id, &record.name, ConnRef::of_kind(record.kind))
}

/// Une personne connectée par cette session : son nom, sa connexion, son adresse et d'où elle vient.
fn session_who(
    state: &AppState,
    session: &SessionInfo,
    peer: Option<std::net::IpAddr>,
    headers: &HeaderMap,
) -> Who {
    let mut who = Who::user(
        &session.user_id,
        state.auth.accounts.display_name(&session.user_id),
    );
    who.connection = state
        .auth
        .sessions
        .connections()
        .iter()
        .find(|c| c.session_id == session.id)
        .map(conn_ref);
    who.ip = peer.map(|p| p.to_string());
    who.via = peer.map(|p| via_of(state, p, headers));
    who
}

/// Qui agit dans une requête protégée par une session (`require_session` a posé la session).
pub(super) struct Ctx(pub Who);

impl FromRequestParts<AppState> for Ctx {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(
        parts: &mut axum::http::request::Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let peer = parts.extensions.get::<ClientIp>().map(|c| c.0);
        Ok(Ctx(match parts.extensions.get::<SessionInfo>() {
            Some(session) => session_who(state, session, peer, &parts.headers),
            None => Who::default(),
        }))
    }
}

/// Le point de passage des droits : toute route qui modifie la maison appelle ceci avant d'agir
/// (avant de chercher l'équipement).
pub(super) fn require(state: &AppState, user_id: &str, capability: Capability) -> ApiResult<()> {
    if state.hub.rights().can(user_id, capability) {
        Ok(())
    } else {
        Err(ApiError::with_detail(
            ErrorCode::Forbidden,
            refusal(capability),
        )
        .into())
    }
}

/// Pourquoi c'est refusé, et quoi faire : la phrase que les apps montrent.
pub(super) fn refusal(capability: Capability) -> &'static str {
    if capability.for_member() {
        "ce compte n'a pas le droit de faire cela"
    } else {
        ADMIN_ONLY
    }
}

/// Le refus d'un membre. Les rôles se changent sur le Mac, dans Ostal Server.
pub(super) const ADMIN_ONLY: &str =
    "réservé aux administrateurs de la maison : demandez à l'un d'eux";

/// Écrit une ligne du journal sans bloquer le réseau (c'est une écriture sur disque).
pub(super) async fn audit(state: &AppState, entry: Entry) {
    let log = state.hub.audit().clone();
    let _ = tokio::task::spawn_blocking(move || log.record(entry)).await;
}

async fn audit_throttled(state: &AppState, key: String, window_s: f64, entry: Entry) {
    let log = state.hub.audit().clone();
    let _ = tokio::task::spawn_blocking(move || log.record_throttled(&key, window_s, entry)).await;
}

/// Le mot du journal pour une commande de marche/arrêt.
fn on_off_word(command: protocol::automation::OnOffCommand) -> &'static str {
    use protocol::automation::OnOffCommand::{Off, On, Toggle};
    match command {
        On => "on",
        Off => "off",
        Toggle => "toggle",
    }
}

fn cover_word(command: protocol::automation::CoverCommand) -> String {
    use protocol::automation::CoverCommand::{Close, Open, Position, Stop};
    match command {
        Open => "open".into(),
        Close => "close".into(),
        Stop => "stop".into(),
        Position(p) => format!("position:{p}"),
    }
}

// ---------------------------------------------------------------------------
// Authentification
// ---------------------------------------------------------------------------

/// Ce que demande un client à `GET /api/version` : la version qu'il parle.
#[derive(serde::Deserialize)]
struct VersionQuery {
    protocol: Option<u32>,
}

/// La version du protocole dans laquelle le serveur répond à un client qui parle `asked` (`None` :
/// il ne le dit pas, c'est un client d'avant la version 4, donc la version 3). `None` en retour :
/// aucune version commune.
pub(super) fn negotiate(asked: Option<u32>) -> Option<u32> {
    let asked = asked.unwrap_or(wire::MIN_PROTOCOL_VERSION);
    (wire::MIN_PROTOCOL_VERSION..=wire::PROTOCOL_VERSION)
        .contains(&asked)
        .then_some(asked)
}

async fn version(
    query: Result<Query<VersionQuery>, axum::extract::rejection::QueryRejection>,
) -> Json<VersionInfo> {
    let asked = query.ok().and_then(|Query(q)| q.protocol);
    Json(VersionInfo {
        // Un client de version 3 (2.0.0, 2.1.0-beta.1) compare ce nombre au sien et refuse tout
        // autre : on lui répond « 3 ». Une version que nous ne parlons pas reçoit la nôtre, pour
        // que le client dise laquelle est en cause.
        protocol_version: negotiate(asked).unwrap_or(wire::PROTOCOL_VERSION),
        server_version: crate::version::full().to_string(),
        server_time: Some(crate::events::now_unix()),
    })
}

/// D'où vient la requête : par Tailscale (adresse du tailnet, `tailscale serve` qui relaie depuis
/// cette machine en laissant son nom `….ts.net` et ses en-têtes d'identité, ou l'adresse publique
/// réglée : un relais inverse l'atteint depuis le tailnet), sinon sur place. `client` est
/// l'adresse décidée par `security::network::client_ip` (derrière un proxy de confiance, celle de
/// l'`X-Forwarded-For`). Une indication pour s'y retrouver, jamais une décision de sécurité.
pub(super) fn via_of(state: &AppState, client: std::net::IpAddr, headers: &HeaderMap) -> Via {
    let settings = state.auth.network.current();
    let host = crate::security::network::request_host(headers);
    let host_is_tailnet = host.as_deref().is_some_and(|h| h.ends_with(".ts.net"));
    let host_is_public = match (&settings.public, headers.get(header::HOST)) {
        (Some(public), Some(h)) => h.to_str().ok().is_some_and(|h| public.matches_host(h)),
        _ => false,
    };
    let serve_headers = headers.contains_key("tailscale-user-login");
    let in_tailnet = match client.to_canonical() {
        std::net::IpAddr::V4(v4) => {
            let o = v4.octets();
            o[0] == 100 && (o[1] & 0xc0) == 64
        }
        std::net::IpAddr::V6(v6) => v6.segments()[..3] == [0xfd7a, 0x115c, 0xa1e0],
    };
    if in_tailnet || host_is_tailnet || host_is_public || serve_headers {
        Via::Tailscale
    } else {
        Via::Local
    }
}

async fn login(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    headers: HeaderMap,
    ApiJson(request): ApiJson<LoginRequest>,
) -> ApiResult<Json<LoginResponse>> {
    let Some(version) = negotiate(Some(request.protocol_version)) else {
        return Err(ApiError::with_detail(
            ErrorCode::VersionIncompatible,
            format!(
                "le serveur parle les versions {} à {} du protocole, le client la version {}",
                wire::MIN_PROTOCOL_VERSION,
                wire::PROTOCOL_VERSION,
                request.protocol_version
            ),
        )
        .into());
    };
    if request.username.len() > 256 || request.password.len() > 1024 {
        return Err(ApiError::new(ErrorCode::InvalidCredentials).into());
    }
    if let Err(e) = check_not_locked(&state, ip, &request.username) {
        audit_lockout(&state, ip, &headers, &request.username).await;
        return Err(e);
    }
    // Argon2 coûte du temps et de la mémoire : une vérification à la fois, pour tout le
    // serveur. C'est ce qui limite le débit d'une attaque répartie sur plusieurs adresses,
    // sans jamais refuser un mot de passe correct : les demandes font la queue (dans l'ordre
    // d'arrivée) et le propriétaire passe à son tour.
    let verdict = {
        let _slot = state
            .auth
            .hash_slots
            .acquire()
            .await
            .map_err(|_| ApiError::new(ErrorCode::Unavailable))?;
        // Deuxième contrôle, une fois la place obtenue : des tentatives lancées en parallèle
        // passent toutes le premier, mais celles qui attendaient voient l'attente décidée par
        // les échecs des précédentes. Sans lui, la limite serait contournable en simultané.
        if let Err(e) = check_not_locked(&state, ip, &request.username) {
            audit_lockout(&state, ip, &headers, &request.username).await;
            return Err(e);
        }
        let auth = state.auth.clone();
        let (username, password) = (request.username.clone(), request.password);
        tokio::task::spawn_blocking(move || auth.accounts.verify(&username, &password))
            .await
            .map_err(|_| ApiError::new(ErrorCode::Internal))?
    };
    match verdict {
        Verdict::Valid(granted) => {
            state.auth.limiter.record_success(ip);
            state.auth.limiter.record_user_success(&request.username);
            // Un client d'avant la version 4 ne dit rien de lui : connexion « inconnue ».
            let installation = clean_installation(request.installation);
            // Nouvelle connexion : aucune session n'existait pour cette installation.
            let is_new = installation.as_ref().is_some_and(|i| {
                !state
                    .auth
                    .sessions
                    .connections()
                    .iter()
                    .any(|c| !c.unknown && c.id == i.id)
            });
            let via = via_of(&state, ip, &headers);
            let mut who = Who::user(
                &granted.user_id,
                state.auth.accounts.display_name(&granted.user_id),
            );
            // Une connexion inconnue (client sans identifiant) n'a pas de connexion à nommer.
            who.connection = installation
                .as_ref()
                .map(|i| ConnRef::new(Some(&i.id), &i.name, ConnRef::of_kind(i.kind)));
            who.ip = Some(ip.to_string());
            who.via = Some(via);
            let session =
                state
                    .auth
                    .sessions
                    .create_from(&granted.user_id, granted.epoch, installation, via);
            audit(&state, Entry::new(Action::Login, &who)).await;
            if is_new {
                audit(&state, Entry::new(Action::NewConnection, &who)).await;
            }
            log::info!("connexion acceptée pour {ip}");
            let public_url = (version >= 4)
                .then(|| state.auth.network.current().public.clone())
                .flatten()
                .map(|p| p.origin().to_string());
            Ok(Json(LoginResponse {
                token: session.token,
                expires_at: session.expires_at,
                max_expires_at: session.max_expires_at,
                protocol_version: version,
                server_version: crate::version::full().to_string(),
                // Les adresses du tailnet sont annoncées comme avant, adresse publique réglée ou non :
                // le client range l'adresse publique **après** elles (voir `merge_public_url`).
                tailnet_urls: if version >= 4 {
                    super::tailnet_urls(state.listen)
                } else {
                    Vec::new()
                },
                public_url,
            }))
        }
        Verdict::Invalid => {
            let by_ip = state.auth.limiter.record_failure(ip);
            let by_user = state.auth.limiter.record_user_failure(&request.username);
            let wait = by_ip.max(by_user);
            log::warn!("connexion refusée pour {ip} : identifiants incorrects");
            // L'identifiant tapé n'entre au journal que s'il désigne un compte (on tape parfois
            // son mot de passe dans cette case).
            let known = state.auth.accounts.find_by_username(&request.username);
            let mut who = match &known {
                Some((id, name)) => Who::user(id, Some(name.clone())),
                None => Who::default(),
            };
            who.connection = clean_installation(request.installation)
                .map(|i| ConnRef::new(None, &i.name, ConnRef::of_kind(i.kind)));
            who.ip = Some(ip.to_string());
            who.via = Some(via_of(&state, ip, &headers));
            let who_key = known.map_or_else(String::new, |(id, _)| id);
            audit_throttled(
                &state,
                format!("refused:{ip}:{who_key}"),
                REFUSED_LOG_WINDOW_S,
                Entry::new(Action::Login, &who).result(Outcome::Refused),
            )
            .await;
            // Petit délai avant de répondre (hors de la file des vérifications : il ne retarde
            // personne d'autre) : un échec coûte un peu de temps à celui qui le provoque.
            tokio::time::sleep(FAILURE_PAUSE).await;
            let mut error = ApiError::new(ErrorCode::InvalidCredentials);
            error.retry_after_s = wait.map(|w| w.as_secs().max(1));
            Err(error.into())
        }
    }
}

/// Un refus de connexion n'est écrit qu'une fois par ce délai, pour une même adresse et un même
/// compte : une attaque en rafale ne remplit pas le disque.
const REFUSED_LOG_WINDOW_S: f64 = 5.0;
/// Même chose pour « trop d'essais » : une ligne par minute et par adresse.
const LOCKOUT_LOG_WINDOW_S: f64 = 60.0;

async fn audit_lockout(
    state: &AppState,
    ip: std::net::IpAddr,
    headers: &HeaderMap,
    username: &str,
) {
    let mut who = match state.auth.accounts.find_by_username(username) {
        Some((id, name)) => Who::user(&id, Some(name)),
        None => Who::default(),
    };
    who.ip = Some(ip.to_string());
    who.via = Some(via_of(state, ip, headers));
    audit_throttled(
        state,
        format!("lockout:{ip}"),
        LOCKOUT_LOG_WINDOW_S,
        Entry::new(Action::Login, &who)
            .result(Outcome::Refused)
            .detail("lockout"),
    )
    .await;
}

/// Refuse si l'adresse **ou** l'identifiant demandé est en attente après trop d'échecs.
fn check_not_locked(state: &AppState, ip: std::net::IpAddr, username: &str) -> ApiResult<()> {
    let by_ip = state.auth.limiter.check(ip).err();
    let by_user = state.auth.limiter.check_user(username).err();
    if let Some(wait) = by_ip.max(by_user) {
        log::warn!("connexion refusée pour {ip} : trop de tentatives");
        return Err(too_many(wait.as_secs().max(1)).into());
    }
    Ok(())
}

fn too_many(retry_after_s: u64) -> ApiError {
    let mut error = ApiError::new(ErrorCode::TooManyAttempts);
    error.retry_after_s = Some(retry_after_s);
    error
}

/// Extrait le jeton d'un en-tête `Authorization: Bearer <jeton>`.
pub fn bearer(headers: &HeaderMap) -> Option<&str> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let (scheme, token) = value.split_once(' ')?;
    (scheme.eq_ignore_ascii_case("bearer") && !token.is_empty() && token.len() <= 256)
        .then_some(token.trim())
}

/// Sous-protocole WebSocket que le serveur choisit toujours quand un client le propose : c'est
/// celui-là qui est renvoyé au navigateur, jamais l'entrée qui porte le jeton.
pub const WS_SUBPROTOCOL: &str = "ostal.v1";
/// Sous-protocoles acceptés : le nouveau, et celui de « Matter Home » (un onglet de l'app web
/// resté ouvert sur l'ancienne version se reconnecte sans être rechargé).
pub const WS_SUBPROTOCOLS: [&str; 2] = [WS_SUBPROTOCOL, crate::legacy::WS_SUBPROTOCOL];

/// Jeton d'un navigateur : un `WebSocket` de navigateur ne peut pas poser d'en-tête
/// `Authorization`. L'app web propose donc `Sec-WebSocket-Protocol: ostal.v1,
/// bearer.<jeton>` (jamais le jeton dans l'URL). Accepté **seulement** pour `GET /api/ws` et
/// `GET /api/cameras/{id}/stream` avec un vrai upgrade WebSocket (`Connection: upgrade`,
/// `Sec-WebSocket-Key`, `Sec-WebSocket-Version: 13`) : jamais pour une autre route. Le client
/// natif, qui envoie `Authorization`, n'est pas touché.
pub fn ws_subprotocol_token<'a>(
    method: &axum::http::Method,
    path: &str,
    headers: &'a HeaderMap,
) -> Option<&'a str> {
    if !is_ws_route(method, path) || !is_ws_upgrade(headers) {
        return None;
    }
    headers
        .get_all(header::SEC_WEBSOCKET_PROTOCOL)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .filter_map(|entry| entry.trim().strip_prefix("bearer."))
        .find(|token| !token.is_empty() && token.len() <= 256)
}

/// Les deux seules routes WebSocket.
fn is_ws_route(method: &axum::http::Method, path: &str) -> bool {
    if method != axum::http::Method::GET {
        return false;
    }
    if path == "/api/ws" {
        return true;
    }
    path.strip_prefix("/api/cameras/")
        .and_then(|rest| rest.strip_suffix("/stream"))
        .is_some_and(|id| !id.is_empty() && !id.contains('/'))
}

fn is_ws_upgrade(headers: &HeaderMap) -> bool {
    let has = |name: header::HeaderName, token: &str| {
        headers
            .get_all(name)
            .iter()
            .filter_map(|v| v.to_str().ok())
            .flat_map(|v| v.split(','))
            .any(|t| t.trim().eq_ignore_ascii_case(token))
    };
    has(header::UPGRADE, "websocket")
        && has(header::CONNECTION, "upgrade")
        && headers.contains_key(header::SEC_WEBSOCKET_KEY)
        && headers
            .get(header::SEC_WEBSOCKET_VERSION)
            .is_some_and(|v| v.as_bytes() == b"13")
}

/// Un navigateur qui ouvre un WebSocket envoie `Origin` : s'il ne correspond pas à `Host`, la page
/// vient d'ailleurs (détournement de WebSocket entre sites) et on refuse. Le client natif n'en
/// envoie pas.
fn origin_mismatch(headers: &HeaderMap) -> bool {
    let Some(origin) = headers.get(header::ORIGIN) else {
        return false;
    };
    let host = headers.get(header::HOST).and_then(|v| v.to_str().ok());
    let authority = origin
        .to_str()
        .ok()
        .and_then(|o| o.split_once("://").map(|(_, rest)| rest));
    match (authority, host) {
        (Some(a), Some(h)) => !a.eq_ignore_ascii_case(h),
        _ => true,
    }
}

async fn require_session(
    State(state): State<AppState>,
    mut request: Request,
    next: Next,
) -> Response {
    if is_ws_route(request.method(), request.uri().path())
        && is_ws_upgrade(request.headers())
        && origin_mismatch(request.headers())
    {
        let body = ErrorBody {
            error: ApiError::with_detail(ErrorCode::Unauthorized, "origine refusée"),
        };
        return (StatusCode::FORBIDDEN, Json(body)).into_response();
    }
    let via = request
        .extensions()
        .get::<ClientIp>()
        .map(|c| via_of(&state, c.0, request.headers()));
    let session = bearer(request.headers())
        .or_else(|| ws_subprotocol_token(request.method(), request.uri().path(), request.headers()))
        .and_then(|token| state.auth.authenticate_from(token, via));
    if let Some(info) = session {
        request.extensions_mut().insert(info);
        return next.run(request).await;
    }
    // Le jeton de lecture (widget de l'iPhone) : seulement sur les deux routes de lecture, et
    // seulement dans `Authorization` (jamais par le sous-protocole d'un WebSocket). Aucune session
    // n'est posée ; [`ReadOnly`] dit au gestionnaire de l'état de n'en donner que l'essentiel, et
    // à celui des événements de n'en donner aucun.
    if is_read_route(request.method(), request.uri().path()) {
        if let Some(token) = bearer(request.headers()) {
            // Le jeton d'une personne désactivée ne vaut plus rien.
            if state
                .hub
                .verify_read_token(token)
                .is_some_and(|t| state.auth.accounts.is_active(&t.user_id))
            {
                request.extensions_mut().insert(ReadOnly);
                return next.run(request).await;
            }
            // Ni session ni jeton de lecture. Rien ne distingue une session expirée d'un essai :
            // la pause (250 ms, jamais de blocage par adresse : derrière `tailscale serve` tout
            // vient de 127.0.0.1) n'existe donc que s'il y a un jeton de lecture à protéger ;
            // sans widget installé, une session expirée est refusée comme avant, sans attendre.
            if state.hub.any_read_token() {
                let ip = request
                    .extensions()
                    .get::<ClientIp>()
                    .map(|c| c.0.to_string())
                    .unwrap_or_default();
                log::info!(
                    "lecture refusée pour {ip} : session expirée ou jeton de lecture inconnu"
                );
                tokio::time::sleep(FAILURE_PAUSE).await;
            }
        }
    }
    ApiErr(ApiError::new(ErrorCode::Unauthorized)).into_response()
}

/// La requête est acceptée par un jeton de lecture (widget), pas par une session.
#[derive(Clone, Copy)]
pub(super) struct ReadOnly;

/// L'état que reçoit un jeton de lecture : ce dont le widget se sert, rien d'autre. Le jeton est en
/// clair dans le script de l'iPhone : ni règles (leurs webhooks portent des clés), ni exécutions,
/// ni plan, ni caméras.
#[derive(serde::Serialize)]
struct ReadState {
    seq: u64,
    server_time: f64,
    devices: Vec<wire::DeviceView>,
    mode: Option<protocol::mode::HomeMode>,
}

/// Les seules routes qu'ouvre le jeton de lecture (le chemin exact, sans la requête `?…`).
fn is_read_route(method: &axum::http::Method, path: &str) -> bool {
    method == axum::http::Method::GET && (path == "/api/state" || path == wire::EVENTS_PATH)
}

/// Qui fait une requête acceptée par un jeton de session **ou** par un jeton de mode.
struct Actor {
    user_id: String,
    /// `true` : le jeton de mode d'un raccourci ; `false` : une session.
    by_mode_token: bool,
    /// La session, quand c'en est une.
    session: Option<SessionInfo>,
    /// Le jeton de mode, quand c'en est un (pour dire de quel téléphone vient le raccourci).
    token: Option<TokenInfo>,
}

/// Qui est l'auteur d'une requête de mode ou de présence, pour le journal d'audit.
fn actor_who(state: &AppState, actor: &Actor, ip: std::net::IpAddr, headers: &HeaderMap) -> Who {
    if let Some(session) = &actor.session {
        return session_who(state, session, Some(ip), headers);
    }
    let mut who = Who::user(
        &actor.user_id,
        state.auth.accounts.display_name(&actor.user_id),
    );
    who.ip = Some(ip.to_string());
    who.via = Some(via_of(state, ip, headers));
    if let Some(token) = &actor.token {
        // Le téléphone d'où le raccourci a été préparé, sinon le libellé du jeton.
        who.connection = token
            .installation_id
            .as_deref()
            .and_then(|id| {
                state
                    .auth
                    .sessions
                    .connections()
                    .iter()
                    .find(|c| !c.unknown && c.id == id)
                    .map(conn_ref)
            })
            .or_else(|| {
                (!token.label.is_empty()).then(|| ConnRef::new(None, &token.label, "shortcut"))
            });
    }
    who
}

/// Reconnaît l'auteur d'une requête `PUT /api/mode` ou `PUT /api/presence`. Le jeton est lu dans
/// `Authorization` seulement, jamais dans l'URL, et n'est jamais journalisé. Il est vérifié
/// **d'abord** : un bon jeton n'est jamais refusé, même derrière `tailscale serve` où toutes les
/// connexions viennent de 127.0.0.1 et où un compteur d'échecs par adresse serait partagé par tout
/// le monde. Un échec n'est que compté au journal et retardé de 250 ms (le jeton fait 256 bits :
/// l'essai en force est sans espoir). Le jeton d'une personne désactivée est refusé.
async fn authenticate_mode_request(
    state: &AppState,
    ip: std::net::IpAddr,
    what: &str,
    headers: &HeaderMap,
) -> ApiResult<Actor> {
    let Some(token) = bearer(headers).map(str::to_owned) else {
        return Err(ApiError::new(ErrorCode::Unauthorized).into());
    };
    if let Some(session) = state.auth.authenticate(&token) {
        return Ok(Actor {
            user_id: session.user_id.clone(),
            by_mode_token: false,
            session: Some(session),
            token: None,
        });
    }
    if let Some(owner) = state
        .hub
        .verify_mode_token(&token)
        .filter(|t| state.auth.accounts.is_active(&t.user_id))
    {
        return Ok(Actor {
            user_id: owner.user_id.clone(),
            by_mode_token: true,
            session: None,
            token: Some(owner),
        });
    }
    log::warn!("{what} refusé pour {ip} : jeton invalide");
    tokio::time::sleep(FAILURE_PAUSE).await;
    Err(ApiError::new(ErrorCode::Unauthorized).into())
}

/// `PUT /api/mode` : change le mode de la maison. Accepte un jeton de session (clients) **ou** le
/// jeton de mode d'une personne (Raccourcis de l'iPhone), qui ne vaut que pour cette route et
/// `PUT /api/presence`. L'authentification passe avant la lecture du corps. Le mode reste commun à
/// toute la maison ; le journal technique dit quelle personne l'a demandé.
async fn put_mode(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    request: Request,
) -> ApiResult<Json<ModeResponse>> {
    let actor =
        authenticate_mode_request(&state, ip, "changement de mode", request.headers()).await?;
    require(&state, &actor.user_id, Capability::ChangeMode)?;
    let who = actor_who(&state, &actor, ip, request.headers());
    let ApiBytes(bytes) = ApiBytes::from_request(request, &()).await?;
    let ModeRequest { mode, source } = serde_json::from_slice(&bytes).map_err(|_| {
        ApiErr(ApiError::with_detail(
            ErrorCode::BadRequest,
            "mode attendu : present, absent, nuit ou vacances",
        ))
    })?;
    // La source annoncée n'est retenue que si le jeton la permet (un raccourci ne peut pas se
    // dire « automatisation », une session pas « raccourci ») ; un ancien client n'en dit rien.
    let source = ModeSource::claimed(source, actor.by_mode_token);
    let hub = state.hub.clone();
    let label = source.label();
    let cause = ModeCause {
        who,
        origin: Origin::of(&source),
        detail: match &source {
            ModeSource::Web => Some("l'app web".to_string()),
            ModeSource::Desktop => Some("l'app Mac".to_string()),
            _ => None,
        },
    };
    let changed = blocking(move || hub.set_mode_as(mode, source, cause)).await?;
    let who = state
        .auth
        .accounts
        .display_name(&actor.user_id)
        .unwrap_or_else(|| "?".into());
    log::info!(
        "mode demandé par {who} depuis {ip} ({}, {label}) : {}",
        if actor.by_mode_token {
            "jeton de mode"
        } else {
            "session"
        },
        mode.label()
    );
    Ok(Json(ModeResponse { mode, changed }))
}

/// `PUT /api/presence` `{"state": "home" | "away"}` : la personne dit où elle est (raccourcis « Je
/// rentre » et « Je pars »). Mêmes jetons que `PUT /api/mode`. Le serveur retient seulement ce
/// que chacun a déclaré. Avec un jeton de mode (les raccourcis), le mode de la maison suit la règle
/// de `presence::auto_mode` (et de l'interrupteur du mode automatique) ; une session ne fait que
/// déclarer.
async fn put_presence(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    request: Request,
) -> ApiResult<Json<PresenceResponse>> {
    let actor = authenticate_mode_request(&state, ip, "présence", request.headers()).await?;
    require(&state, &actor.user_id, Capability::ChangeMode)?;
    let who = actor_who(&state, &actor, ip, request.headers());
    let ApiBytes(bytes) = ApiBytes::from_request(request, &()).await?;
    let PresenceRequest { state: wanted } = serde_json::from_slice(&bytes).map_err(|_| {
        ApiErr(ApiError::with_detail(
            ErrorCode::BadRequest,
            "état attendu : home ou away",
        ))
    })?;
    let source = if actor.by_mode_token {
        crate::presence::Source::Shortcut
    } else {
        crate::presence::Source::Session
    };
    let hub = state.hub.clone();
    let user_id = actor.user_id.clone();
    let changed = blocking(move || hub.declare_presence(&user_id, wanted, source)).await?;
    audit(
        &state,
        Entry::new(Action::Presence, &who).target(match wanted {
            crate::presence::Whereabouts::Home => "home",
            crate::presence::Whereabouts::Away => "away",
        }),
    )
    .await;
    // Un raccourci « Je pars » ou « Je rentre » change le mode selon `presence::auto_mode` (Absent
    // depuis Présent seulement, Présent depuis Absent ou Vacances, jamais depuis Nuit). Interrupteur
    // « Changer le mode de la maison selon la présence » éteint : directement, comme avant. Allumé :
    // un départ n'arme la maison que si personne d'autre n'est à la maison. Une session, elle, ne
    // fait que déclarer.
    let followed = if actor.by_mode_token {
        let hub = state.hub.clone();
        let state_for_accounts = state.clone();
        let user_id = actor.user_id.clone();
        let who = who.clone();
        Some(
            blocking(move || {
                hub.follow_presence(
                    &user_id,
                    wanted,
                    |id| state_for_accounts.auth.accounts.is_active(id),
                    &who,
                )
            })
            .await?,
        )
    } else {
        None
    };
    // La réponse dit toujours ce qu'est devenue la maison : « Je pars » ne doit jamais laisser croire
    // qu'elle est armée quand quelqu'un d'autre est déclaré à la maison.
    let (mode, message) = match &followed {
        Some(f) => {
            let names: Vec<String> = f
                .others_home
                .iter()
                .filter_map(|id| state.auth.accounts.display_name(id))
                .collect();
            (f.mode, crate::presence::message(wanted, f, &names))
        }
        None => (
            state.hub.mode(),
            "C'est noté : la maison ne change pas de mode.".to_string(),
        ),
    };
    let who = state
        .auth
        .accounts
        .display_name(&actor.user_id)
        .unwrap_or_else(|| "?".into());
    log::info!(
        "présence déclarée par {who} depuis {ip} : {}",
        match wanted {
            crate::presence::Whereabouts::Home => "à la maison",
            crate::presence::Whereabouts::Away => "partie",
        }
    );
    Ok(Json(PresenceResponse {
        state: wanted,
        changed,
        mode,
        message,
    }))
}

/// Corps de `PUT /api/presence`.
#[derive(serde::Deserialize)]
struct PresenceRequest {
    state: crate::presence::Whereabouts,
}

/// Réponse de `PUT /api/presence` (200). `changed` est faux si la personne l'avait déjà dit ;
/// `mode` est le mode actuel de la maison et `message` une phrase française qui dit ce qui s'est
/// passé (le raccourci l'affiche telle quelle).
#[derive(serde::Serialize)]
struct PresenceResponse {
    state: crate::presence::Whereabouts,
    changed: bool,
    mode: protocol::mode::HomeMode,
    message: String,
}

// ---------------------------------------------------------------------------
// Présence par le Wi-Fi de la box (voir `wifi/` et `hub/wifi.rs`)
// ---------------------------------------------------------------------------

fn box_link(link: crate::wifi::Link) -> protocol::presence::BoxLink {
    use crate::wifi::Link;
    use protocol::presence::BoxLink;
    match link {
        Link::None => BoxLink::None,
        Link::Ok => BoxLink::Ok,
        Link::Unreachable => BoxLink::Unreachable,
        Link::Refused => BoxLink::Refused,
        Link::NoSession => BoxLink::NoSession,
    }
}

/// `GET /api/presence/people` : qui est à la maison (prénoms et états seulement), et si le mode suit
/// la présence. Jamais un nom de téléphone, une adresse ou une personne désactivée.
async fn get_people(
    State(state): State<AppState>,
    Extension(session): Extension<SessionInfo>,
) -> Json<protocol::presence::PeopleView> {
    use protocol::presence::{PeopleView, PersonPresence, Where};
    let status = state.hub.wifi().status();
    let mut people: Vec<PersonPresence> = state
        .hub
        .presence_of(&state.auth.accounts)
        .into_iter()
        .filter_map(|d| {
            Some(PersonPresence {
                name: state.auth.accounts.display_name(&d.user_id)?,
                state: match d.state {
                    crate::presence::Whereabouts::Home => Where::Home,
                    crate::presence::Whereabouts::Away => Where::Away,
                },
                since: d.since,
                me: d.user_id == session.user_id,
            })
        })
        .collect();
    // Ceux qui sont là d'abord, puis par prénom : un ordre qui ne change pas d'un relevé à l'autre.
    people.sort_by(|a, b| {
        (a.state != Where::Home, a.name.to_lowercase())
            .cmp(&(b.state != Where::Home, b.name.to_lowercase()))
    });
    Json(PeopleView {
        people,
        auto_mode: status.auto_mode,
        box_link: box_link(status.link),
        updated_at: status.last_ok,
    })
}

fn phones_view(state: &AppState, user_id: &str) -> protocol::presence::PhonesView {
    let status = state.hub.wifi().status();
    protocol::presence::PhonesView {
        linked: status.linked,
        box_link: box_link(status.link),
        name: state
            .auth
            .accounts
            .display_name(user_id)
            .unwrap_or_default(),
        mine: state.hub.wifi().phone_of(user_id),
        also: state
            .hub
            .wifi()
            .phones_of(user_id)
            .into_iter()
            .skip(1)
            .collect(),
        // Un membre ne voit que des noms de téléphones encore libres.
        free: state.hub.wifi().free_hosts(true),
    }
}

/// `GET /api/wifi/phones` : les téléphones vus sur le Wi-Fi et pas encore attribués (leur **nom**
/// seulement), et le sien. « Lequel est ton téléphone ? » s'appuie dessus.
async fn get_phones(
    State(state): State<AppState>,
    Extension(session): Extension<SessionInfo>,
) -> Json<protocol::presence::PhonesView> {
    Json(phones_view(&state, &session.user_id))
}

/// `POST /api/wifi/refresh` : relève la box maintenant (au plus une fois toutes les 10 secondes) et
/// rend la même chose que `GET /api/wifi/phones`.
async fn refresh_phones(
    State(state): State<AppState>,
    Extension(session): Extension<SessionInfo>,
) -> ApiResult<Json<protocol::presence::PhonesView>> {
    let hub = state.hub.clone();
    let st = state.clone();
    blocking(move || {
        hub.wifi_poll(&st.auth.accounts, false);
        Ok(())
    })
    .await?;
    Ok(Json(phones_view(&state, &session.user_id)))
}

/// `PUT /api/wifi/phone` `{"phone": "nom" | null, "add": false}` : la personne choisit son téléphone
/// (ou les retire tous). Avec `"add": true`, le téléphone s'ajoute aux siens (le même téléphone vu
/// sur l'autre réseau Wi-Fi de la box). Ne concerne que son propre compte. 404 : ce nom n'est pas
/// dans les téléphones libres ; 409 : un autre compte l'a déjà, ou elle en a déjà le maximum.
async fn put_phone(
    State(state): State<AppState>,
    Ctx(who): Ctx,
    Extension(session): Extension<SessionInfo>,
    ApiJson(choice): ApiJson<protocol::presence::PhoneChoice>,
) -> ApiResult<Json<protocol::presence::PhonesView>> {
    use crate::wifi::AssignError;
    if !state.hub.wifi().status().linked {
        return Err(ApiError::with_detail(
            ErrorCode::Unavailable,
            "aucune box n'est reliée à Ostal Server",
        )
        .into());
    }
    let hub = state.hub.clone();
    let user_id = session.user_id.clone();
    let name = state
        .auth
        .accounts
        .display_name(&user_id)
        .unwrap_or_default();
    let result = blocking(move || {
        match (choice.phone.as_deref(), choice.add) {
            (Some(phone), true) => hub.wifi_add_phone(&user_id, phone, true, &who, &name),
            (phone, _) => hub.wifi_assign(&user_id, phone, true, &who, &name),
        }
        .map_err(|e| match e {
            AssignError::NotFree => ApiError::with_detail(
                ErrorCode::NotFound,
                "ce téléphone n'est plus vu sur le Wi-Fi : actualisez la liste",
            ),
            AssignError::Taken => {
                ApiError::with_detail(ErrorCode::Busy, "ce téléphone a déjà un propriétaire")
            }
            AssignError::TooMany => ApiError::with_detail(
                ErrorCode::Busy,
                "vous avez déjà le nombre maximal de téléphones",
            ),
            AssignError::NotMine => ApiError::new(ErrorCode::NotFound),
            AssignError::Storage => ApiError::new(ErrorCode::Internal),
        })
    })
    .await;
    result?;
    Ok(Json(phones_view(&state, &session.user_id)))
}

async fn logout(
    State(state): State<AppState>,
    Ctx(who): Ctx,
    Extension(session): Extension<SessionInfo>,
) -> ApiResult<StatusCode> {
    let (auth, hub) = (state.auth.clone(), state.hub.clone());
    let result = blocking(move || {
        let connection = auth.sessions.connection_of(&session.id);
        let revoked = auth.sessions.revoke(&session.id);
        // Ses notifications s'arrêtent avec elle (ses raccourcis, son widget et ses agents, non :
        // c'est « Retirer l'accès » depuis un autre appareil qui les coupe).
        let silenced = connection.map_or(Ok(0), |connection| {
            hub.push()
                .drop_connection(Some(&session.user_id), &connection, &[])
        });
        revoked
            .and_then(|_| silenced.map_err(|_| anyhow::anyhow!("abonnement non oublié")))
            .map_err(|e| {
                log::error!("déconnexion non enregistrée : {e:#}");
                ApiError::with_detail(
                    ErrorCode::Internal,
                    "la déconnexion n'a pas pu être enregistrée sur le serveur (disque plein ?)",
                )
            })
    })
    .await;
    let name = who
        .connection
        .as_ref()
        .map_or_else(String::new, |c| c.name.clone());
    audit(
        &state,
        Entry::new(Action::ConnectionCut, &who)
            .target(name)
            .detail("logout")
            .outcome(&result),
    )
    .await;
    result?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /api/me` : le compte ouvert, son rôle et ce qu'il peut faire. Les apps s'en servent pour ne
/// pas proposer ce qui serait refusé ; le refus, lui, est toujours décidé ici, route par route.
async fn me(
    State(state): State<AppState>,
    Extension(session): Extension<SessionInfo>,
) -> Json<wire::MeView> {
    use crate::security::account::Role;
    let rights = state.hub.rights();
    Json(wire::MeView {
        name: state
            .auth
            .accounts
            .display_name(&session.user_id)
            .unwrap_or_default(),
        admin: rights.role(&session.user_id) == Some(Role::Admin),
    })
}

/// `GET /api/me/installations` : les connexions ouvertes sur le compte de la personne (jamais
/// celles des autres), la plus récente d'abord.
async fn my_connections(
    State(state): State<AppState>,
    Extension(session): Extension<SessionInfo>,
) -> Json<ConnectionsResponse> {
    let connections = state
        .auth
        .sessions
        .connections()
        .into_iter()
        .filter(|c| c.user_id == session.user_id)
        .map(|c| ConnectionView {
            current: c.session_id == session.id,
            id: c.id,
            name: c.name,
            kind: c.kind,
            device: c.device,
            last_seen: c.last_seen,
            via: c.via,
            unknown: c.unknown,
        })
        .collect();
    Json(ConnectionsResponse { connections })
}

/// `DELETE /api/me/installations/{id}` : coupe une connexion de la personne. Son jeton de session,
/// ses raccourcis, son widget et les agents d'IA qu'elle a créés cessent de marcher tout de suite ;
/// ses flux ouverts se ferment (voir `net::cut`). Les connexions des autres comptes ne se coupent
/// pas d'ici (404, comme si elles n'existaient pas).
async fn cut_connection(
    State(state): State<AppState>,
    Ctx(who): Ctx,
    Extension(session): Extension<SessionInfo>,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    let (auth, hub) = (state.auth.clone(), state.hub.clone());
    let cut = blocking(move || {
        super::cut::cut_connection(&auth, Some(&hub), Some(&session.user_id), &id, &who)
    })
    .await?;
    if !cut {
        return Err(ApiError::new(ErrorCode::NotFound).into());
    }
    log::info!("connexion coupée par son propriétaire");
    Ok(StatusCode::NO_CONTENT)
}

// ---------------------------------------------------------------------------
// État, plan, règles
// ---------------------------------------------------------------------------

/// L'état complet pour une session, réduit ([`ReadState`]) pour un jeton de lecture.
async fn full_state(
    State(state): State<AppState>,
    read_only: Option<Extension<ReadOnly>>,
    session: Option<Extension<SessionInfo>>,
) -> Response {
    let full: Snapshot = state.hub.current_snapshot();
    if let (None, Some(Extension(session))) = (read_only, session) {
        return seen_by(&state, &session.user_id, full);
    }
    Json(ReadState {
        seq: full.seq,
        server_time: full.server_time,
        devices: full.devices,
        mode: full.mode,
    })
    .into_response()
}

/// Un JSON qui porte des règles, tel que cette personne peut le voir ([`hide_webhooks`]).
fn seen_by(state: &AppState, user_id: &str, full: impl serde::Serialize) -> Response {
    if state.hub.rights().sees_webhooks(user_id) {
        return Json(full).into_response();
    }
    match serde_json::to_value(full) {
        Ok(mut value) => {
            hide_webhooks(&mut value);
            Json(value).into_response()
        }
        Err(_) => ApiErr(ApiError::new(ErrorCode::Internal)).into_response(),
    }
}

async fn rule_runs(State(state): State<AppState>) -> Json<Vec<wire::RuleRunView>> {
    Json(state.hub.rule_runs())
}

/// Les caméras : identifiant, nom, état, codec. Jamais d'adresse ni de mot de passe. Aucune route
/// d'écriture : on les gère depuis la fenêtre du serveur.
async fn get_cameras(State(state): State<AppState>) -> Json<CamerasResponse> {
    Json(CamerasResponse {
        cameras: state.hub.cameras(),
    })
}

async fn get_plan(State(state): State<AppState>) -> Json<TextIds<HomePlan>> {
    Json(TextIds(state.hub.plan()))
}

/// Le client Mac enregistre le plan à chaque retouche : une ligne au journal par connexion et par
/// tranche de ce délai (la première), pas une par meuble déplacé.
const PLAN_LOG_WINDOW_S: f64 = 300.0;

async fn put_plan(
    State(state): State<AppState>,
    Ctx(who): Ctx,
    Extension(session): Extension<SessionInfo>,
    ApiJson(TextIds(plan)): ApiJson<TextIds<HomePlan>>,
) -> ApiResult<Json<TextIds<HomePlan>>> {
    require(&state, &session.user_id, Capability::EditPlan)?;
    let hub = state.hub.clone();
    let before = state.hub.plan();
    let result = blocking(move || hub.set_plan(plan)).await;
    let after = state.hub.plan();
    // Un plan renvoyé à l'identique n'est pas un changement.
    if result.is_err() || after != before {
        let word = if result.is_ok() { "ok" } else { "error" };
        audit_throttled(
            &state,
            format!("plan:{word}:{}", session.id),
            PLAN_LOG_WINDOW_S,
            Entry::new(Action::PlanChanged, &who).outcome(&result),
        )
        .await;
    }
    result?;
    Ok(Json(TextIds(after)))
}

async fn get_rules(
    State(state): State<AppState>,
    Extension(session): Extension<SessionInfo>,
) -> Response {
    seen_by(&state, &session.user_id, TextIds(state.hub.rules()))
}

/// Une règle porte l'adresse cachée : la garder effacerait la vraie.
fn has_hidden_webhook(rules: &RuleSet) -> bool {
    use protocol::automation::Action::Webhook;
    rules
        .rules
        .iter()
        .flat_map(|r| &r.actions)
        .any(|a| matches!(a, Webhook { url, .. } if url == HIDDEN_WEBHOOK))
}

async fn put_rules(
    State(state): State<AppState>,
    Ctx(who): Ctx,
    Extension(session): Extension<SessionInfo>,
    ApiJson(TextIds(rules)): ApiJson<TextIds<RuleSet>>,
) -> ApiResult<Json<TextIds<RuleSet>>> {
    require(&state, &session.user_id, Capability::EditAutomations)?;
    if has_hidden_webhook(&rules) {
        return Err(ApiError::with_detail(
            ErrorCode::BadRequest,
            "cette app montre encore les règles sans leurs adresses web : fermez-la et rouvrez-la",
        )
        .into());
    }
    let hub = state.hub.clone();
    let result = blocking({
        let who = who.clone();
        move || hub.set_rules_by(rules, &who)
    })
    .await;
    audit(
        &state,
        Entry::new(Action::AutomationChanged, &who).outcome(&result),
    )
    .await;
    result?;
    Ok(Json(TextIds(state.hub.rules())))
}

async fn test_rule(
    State(state): State<AppState>,
    Ctx(who): Ctx,
    Extension(session): Extension<SessionInfo>,
    Path(id): Path<String>,
) -> ApiResult<Response> {
    require(&state, &session.user_id, Capability::EditAutomations)?;
    let id = parse_id(&id)?;
    let name = state
        .hub
        .rules()
        .rules
        .iter()
        .find(|r| r.id == id)
        .map(|r| r.name.clone());
    let result = state.hub.test_rule(id);
    audit(
        &state,
        Entry::new(Action::AutomationTested, &who)
            .target(name.unwrap_or_default())
            .outcome(&result),
    )
    .await;
    result?;
    Ok(accepted())
}

// ---------------------------------------------------------------------------
// Appareils
// ---------------------------------------------------------------------------

async fn pair(
    State(state): State<AppState>,
    Ctx(who): Ctx,
    Extension(session): Extension<SessionInfo>,
    ApiJson(request): ApiJson<PairRequest>,
) -> ApiResult<Response> {
    require(&state, &session.user_id, Capability::Pair)?;
    // Le code d'appairage est un secret : il n'entre jamais au journal d'audit.
    let result = state.hub.pair(&request.code);
    audit(
        &state,
        Entry::new(Action::DevicePaired, &who).outcome(&result),
    )
    .await;
    result?;
    Ok(accepted())
}

async fn retry(
    State(state): State<AppState>,
    Extension(session): Extension<SessionInfo>,
    Path(id): Path<String>,
) -> ApiResult<Response> {
    require(&state, &session.user_id, Capability::ControlDevices)?;
    state.hub.retry(parse_id(&id)?)?;
    Ok(accepted())
}

async fn forget(
    State(state): State<AppState>,
    Ctx(who): Ctx,
    Extension(session): Extension<SessionInfo>,
    Path(id): Path<String>,
) -> ApiResult<Response> {
    require(&state, &session.user_id, Capability::Pair)?;
    let id = parse_id(&id)?;
    let name = state.hub.device_name(id);
    let result = state.hub.forget(id);
    audit(
        &state,
        Entry::new(Action::DeviceRemoved, &who)
            .target(name.unwrap_or_default())
            .outcome(&result),
    )
    .await;
    result?;
    Ok(accepted())
}

async fn customize(
    State(state): State<AppState>,
    Extension(session): Extension<SessionInfo>,
    Path(id): Path<String>,
    ApiJson(request): ApiJson<CustomizeRequest>,
) -> ApiResult<Response> {
    require(&state, &session.user_id, Capability::EditPlan)?;
    state.hub.customize(parse_id(&id)?, request)?;
    Ok(accepted())
}

/// Le corps d'une commande : l'ordre, et sa date limite si le client en donne une.
#[derive(serde::Deserialize)]
struct Dated<T> {
    #[serde(flatten)]
    order: T,
    #[serde(flatten)]
    deadline: CommandDeadline,
}

/// Un ordre resté bloqué en route (réseau figé, Mac endormi) ne s'exécute pas des minutes plus tard :
/// la personne a déjà lu « ordre non confirmé ».
fn check_deadline(deadline: CommandDeadline) -> ApiResult<()> {
    match deadline.valid_until {
        Some(limit) if crate::events::now_unix() > limit => Err(ApiErr(ApiError::with_detail(
            ErrorCode::BadRequest,
            "ordre arrivé trop tard : il n'a pas été exécuté",
        ))),
        _ => Ok(()),
    }
}

/// Au-delà, on n'attend plus la réponse de l'appareil (une commande Matter est bornée à 30 s, un
/// ordre Somfy peut attendre son tour).
const COMMAND_RESULT_LIMIT: std::time::Duration = std::time::Duration::from_secs(90);

/// Note le départ d'une commande acceptée, attend sa fin, l'écrit au journal, puis la dit aux apps.
async fn follow_command(
    hub: std::sync::Arc<crate::hub::Hub>,
    mut shutdown: tokio::sync::watch::Receiver<bool>,
    node_id: u64,
    entry: Entry,
    sent: Tracked,
) {
    let log = hub.audit().clone();
    let record = |entry: Entry| {
        let log = log.clone();
        tokio::task::spawn_blocking(move || log.record(entry))
    };
    // Notée dès le départ : un arrêt brutal du serveur ne perd pas sa trace. La fin la remplace.
    let entry = entry.order(sent.id).result(Outcome::Unconfirmed);
    let _ = record(entry.clone()).await;
    let end = tokio::select! {
        // La fin déjà connue passe avant l'arrêt du serveur.
        biased;
        outcome = tokio::time::timeout(COMMAND_RESULT_LIMIT, sent.outcome) => match outcome {
            Ok(Ok(end)) => end,
            // Abandonné sans réponse. La file d'une extension ne lâche que ce qui n'est pas parti.
            Ok(Err(_)) if protocol::events::is_extension_id(node_id) => {
                End::NotDone("remplacé ou annulé avant son envoi".into())
            }
            Ok(Err(_)) | Err(_) => End::Unknown("ne répond pas".into()),
        },
        // Arrêt du serveur : la ligne du départ reste, « non confirmé ».
        _ = shutdown.changed() => return,
    };
    let (result, detail) = match end {
        End::Done => (Outcome::Ok, None),
        End::NotDone(why) => (Outcome::Error, Some(why)),
        End::Unknown(why) => (Outcome::Unconfirmed, Some(why)),
    };
    let _ = record(entry.result(result)).await;
    hub.publish_command_result(CommandResult {
        command: sent.id,
        node_id,
        ok: result == Outcome::Ok,
        unknown: result == Outcome::Unconfirmed,
        detail,
    });
}

/// La suite d'une commande : refusée tout de suite, elle est notée en échec et l'erreur part ; acceptée,
/// le `202` part aussitôt avec son numéro, et le journal (« non confirmé » d'ici là, à l'heure de
/// l'ordre) comme l'app apprennent la fin quand l'appareil a répondu.
async fn command_reply(
    state: &AppState,
    node_id: u64,
    entry: Entry,
    sent: ApiResult<Tracked>,
) -> ApiResult<Response> {
    let sent = match sent {
        Ok(sent) => sent,
        Err(e) => {
            audit(state, entry.result(Outcome::Error)).await;
            return Err(e);
        }
    };
    let command = sent.id;
    tokio::spawn(follow_command(
        state.hub.clone(),
        state.shutdown.clone(),
        node_id,
        entry,
        sent,
    ));
    let body = CommandAccepted {
        accepted: true,
        command,
    };
    Ok((StatusCode::ACCEPTED, Json(body)).into_response())
}

async fn on_off(
    State(state): State<AppState>,
    Ctx(who): Ctx,
    Extension(session): Extension<SessionInfo>,
    Path(id): Path<String>,
    ApiJson(request): ApiJson<Dated<OnOffRequest>>,
) -> ApiResult<Response> {
    require(&state, &session.user_id, Capability::ControlDevices)?;
    let id = parse_id(&id)?;
    let command = request.order.command;
    let entry = Entry::new(Action::DeviceCommand, &who)
        .target(state.hub.device_name(id).unwrap_or_default())
        .detail(on_off_word(command));
    let sent = check_deadline(request.deadline).and_then(|()| {
        Ok(state
            .hub
            .track(|request| state.hub.set_on_off_for(id, command, request))?)
    });
    command_reply(&state, id, entry, sent).await
}

async fn cover(
    State(state): State<AppState>,
    Ctx(who): Ctx,
    Extension(session): Extension<SessionInfo>,
    Path(id): Path<String>,
    ApiJson(request): ApiJson<Dated<CoverRequest>>,
) -> ApiResult<Response> {
    require(&state, &session.user_id, Capability::ControlDevices)?;
    let id = parse_id(&id)?;
    let command = request.order.command;
    let entry = Entry::new(Action::DeviceCommand, &who)
        .target(state.hub.device_name(id).unwrap_or_default())
        .detail(cover_word(command));
    let sent = check_deadline(request.deadline).and_then(|()| {
        Ok(state.hub.track(|number| {
            state
                .hub
                .set_cover_for(id, command, number, request.deadline.valid_until)
        })?)
    });
    command_reply(&state, id, entry, sent).await
}

// ---------------------------------------------------------------------------
// Historique, export, import
// ---------------------------------------------------------------------------

fn query(
    parsed: Result<Query<HistoryQuery>, axum::extract::rejection::QueryRejection>,
) -> ApiResult<HistoryQuery> {
    parsed.map(|Query(q)| q).map_err(|_| {
        ApiError::with_detail(ErrorCode::BadRequest, "paramètres d'historique invalides").into()
    })
}

async fn history(
    State(state): State<AppState>,
    Path(id): Path<String>,
    q: Result<Query<HistoryQuery>, axum::extract::rejection::QueryRejection>,
) -> ApiResult<Json<HistoryResponse>> {
    let (id, q) = (parse_id(&id)?, query(q)?);
    let hub = state.hub.clone();
    Ok(Json(blocking(move || hub.history(id, &q)).await?))
}

async fn history_csv(
    State(state): State<AppState>,
    Path(id): Path<String>,
    q: Result<Query<HistoryQuery>, axum::extract::rejection::QueryRejection>,
) -> ApiResult<Response> {
    let (id, q) = (parse_id(&id)?, query(q)?);
    let hub = state.hub.clone();
    let csv = blocking(move || hub.history_csv(id, &q)).await?;
    Ok(attachment(
        "text/csv; charset=utf-8",
        &format!("matter-{id:016X}.csv"),
        csv,
    ))
}

async fn clear_history(
    State(state): State<AppState>,
    Ctx(who): Ctx,
    Extension(session): Extension<SessionInfo>,
    Path(id): Path<String>,
) -> ApiResult<Response> {
    require(&state, &session.user_id, Capability::EraseRecords)?;
    let id = parse_id(&id)?;
    let name = state.hub.device_name(id);
    let result = state.hub.clear_history(id);
    audit(
        &state,
        Entry::new(Action::HistoryCleared, &who)
            .target(name.unwrap_or_default())
            .outcome(&result),
    )
    .await;
    result?;
    Ok(accepted())
}

fn attachment(content_type: &'static str, file_name: &str, body: String) -> Response {
    let mut response = Response::new(Body::from(body));
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    // Le nom vient du serveur (date, identifiant en hexadécimal) : pas de caractère à échapper.
    if let Ok(v) = HeaderValue::from_str(&format!("attachment; filename=\"{file_name}\"")) {
        headers.insert(header::CONTENT_DISPOSITION, v);
    }
    response
}

async fn export(
    State(state): State<AppState>,
    Ctx(who): Ctx,
    Extension(session): Extension<SessionInfo>,
) -> ApiResult<Response> {
    require(&state, &session.user_id, Capability::ExportImport)?;
    let hub = state.hub.clone();
    let result = blocking(move || hub.export()).await;
    audit(&state, Entry::new(Action::Export, &who).outcome(&result)).await;
    let (name, text) = result?;
    log::warn!("export de la sauvegarde complète (clés privées en clair) demandé");
    Ok(attachment(wire::EXPORT_CONTENT_TYPE, &name, text))
}

/// `POST /api/import` : `?dry_run=1` valide et résume la sauvegarde sans rien engager.
#[derive(serde::Deserialize, Default)]
struct ImportQuery {
    #[serde(default)]
    dry_run: Option<String>,
    /// `replace_identity=1` : accepte une sauvegarde d'une autre identité Matter (fabric).
    #[serde(default)]
    replace_identity: Option<String>,
}

async fn import(
    State(state): State<AppState>,
    Ctx(who): Ctx,
    Extension(session): Extension<SessionInfo>,
    q: Result<Query<ImportQuery>, axum::extract::rejection::QueryRejection>,
    request: Request,
) -> ApiResult<Response> {
    // Avant de lire le corps : il peut faire 128 Mo.
    require(&state, &session.user_id, Capability::ExportImport)?;
    let ApiBytes(body) = ApiBytes::from_request(request, &()).await?;
    let flag = |value: Option<String>, name: &str| match value.as_deref() {
        None | Some("0" | "false" | "") => Ok(false),
        Some("1" | "true") => Ok(true),
        Some(_) => Err(ApiError::with_detail(
            ErrorCode::BadRequest,
            format!("paramètre {name} invalide"),
        )),
    };
    let (dry_run, replace_identity) = match q {
        Ok(Query(q)) => (
            flag(q.dry_run, "dry_run")?,
            flag(q.replace_identity, "replace_identity")?,
        ),
        Err(_) => {
            return Err(
                ApiError::with_detail(ErrorCode::BadRequest, "paramètre dry_run invalide").into(),
            )
        }
    };
    let hub = state.hub.clone();
    let result = blocking(move || {
        let text = std::str::from_utf8(&body).map_err(|_| {
            ApiError::with_detail(
                ErrorCode::InvalidImport,
                "le fichier n'est pas du texte JSON",
            )
        })?;
        if dry_run {
            hub.inspect_import(text).map(|(summary, identity)| {
                (
                    StatusCode::OK,
                    ImportResponse {
                        summary,
                        restarting: false,
                        identity: Some(identity),
                    },
                )
            })
        } else {
            hub.stage_import(text, replace_identity)
                .map(|(summary, identity)| {
                    (
                        StatusCode::ACCEPTED,
                        ImportResponse {
                            summary,
                            restarting: true,
                            identity: Some(identity),
                        },
                    )
                })
        }
    })
    .await;
    // Seul un vrai import est écrit au journal, pas la simple vérification (`dry_run`).
    if !dry_run {
        audit(&state, Entry::new(Action::Import, &who).outcome(&result)).await;
    }
    let response = result?;
    Ok((response.0, Json(response.1)).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tower::ServiceExt;

    fn mini_router() -> Router {
        async fn raw(ApiBytes(body): ApiBytes) -> StatusCode {
            assert!(body.len() <= 8);
            StatusCode::NO_CONTENT
        }
        Router::new()
            .route("/raw", post(raw).layer(DefaultBodyLimit::max(8)))
            .route("/only-get", get(|| async { "ok" }))
            .layer(middleware::map_response(json_errors))
    }

    async fn send(method: &str, path: &str, body: &'static [u8]) -> Response {
        mini_router()
            .oneshot(
                Request::builder()
                    .method(method)
                    .uri(path)
                    .body(Body::from(body))
                    .unwrap(),
            )
            .await
            .unwrap()
    }

    async fn error_code(response: Response) -> (StatusCode, String, Option<HeaderValue>) {
        let status = response.status();
        let allow = response.headers().get(header::ALLOW).cloned();
        let content_type = response.headers().get(header::CONTENT_TYPE).cloned();
        assert_eq!(
            content_type.as_ref().map(|v| v.as_bytes()),
            Some(&b"application/json"[..])
        );
        let bytes = axum::body::to_bytes(response.into_body(), 4096)
            .await
            .unwrap();
        let body: ErrorBody = serde_json::from_slice(&bytes).unwrap();
        (status, format!("{:?}", body.error.code), allow)
    }

    #[test]
    fn payload_too_large_and_method_not_allowed_use_the_protocol_format() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            // Corps brut trop gros (l'import) : 413 au format du protocole, plus du texte.
            let (status, code, _) = error_code(send("POST", "/raw", b"123456789").await).await;
            assert_eq!((status.as_u16(), code.as_str()), (413, "PayloadTooLarge"));
            assert_eq!(send("POST", "/raw", b"12345678").await.status(), 204);
            // Mauvaise méthode : 405 avec un corps JSON, et l'en-tête Allow est conservé.
            let (status, code, allow) = error_code(send("DELETE", "/only-get", b"").await).await;
            assert_eq!((status.as_u16(), code.as_str()), (405, "MethodNotAllowed"));
            assert!(allow.unwrap().to_str().unwrap().contains("GET"));
        });
    }

    /// Un hub de test, une commande suivie (`node_id` 7), et ce que `then` en fait. Rend la ligne du
    /// journal pendant l'attente, celle de la fin, et l'événement envoyé aux apps.
    async fn followed(
        name: &str,
        then: impl FnOnce(u64, tokio::sync::watch::Sender<bool>),
    ) -> (Outcome, Outcome, Option<serde_json::Value>) {
        let dir = std::env::temp_dir().join(format!("ostal-follow-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (hub, _commands) = crate::hub::tests::hub_with(&dir, 16);
        let hub = std::sync::Arc::new(hub);
        let only = || {
            let lines = hub.audit().read(&crate::audit::Filter::default());
            assert!(lines.len() <= 1, "une seule ligne par ordre : {lines:?}");
            lines.first().map(|l| l.result)
        };
        let mut rx = hub.subscribe().rx;
        let sent = hub.track(|_| Ok(())).unwrap();
        let command = sent.id;
        let (stop, shutdown) = tokio::sync::watch::channel(false);
        let entry = Entry::new(Action::DeviceCommand, &Who::default()).target("Lampe");
        let task = tokio::spawn(follow_command(hub.clone(), shutdown, 7, entry, sent));
        let mut departure = None;
        for _ in 0..200 {
            departure = only();
            if departure.is_some() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        then(command, stop);
        task.await.unwrap();
        let told = rx.try_recv().ok().map(|json| {
            let told: serde_json::Value = serde_json::from_str(&json).unwrap();
            assert_eq!(told["event"]["command"], command.to_string());
            told["event"].clone()
        });
        let end = only().unwrap();
        std::fs::remove_dir_all(dir).unwrap();
        (departure.expect("notée dès le départ"), end, told)
    }

    fn device_says(
        result: anyhow::Result<()>,
    ) -> impl FnOnce(u64, tokio::sync::watch::Sender<bool>) {
        move |id, _| crate::cover_reply::answer_device(crate::cover_reply::take(id), &result)
    }

    /// Le journal et l'app disent la même chose : exécuté, refusé, ou « on ne sait pas ».
    #[tokio::test]
    async fn the_end_of_a_command_is_the_same_in_the_log_and_in_the_app() {
        let (departure, end, told) = followed("ok", device_says(Ok(()))).await;
        assert_eq!((departure, end), (Outcome::Unconfirmed, Outcome::Ok));
        assert_eq!(told.unwrap()["ok"], true);

        let refused = Err(crate::cover_reply::NotDone::Refused(1).into());
        let (_, end, told) = followed("refused", device_says(refused)).await;
        let told = told.unwrap();
        assert_eq!(end, Outcome::Error);
        assert_eq!(
            (&told["ok"], &told["unknown"]),
            (&false.into(), &serde_json::Value::Null)
        );
        assert_eq!(told["detail"], "l'appareil a refusé l'ordre");

        let offline = Err(crate::automation::Undelivered::NotConnected.into());
        let (_, end, told) = followed("offline", device_says(offline)).await;
        let told = told.unwrap();
        assert_eq!(end, Outcome::Error);
        assert_eq!(
            (&told["ok"], &told["unknown"]),
            (&false.into(), &serde_json::Value::Null)
        );

        let silent = Err(anyhow::anyhow!("pas de réponse à la commande"));
        let (_, end, told) = followed("silent", device_says(silent)).await;
        let told = told.unwrap();
        assert_eq!(end, Outcome::Unconfirmed);
        assert_eq!(
            (&told["ok"], &told["unknown"]),
            (&false.into(), &true.into())
        );
    }

    /// Le serveur s'arrête pendant l'attente : jamais « réussi », la fin est inconnue.
    #[tokio::test]
    async fn a_command_cut_by_the_shutdown_stays_unconfirmed() {
        let (departure, end, told) = followed("stop", |_, stop| {
            stop.send(true).unwrap();
        })
        .await;
        assert_eq!(
            (departure, end),
            (Outcome::Unconfirmed, Outcome::Unconfirmed)
        );
        assert_eq!(told, None);
    }
}
