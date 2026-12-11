//! Les routes de la reconnaissance des visages (`docs/reconnaissance-visages.md`), sous le même
//! jeton de session que le reste :
//!
//! | route | effet |
//! |---|---|
//! | `GET /api/faces/status` | `FacesStatusView` : moteur, interrupteur (**lecture seule**), seuils |
//! | `PUT /api/faces/settings` | **refusé à tous** (403) : l'interrupteur se règle dans Ostal Server, sur le Mac |
//! | `GET /api/faces/groups` | `FaceGroupsResponse` : groupes d'inconnus, personnes, comptes qui ont accepté |
//! | `POST /api/faces/groups/{id}/assign {person}` | « C'est… » : tout le groupe passe à ce compte (droit « commandes ») |
//! | `POST /api/faces/groups/{a}/merge {b}` | réunit deux groupes (droit « commandes ») |
//! | `POST /api/faces/groups/{id}/ignore {ignored}` | « Ne pas me le proposer » (droit « commandes ») |
//! | `POST /api/faces/{signature}/assign {person}` | corrige une vignette ; `person: null` la renvoie aux inconnus (droit « commandes ») |
//! | `POST /api/events/{id}/faces/{rang}/assign {person}` | corrige le visage d'un événement (« C'est… », « Ce n'est pas lui ») : la signature d'où il vient change de fiche (droit « commandes ») |
//! | `GET /api/faces/thumb/{id}` | la vignette, `image/jpeg` (même contrôle d'accès que les captures d'événement) |
//! | `POST /api/me/faces/consent {consent}` | accepte (ou retire, ce qui efface aussi son visage) : **son** compte seulement |
//! | `DELETE /api/me/faces` | « Oublier mon visage » : **son** compte seulement, toujours possible |
//!
//! Le droit demandé pour nommer et corriger est `ControlDevices`, qui couvre déjà « les événements
//! des caméras » (il n'y a pas de droit « caméras » à part). Chacun peut toujours effacer **son**
//! visage, allumée ou non, avec ou sans moteur. Les identifiants sont vérifiés avant de toucher au
//! disque. Aucune signature ne sort jamais : seulement des identifiants de vignette.

use axum::extract::{Path, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Extension, Json, Router};

use protocol::wire::{
    self, Accepted, ApiError, ErrorCode, FaceAssignRequest, FaceConsentRequest, FaceGroupsResponse,
    FaceIgnoreRequest, FaceMergeRequest, FacesStatusView,
};

use super::routes::{blocking, require, ApiErr, ApiJson};
use super::AppState;
use crate::faces::library::{valid_account, valid_id};
use crate::faces::FacesError;
use crate::rights::Capability;
use crate::security::sessions::SessionInfo;

/// La phrase renvoyée quand un compte tente de régler la reconnaissance par l'API.
pub const FACES_ON_THE_MAC: &str =
    "La reconnaissance des visages se règle dans Ostal Server, sur le Mac";

pub fn router() -> Router<AppState> {
    Router::new()
        .route(wire::FACES_STATUS_PATH, get(status))
        .route("/api/faces/settings", put(on_the_mac).post(on_the_mac))
        .route(wire::FACES_GROUPS_PATH, get(groups))
        .route("/api/faces/groups/{id}/assign", post(assign_group))
        .route("/api/faces/groups/{id}/merge", post(merge_groups))
        .route("/api/faces/groups/{id}/ignore", post(ignore_group))
        .route(wire::FACES_THUMB_PATH, get(thumb))
        .route("/api/faces/{signature}/assign", post(assign_signature))
        .route(wire::FACES_EVENT_ASSIGN_PATH, post(assign_event_face))
        .route("/api/me/faces/consent", post(consent))
        .route("/api/me/faces", delete(forget_me))
}

/// Une erreur de la bibliothèque, en code du protocole (jamais de chemin ni de contenu).
fn failed(e: FacesError) -> ApiError {
    match e {
        FacesError::NotFound => ApiError::with_detail(ErrorCode::NotFound, "introuvable"),
        FacesError::NoConsent => ApiError::with_detail(
            ErrorCode::BadRequest,
            "ce compte n'a pas accepté d'être reconnu",
        ),
        FacesError::Invalid(why) => ApiError::with_detail(ErrorCode::BadRequest, why),
        FacesError::Io(e) => {
            log::warn!("visages : écriture impossible : {e:#}");
            ApiError::new(ErrorCode::Internal)
        }
    }
}

fn accepted() -> Response {
    (StatusCode::ACCEPTED, Json(Accepted { accepted: true })).into_response()
}

fn bad(detail: &'static str) -> ApiError {
    ApiError::with_detail(ErrorCode::BadRequest, detail)
}

fn checked_id(id: &str) -> Result<String, ApiError> {
    valid_id(id)
        .then(|| id.to_string())
        .ok_or_else(|| bad("identifiant invalide"))
}

/// Le compte visé par un nom ou une correction : un compte actif de la maison.
fn active_account(state: &AppState, person: &str) -> Result<(), ApiError> {
    if !valid_account(person) {
        return Err(bad("compte invalide"));
    }
    if state.auth.accounts.is_active(person) {
        Ok(())
    } else {
        Err(ApiError::with_detail(ErrorCode::NotFound, "compte inconnu"))
    }
}

async fn status(
    State(state): State<AppState>,
    Extension(session): Extension<SessionInfo>,
) -> Result<Json<FacesStatusView>, ApiErr> {
    let hub = state.hub.clone();
    let me = session.user_id;
    let view = blocking(move || Ok(hub.detection().faces().status(Some(&me)))).await?;
    Ok(Json(view))
}

/// L'interrupteur et les seuils ne se règlent que sur le Mac : refusé à tous, corps non lu.
async fn on_the_mac() -> ApiErr {
    ApiErr(ApiError::with_detail(
        ErrorCode::Forbidden,
        FACES_ON_THE_MAC,
    ))
}

async fn groups(State(state): State<AppState>) -> Result<Json<FaceGroupsResponse>, ApiErr> {
    let hub = state.hub.clone();
    let auth = state.auth.clone();
    let view = blocking(move || {
        let names = |id: &str| {
            auth.accounts
                .is_active(id)
                .then(|| auth.accounts.display_name(id))
                .flatten()
        };
        let mut view = hub.detection().faces().groups(&names);
        view.without_consent = auth
            .accounts
            .users()
            .into_iter()
            .filter(|u| u.active && !view.consenting.iter().any(|c| c.person == u.id))
            .map(|u| wire::FacePersonView {
                person: u.id,
                display_name: u.display_name,
                count: 0,
                thumbs: Vec::new(),
            })
            .collect();
        Ok(view)
    })
    .await?;
    Ok(Json(view))
}

async fn assign_group(
    State(state): State<AppState>,
    Extension(session): Extension<SessionInfo>,
    Path(id): Path<String>,
    ApiJson(request): ApiJson<FaceAssignRequest>,
) -> Result<Response, ApiErr> {
    require(&state, &session.user_id, Capability::ControlDevices)?;
    let group = checked_id(&id)?;
    let person = request.person.ok_or_else(|| bad("compte manquant"))?;
    active_account(&state, &person)?;
    let hub = state.hub.clone();
    blocking(move || {
        hub.detection()
            .faces()
            .assign_group(&hub, &group, &person)
            .map_err(failed)
    })
    .await?;
    Ok(accepted())
}

async fn merge_groups(
    State(state): State<AppState>,
    Extension(session): Extension<SessionInfo>,
    Path(id): Path<String>,
    ApiJson(request): ApiJson<FaceMergeRequest>,
) -> Result<Response, ApiErr> {
    require(&state, &session.user_id, Capability::ControlDevices)?;
    let (a, b) = (checked_id(&id)?, checked_id(&request.b)?);
    let hub = state.hub.clone();
    blocking(move || {
        hub.detection()
            .faces()
            .merge_groups(&hub, &a, &b)
            .map_err(failed)
    })
    .await?;
    Ok(accepted())
}

async fn ignore_group(
    State(state): State<AppState>,
    Extension(session): Extension<SessionInfo>,
    Path(id): Path<String>,
    ApiJson(request): ApiJson<FaceIgnoreRequest>,
) -> Result<Response, ApiErr> {
    require(&state, &session.user_id, Capability::ControlDevices)?;
    let group = checked_id(&id)?;
    let hub = state.hub.clone();
    blocking(move || {
        hub.detection()
            .faces()
            .ignore_group(&hub, &group, request.ignored)
            .map_err(failed)
    })
    .await?;
    Ok(accepted())
}

async fn assign_signature(
    State(state): State<AppState>,
    Extension(session): Extension<SessionInfo>,
    Path(signature): Path<String>,
    ApiJson(request): ApiJson<FaceAssignRequest>,
) -> Result<Response, ApiErr> {
    require(&state, &session.user_id, Capability::ControlDevices)?;
    let signature = checked_id(&signature)?;
    if let Some(person) = &request.person {
        active_account(&state, person)?;
    }
    let hub = state.hub.clone();
    blocking(move || {
        hub.detection()
            .faces()
            .assign_signature(&hub, &signature, request.person.as_deref())
            .map_err(failed)
    })
    .await?;
    Ok(accepted())
}

/// Corrige un visage d'un événement : c'est l'écran des événements qui fait apprendre le serveur.
async fn assign_event_face(
    State(state): State<AppState>,
    Extension(session): Extension<SessionInfo>,
    Path((id, slot)): Path<(String, usize)>,
    ApiJson(request): ApiJson<FaceAssignRequest>,
) -> Result<Response, ApiErr> {
    require(&state, &session.user_id, Capability::ControlDevices)?;
    if !wire::is_event_id(&id) {
        return Err(bad("identifiant d'événement invalide").into());
    }
    if let Some(person) = &request.person {
        active_account(&state, person)?;
    }
    let hub = state.hub.clone();
    blocking(move || {
        hub.detection()
            .faces()
            .correct_event_face(&hub, &id, slot, request.person.as_deref())
            .map_err(failed)
    })
    .await?;
    Ok(accepted())
}

async fn thumb(State(state): State<AppState>, Path(id): Path<String>) -> Result<Response, ApiErr> {
    let id = checked_id(&id)?;
    let hub = state.hub.clone();
    let jpeg = blocking(move || Ok(hub.detection().faces().thumb(&id))).await?;
    let Some(jpeg) = jpeg else {
        return Err(ApiErr(ApiError::with_detail(
            ErrorCode::NotFound,
            "vignette inconnue",
        )));
    };
    let mut response = (StatusCode::OK, jpeg).into_response();
    let h = response.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static("image/jpeg"));
    h.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    Ok(response)
}

/// `POST /api/me/faces/consent` : son propre accord, jamais celui d'un autre compte.
async fn consent(
    State(state): State<AppState>,
    Extension(session): Extension<SessionInfo>,
    ApiJson(request): ApiJson<FaceConsentRequest>,
) -> Result<Response, ApiErr> {
    let hub = state.hub.clone();
    let me = session.user_id;
    blocking(move || {
        hub.detection()
            .faces()
            .set_consent(&hub, &me, request.consent)
            .map_err(failed)
    })
    .await?;
    Ok(accepted())
}

/// `DELETE /api/me/faces` : « Oublier mon visage ». Toujours permis (allumée ou non, avec ou sans
/// moteur), et seulement pour son propre compte.
async fn forget_me(
    State(state): State<AppState>,
    Extension(session): Extension<SessionInfo>,
) -> Result<Response, ApiErr> {
    let hub = state.hub.clone();
    let me = session.user_id;
    blocking(move || {
        hub.detection()
            .faces()
            .forget(&hub, &me)
            .map(|_| ())
            .map_err(failed)
    })
    .await?;
    Ok(accepted())
}
