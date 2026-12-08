//! Les routes des extensions, sous le même jeton de session que le reste. **Lecture seule** : les
//! extensions (Météo extérieure, Volets Somfy, Bbox, Électricité, Gaz) s'activent et se règlent seulement sur le Mac,
//! dans Ostal Server (`hub/extensions.rs`, `hub/wifi.rs`).
//!
//! - `GET /api/extensions` : la liste (`{"extensions": [View…]}`), pour toute personne connectée,
//!   sans les champs privés (identifiant Somfy, choix des volets, adresse de la box) ni secret ;
//! - `GET /api/extensions/{id}` : une extension, de même ;
//! - `GET /api/weather` : ce que montrent le plan et l'accueil, et `hourly` (paires `[t, °C]`, une
//!   par heure sur 7 jours, triées, passées seulement ; vide sans lieu, éteinte ou sans données)
//!   pour la courbe de Températures ;
//! - `GET /api/energy` : les consommations, `{"electricity": {enabled, state, yesterday, daily,
//!   curve, last_ok, backfilling, curve_unavailable}}` (jours `[date locale, kWh]` sur 3 ans au
//!   plus, courbe `[début de la demi-heure, kW]` sur 7 jours) ; vide tant que l'extension Linky est
//!   éteinte ou sans compteur. Et `"gas": {enabled, state, yesterday, latest, daily, volume,
//!   last_ok, backfilling}` (jours `[date locale, kWh]` et `[date locale, m³]`) ; vide tant que
//!   l'extension Gaz est éteinte ou sans compte. Jamais le numéro du compteur, le PCE, le jeton,
//!   l'identifiant ni le mot de passe ;
//!   et `"outside": {enabled, daily}` : la température extérieure jour par jour (`[date locale, moyenne,
//!   min, max]` en °C, 3 ans au plus), pour la page Consommation ; vide tant que la Météo est éteinte
//!   ou sans lieu. Ici plutôt que dans `/api/weather` : l'app relit la météo chaque minute (étiquette
//!   du plan) mais les consommations toutes les 10 minutes, et la page lit tout d'une requête ;
//! - `GET /api/mode/history?since=AAAA-MM-JJ` : pour la page Consommation, le mode de la maison jour
//!   par jour, tiré du journal d'audit (`mode_history.rs`) : `{since, oldest, mode, intervals: [[début,
//!   fin, mode]], daily: [[date locale, part du temps « Absent » ou « Vacances » (0 à 1) ou null]]}`.
//!   6 mois au plus (`since` plus ancien est ramené à `oldest`) ; 30 jours sans `since` ; une date mal
//!   formée : 400. Comme `/api/energy`, pour toute personne connectée : seulement le mode de la
//!   maison, jamais qui l'a changé ni qui est là ;
//! - `PUT /api/extensions/{id}`, `GET /api/extensions/weather/search`,
//!   `GET /api/extensions/somfy/devices` et `POST /api/extensions/somfy/refresh` : **refusés à
//!   tous** (403), avec la phrase qui renvoie vers Ostal Server. Une extension inconnue : 404.
//!
//! Les volets d'une extension se pilotent comme les autres appareils (`/api/devices/{id}/cover`).

use axum::extract::{Path, Query, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};

use protocol::wire::{ApiError, ErrorCode};

use super::routes::ApiErr;
use super::AppState;
use crate::extensions::weather::Status;
use crate::extensions::{bbox, gazpar, linky, somfy, weather, View};
use crate::mode_history::{self, ModeHistory};

/// La phrase renvoyée quand un compte tente de régler la box par l'API.
pub const BOX_ON_THE_MAC: &str = "La box se règle dans Ostal Server, sur le Mac";
/// Les mêmes pour la météo et les volets.
pub const WEATHER_ON_THE_MAC: &str = "La météo extérieure se règle dans Ostal Server, sur le Mac";
pub const SOMFY_ON_THE_MAC: &str = "Les volets Somfy se règlent dans Ostal Server, sur le Mac";
pub const LINKY_ON_THE_MAC: &str =
    "Le compteur Linky et son jeton se règlent dans Ostal Server, sur le Mac";
pub const GAZPAR_ON_THE_MAC: &str =
    "Le compte GRDF et son mot de passe se règlent dans Ostal Server, sur le Mac";

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/extensions", get(list))
        .route("/api/extensions/{id}", get(one).put(change))
        .route("/api/extensions/weather/search", get(weather_on_the_mac))
        .route("/api/extensions/somfy/devices", get(somfy_on_the_mac))
        .route("/api/extensions/somfy/refresh", post(somfy_on_the_mac))
        .route("/api/weather", get(weather))
        .route("/api/energy", get(energy))
        .route("/api/mode/history", get(mode_history_route))
}

#[derive(Serialize)]
struct List {
    extensions: Vec<View>,
}

async fn list(State(state): State<AppState>) -> Json<List> {
    Json(List {
        extensions: state.hub.extensions().list(false),
    })
}

async fn one(State(state): State<AppState>, Path(id): Path<String>) -> Result<Json<View>, ApiErr> {
    state
        .hub
        .extensions()
        .get(&id, false)
        .map(Json)
        .ok_or_else(unknown)
}

fn unknown() -> ApiErr {
    ApiErr(ApiError::with_detail(
        ErrorCode::NotFound,
        "extension inconnue",
    ))
}

fn on_the_mac(detail: &'static str) -> ApiErr {
    ApiErr(ApiError::with_detail(ErrorCode::Forbidden, detail))
}

/// Tout `PUT`, même vide et même avec le droit « extensions », est refusé : aucun compte n'active,
/// ne règle ni n'écrit une extension par l'API. Le corps n'est pas lu.
async fn change(Path(id): Path<String>) -> ApiErr {
    match id.as_str() {
        bbox::ID => on_the_mac(BOX_ON_THE_MAC),
        weather::ID => on_the_mac(WEATHER_ON_THE_MAC),
        somfy::ID => on_the_mac(SOMFY_ON_THE_MAC),
        linky::ID => on_the_mac(LINKY_ON_THE_MAC),
        gazpar::ID => on_the_mac(GAZPAR_ON_THE_MAC),
        _ => unknown(),
    }
}

/// La recherche de lieu se fait dans Ostal Server : aucun appel vers Open-Meteo d'ici.
async fn weather_on_the_mac() -> ApiErr {
    on_the_mac(WEATHER_ON_THE_MAC)
}

/// La liste des appareils du compte et « Actualiser » sont dans Ostal Server.
async fn somfy_on_the_mac() -> ApiErr {
    on_the_mac(SOMFY_ON_THE_MAC)
}

#[derive(Serialize)]
struct Weather {
    enabled: bool,
    #[serde(flatten)]
    status: Status,
    /// La série horaire : champ additif, seulement ici (ni dans la liste des extensions ni sur le
    /// WebSocket).
    hourly: Vec<(f64, f64)>,
}

async fn weather(State(state): State<AppState>) -> Json<Weather> {
    let (enabled, mut status) = state.hub.extensions().weather_status();
    let hourly = std::mem::take(&mut status.hourly);
    Json(Weather {
        enabled,
        status,
        hourly,
    })
}

#[derive(Serialize)]
struct Energy {
    electricity: linky::Energy,
    gas: gazpar::Gas,
    outside: Outside,
}

/// La température extérieure jour par jour, pour lire les consommations à côté.
#[derive(Serialize)]
struct Outside {
    enabled: bool,
    daily: Vec<weather::DayTemp>,
}

/// Les consommations (électricité et gaz ; l'eau viendra à côté) et la température dehors.
async fn energy(State(state): State<AppState>) -> Json<Energy> {
    let extensions = state.hub.extensions();
    let (enabled, daily) = extensions.outside_daily();
    Json(Energy {
        electricity: extensions.electricity(),
        gas: extensions.gas(),
        outside: Outside { enabled, daily },
    })
}

#[derive(Deserialize)]
struct HistoryParams {
    since: Option<String>,
}

/// Le mode de la maison jour par jour (6 mois au plus), lu dans le journal d'audit.
async fn mode_history_route(
    State(state): State<AppState>,
    Query(params): Query<HistoryParams>,
) -> Result<Json<ModeHistory>, ApiErr> {
    let bad = || {
        ApiErr(ApiError::with_detail(
            ErrorCode::BadRequest,
            "since : une date AAAA-MM-JJ",
        ))
    };
    let now = crate::events::now_unix();
    let since = match params.since.as_deref() {
        None => mode_history::default_since(now),
        Some(text) => Some(mode_history::parse_day(text).ok_or_else(bad)?),
    };
    let (Some(since), Some(oldest)) = (since, mode_history::oldest_day(now)) else {
        return Err(bad());
    };
    let current = state.hub.mode();
    let log = state.hub.audit().clone();
    let history = tokio::task::spawn_blocking(move || {
        let entries = log.read_at(&crate::audit::Filter::default(), now);
        mode_history::build(&entries, current, since, oldest, now)
    })
    .await
    .map_err(|_| ApiErr(ApiError::new(ErrorCode::Internal)))?;
    Ok(Json(history))
}
