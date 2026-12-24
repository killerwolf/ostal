//! Les routes de la reconnaissance des visages (`docs/reconnaissance-visages.md`), sous le même
//! jeton de session que le reste :
//!
//! | route | effet |
//! |---|---|
//! | `GET /api/faces/status` | `FacesStatusView` : moteur, interrupteur (**lecture seule**), seuils |
//! | `PUT /api/faces/settings` | **refusé à tous** (403) : l'interrupteur se règle dans Ostal Server, sur le Mac |
//! | `GET /api/faces/groups` | `FaceGroupsResponse` : groupes d'inconnus, personnes, comptes qui ont accepté |
//! | `POST /api/faces/groups/{id}/assign {person}` | « C'est… » : tout le groupe passe à ce compte (administrateurs) |
//! | `POST /api/faces/groups/{a}/merge {b}` | réunit deux groupes (administrateurs) |
//! | `POST /api/faces/groups/{id}/ignore {ignored}` | « Ne pas me le proposer » (administrateurs) |
//! | `POST /api/faces/{signature}/assign {person}` | corrige une vignette ; `person: null` la renvoie aux inconnus (administrateurs) |
//! | `POST /api/events/{id}/faces/{rang}/assign {person}` | corrige le visage d'un événement (« C'est… », « Ce n'est pas lui ») : la signature d'où il vient change de fiche (administrateurs) |
//! | `GET /api/faces/thumb/{id}` | la vignette, `image/jpeg` (même contrôle d'accès que les captures d'événement) |
//! | `POST /api/faces/contacts {display_name, agreed, child, counts_as_house}` | ajoute un contact sans compte ; `agreed` doit être vrai (« La personne a donné son accord ») et le compte de la session l'atteste (administrateurs) |
//! | `PUT /api/faces/contacts/{id} {display_name?, counts_as_house?}` | renomme, ou change la case « Compter comme gens de la maison » (administrateurs) |
//! | `DELETE /api/faces/contacts/{id}` | oubli complet du contact : visage, fichiers, accord, fiche et nom des passages (administrateurs) |
//! | `DELETE /api/faces/accounts/{id}` | oublie le visage d'un compte **désactivé ou disparu** (refusé pour un compte actif : il s'oublie seul) (administrateurs) |
//! | `POST /api/me/faces/consent {consent}` | accepte (ou retire, ce qui efface aussi son visage) : **son** compte seulement |
//! | `DELETE /api/me/faces` | « Oublier mon visage » : **son** compte seulement, toujours possible |
//!
//! Le droit demandé pour nommer et corriger est `ManageFaces`, réservé aux administrateurs. Chacun peut
//! toujours dire « Ce n'est pas moi » sur un événement à son nom, et effacer **son**
//! visage, allumée ou non, avec ou sans moteur. Les identifiants sont vérifiés avant de toucher au
//! disque. Aucune signature ne sort jamais : seulement des identifiants de vignette.

use axum::extract::{Path, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Extension, Json, Router};

use protocol::wire::{
    self, Accepted, ApiError, ErrorCode, FaceAssignRequest, FaceConsentRequest, FaceContactRequest,
    FaceContactUpdate, FaceContactView, FaceGroupsResponse, FaceIgnoreRequest, FaceMergeRequest,
    FacesStatusView,
};

use super::routes::{blocking, require, ApiErr, ApiJson};
use super::AppState;
use crate::faces::library::{is_contact_id, valid_account, valid_id};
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
        .route(wire::FACES_ACCOUNT_PATH, delete(forget_account))
        .route(wire::FACES_CONTACTS_PATH, post(add_contact))
        .route(
            wire::FACES_CONTACT_PATH,
            put(update_contact).delete(forget_contact),
        )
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

/// La personne visée par un nom ou une correction : un compte actif de la maison, ou un contact sans
/// compte.
fn active_account(state: &AppState, person: &str) -> Result<(), ApiError> {
    if !valid_account(person) {
        return Err(bad("compte invalide"));
    }
    if state.auth.accounts.is_active(person) || state.hub.detection().faces().is_contact(person) {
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
    let manages = hub.rights().can(&me, Capability::ManageFaces);
    let mut view = blocking(move || Ok(hub.detection().faces().status(Some(&me)))).await?;
    if !manages {
        view.unknown_groups = 0; // les inconnus se nomment avec ce droit
    }
    Ok(Json(view))
}

/// L'interrupteur et les seuils ne se règlent que sur le Mac : refusé à tous, corps non lu.
async fn on_the_mac() -> ApiErr {
    ApiErr(ApiError::with_detail(
        ErrorCode::Forbidden,
        FACES_ON_THE_MAC,
    ))
}

/// Sans le droit `ManageFaces`, il reste les noms (les passages et les événements les écrivent) et ses
/// propres vignettes : ni inconnus, ni visage d'un autre, ni compte désactivé.
fn only_mine(view: &mut FaceGroupsResponse, me: &str) {
    view.groups.clear();
    view.disabled.clear();
    view.contacts.clear(); // leurs noms restent dans `consenting`
    for person in view.people.iter_mut().chain(&mut view.consenting) {
        if person.person != me {
            person.thumbs.clear();
            person.count = 0;
        }
    }
}

async fn groups(
    State(state): State<AppState>,
    Extension(session): Extension<SessionInfo>,
) -> Result<Json<FaceGroupsResponse>, ApiErr> {
    let manages = state
        .hub
        .rights()
        .can(&session.user_id, Capability::ManageFaces);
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
        // Les comptes désactivés gardent leur nom ; un compte disparu s'appelle « Compte supprimé ».
        let users = auth.accounts.users();
        for person in &mut view.disabled {
            person.display_name = users
                .iter()
                .find(|u| u.id == person.person)
                .map_or_else(|| "Compte supprimé".to_string(), |u| u.display_name.clone());
        }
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
                contact: false,
            })
            .collect();
        if !manages {
            only_mine(&mut view, &session.user_id);
        }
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
    require(&state, &session.user_id, Capability::ManageFaces)?;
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
    require(&state, &session.user_id, Capability::ManageFaces)?;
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
    require(&state, &session.user_id, Capability::ManageFaces)?;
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
    require(&state, &session.user_id, Capability::ManageFaces)?;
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
    // « Ce n'est pas moi » reste permis à chacun : retirer son propre nom, sans en mettre un autre.
    let manages = state
        .hub
        .rights()
        .can(&session.user_id, Capability::ManageFaces);
    let not_me = !manages
        && request.person.is_none()
        && wire::is_event_id(&id)
        && state
            .hub
            .detection()
            .store()
            .get(&id)
            .and_then(|e| e.faces.get(slot).and_then(|f| f.person.clone()))
            .is_some_and(|p| p == session.user_id);
    if !manages && !not_me {
        require(&state, &session.user_id, Capability::ManageFaces)?;
    }
    if !wire::is_event_id(&id) {
        return Err(bad("identifiant d'événement invalide").into());
    }
    if let Some(person) = &request.person {
        active_account(&state, person)?;
    }
    let hub = state.hub.clone();
    blocking(move || {
        let faces = hub.detection().faces();
        if not_me {
            faces.not_me(&hub, &id, slot, &session.user_id)
        } else {
            faces.correct_event_face(&hub, &id, slot, request.person.as_deref())
        }
        .map_err(failed)
    })
    .await?;
    Ok(accepted())
}

async fn thumb(
    State(state): State<AppState>,
    Extension(session): Extension<SessionInfo>,
    Path(id): Path<String>,
) -> Result<Response, ApiErr> {
    let id = checked_id(&id)?;
    let hub = state.hub.clone();
    // Sans le droit : seulement ses propres vignettes. Le refus est le même que la vignette existe ou non.
    if !state
        .hub
        .rights()
        .can(&session.user_id, Capability::ManageFaces)
    {
        let (hub, id, me) = (hub.clone(), id.clone(), session.user_id.clone());
        let mine = blocking(move || {
            // Un nom vide suffit : sans nom, le compte passerait pour désactivé.
            let view = hub.detection().faces().groups(&|_| Some(String::new()));
            Ok(view
                .people
                .iter()
                .chain(&view.consenting)
                .any(|p| p.person == me && p.thumbs.contains(&id)))
        })
        .await?;
        if !mine {
            require(&state, &session.user_id, Capability::ManageFaces)?;
        }
    }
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

/// L'identifiant d'un contact, vérifié avant de toucher au disque.
fn checked_contact(id: &str) -> Result<String, ApiError> {
    is_contact_id(id)
        .then(|| id.to_string())
        .ok_or_else(|| bad("contact invalide"))
}

/// Le nom affiché d'un compte actif, pour les fiches des contacts (« attesté par Anna »).
fn account_names(state: &AppState) -> impl Fn(&str) -> Option<String> + '_ {
    |id: &str| {
        state
            .auth
            .accounts
            .is_active(id)
            .then(|| state.auth.accounts.display_name(id))
            .flatten()
    }
}

/// `DELETE /api/faces/accounts/{id}` : la personne d'un compte désactivé ou disparu ne peut plus se
/// connecter pour effacer son visage : un membre qui a le droit le fait pour elle.
async fn forget_account(
    State(state): State<AppState>,
    Extension(session): Extension<SessionInfo>,
    Path(id): Path<String>,
) -> Result<Response, ApiErr> {
    require(&state, &session.user_id, Capability::ManageFaces)?;
    if !valid_account(&id) || is_contact_id(&id) {
        return Err(bad("compte invalide").into());
    }
    if state.auth.accounts.is_active(&id) {
        return Err(bad("ce compte est actif : la personne efface son visage elle-même").into());
    }
    let hub = state.hub.clone();
    blocking(move || {
        hub.detection()
            .faces()
            .forget_account(&hub, &id)
            .map(|_| ())
            .map_err(failed)
    })
    .await?;
    Ok(accepted())
}

/// `POST /api/faces/contacts` : un contact sans compte. Le compte de la session atteste son accord.
async fn add_contact(
    State(state): State<AppState>,
    Extension(session): Extension<SessionInfo>,
    ApiJson(request): ApiJson<FaceContactRequest>,
) -> Result<(StatusCode, Json<FaceContactView>), ApiErr> {
    require(&state, &session.user_id, Capability::ManageFaces)?;
    if !request.agreed {
        return Err(bad("l'accord de la personne est requis").into());
    }
    let (hub, st) = (state.hub.clone(), state.clone());
    let me = session.user_id;
    let view = blocking(move || {
        let faces = hub.detection().faces();
        let id = faces
            .add_contact(
                &hub,
                &request.display_name,
                &me,
                request.child,
                request.counts_as_house,
            )
            .map_err(failed)?;
        faces
            .contact_view(&id, &account_names(&st))
            .ok_or_else(|| ApiError::new(ErrorCode::Internal))
    })
    .await?;
    Ok((StatusCode::CREATED, Json(view)))
}

/// `PUT /api/faces/contacts/{id}` : le nom, ou la case « Compter comme gens de la maison » (elle ne
/// vaut que pour les passages suivants).
async fn update_contact(
    State(state): State<AppState>,
    Extension(session): Extension<SessionInfo>,
    Path(id): Path<String>,
    ApiJson(request): ApiJson<FaceContactUpdate>,
) -> Result<Json<FaceContactView>, ApiErr> {
    require(&state, &session.user_id, Capability::ManageFaces)?;
    let id = checked_contact(&id)?;
    let (hub, st) = (state.hub.clone(), state.clone());
    let view = blocking(move || {
        let faces = hub.detection().faces();
        faces
            .update_contact(
                &hub,
                &id,
                request.display_name.as_deref(),
                request.counts_as_house,
            )
            .map_err(failed)?;
        faces
            .contact_view(&id, &account_names(&st))
            .ok_or_else(|| ApiError::new(ErrorCode::NotFound))
    })
    .await?;
    Ok(Json(view))
}

/// `DELETE /api/faces/contacts/{id}` : l'oubli complet.
async fn forget_contact(
    State(state): State<AppState>,
    Extension(session): Extension<SessionInfo>,
    Path(id): Path<String>,
) -> Result<Response, ApiErr> {
    require(&state, &session.user_id, Capability::ManageFaces)?;
    let id = checked_contact(&id)?;
    let hub = state.hub.clone();
    blocking(move || {
        hub.detection()
            .faces()
            .forget_contact(&hub, &id)
            .map(|_| ())
            .map_err(failed)
    })
    .await?;
    Ok(accepted())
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
