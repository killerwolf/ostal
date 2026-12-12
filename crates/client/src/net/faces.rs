//! Reconnaissance des visages (docs/reconnaissance-visages.md) : l'état, les groupes d'inconnus, les
//! vignettes, et les actions (nommer, fusionner, ignorer, corriger, accord, oublier).
//!
//! Comme les événements ([`super::events`]) : des fils réseau, jamais celui de l'interface. Rien de
//! biométrique ne passe ici : le serveur ne renvoie que des vignettes (JPEG 112 × 112) et des
//! identifiants. Les vignettes sont gardées en mémoire seulement, jamais écrites.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use protocol::wire::{FaceGroupsResponse, FacesStatusView};

use super::error::NetError;
use super::http::{self, Request};
use super::snapshot::decode_jpeg;
use super::stream::current;
use super::tls::Trust;
use ostal_video::Image;

const TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, Default)]
pub struct State {
    pub status: Option<FacesStatusView>,
    pub groups: Option<FaceGroupsResponse>,
    /// Les vignettes, par identifiant de signature.
    pub thumbs: HashMap<String, Arc<Image>>,
    /// Le dernier échec, en français (le serveur parle français).
    pub error: Option<String>,
    pub loaded: bool,
    /// Le serveur ne connaît pas la reconnaissance des visages (plus ancien).
    pub missing: bool,
    /// Une action est en cours : les boutons attendent.
    pub busy: bool,
}

/// L'état, partagé entre les fils réseau et l'interface.
#[derive(Clone)]
pub struct FacesFeed {
    shared: Arc<Mutex<State>>,
    loading: Arc<AtomicBool>,
    notify: Arc<dyn Fn() + Send + Sync>,
}

fn call(request: &Request) -> Result<Vec<u8>, NetError> {
    let Some((_, creds)) = current() else {
        return Err(NetError::Unreachable("pas de connexion au serveur".into()));
    };
    let trust = Trust::Pinned(creds.fingerprint.clone());
    let response = http::exec(&creds.addr, &trust, Some(&creds.token), request)?;
    response.into_result().map(|r| r.body)
}

fn get(path: &str) -> Result<Vec<u8>, NetError> {
    call(&Request::get(path.to_string()).with_timeout(TIMEOUT))
}

/// Les identifiants de vignette à montrer (4 par groupe, celles des personnes, la première de chaque
/// groupe pour la fusion).
fn wanted(groups: &FaceGroupsResponse) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    for g in &groups.groups {
        ids.extend(g.thumbs.iter().take(4).cloned());
    }
    for p in groups.people.iter().chain(&groups.consenting) {
        ids.extend(p.thumbs.iter().cloned());
    }
    let mut seen = HashSet::new();
    ids.retain(|id| seen.insert(id.clone()));
    ids
}

/// Un identifiant de vignette : 16 chiffres hexadécimaux (le serveur refuse le reste).
fn valid_thumb(id: &str) -> bool {
    id.len() == 16 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

impl FacesFeed {
    pub fn new(notify: impl Fn() + Send + Sync + 'static) -> Self {
        Self {
            shared: Arc::new(Mutex::new(State::default())),
            loading: Arc::new(AtomicBool::new(false)),
            notify: Arc::new(notify),
        }
    }

    pub fn state(&self) -> State {
        self.lock().clone()
    }

    /// Pour les essais de l'interface : impose un état, sans réseau.
    #[doc(hidden)]
    pub fn set_state(&self, state: State) {
        *self.lock() = state;
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.shared.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Oublie tout (déconnexion).
    pub fn clear(&self) {
        *self.lock() = State::default();
    }

    /// Relit l'état, les groupes puis les vignettes manquantes, dans un fil (un seul à la fois).
    pub fn refresh(&self) {
        if self.loading.swap(true, Ordering::SeqCst) {
            return;
        }
        let feed = self.clone();
        let spawned = std::thread::Builder::new()
            .name("visages".into())
            .spawn(move || {
                feed.load();
                feed.loading.store(false, Ordering::SeqCst);
                (feed.notify)();
            });
        if spawned.is_err() {
            self.loading.store(false, Ordering::SeqCst);
        }
    }

    fn load(&self) {
        let read = |path: &str| get(path);
        let status = read(protocol::wire::FACES_STATUS_PATH).and_then(|b| {
            serde_json::from_slice::<FacesStatusView>(&b)
                .map_err(|_| NetError::Unreachable("réponse illisible".into()))
        });
        let status = match status {
            Ok(s) => s,
            Err(NetError::Api { status: 404, .. }) => {
                let mut st = self.lock();
                st.missing = true;
                st.loaded = true;
                return;
            }
            Err(e) => {
                let mut st = self.lock();
                st.error = Some(format!("Visages indisponibles : {}", e.message()));
                st.loaded = true;
                return;
            }
        };
        let groups = read(protocol::wire::FACES_GROUPS_PATH).and_then(|b| {
            serde_json::from_slice::<FaceGroupsResponse>(&b)
                .map_err(|_| NetError::Unreachable("réponse illisible".into()))
        });
        let groups = match groups {
            Ok(g) => g,
            Err(e) => {
                let mut st = self.lock();
                st.status = Some(status);
                st.error = Some(format!("Visages indisponibles : {}", e.message()));
                st.loaded = true;
                return;
            }
        };
        let ids = wanted(&groups);
        {
            let mut st = self.lock();
            st.status = Some(status);
            st.groups = Some(groups);
            st.missing = false;
            st.loaded = true;
            // Les vignettes qui n'existent plus sont lâchées.
            st.thumbs.retain(|id, _| ids.contains(id));
        }
        (self.notify)();
        for id in ids {
            if !valid_thumb(&id) || self.lock().thumbs.contains_key(&id) {
                continue;
            }
            let Ok(bytes) = get(&format!("/api/faces/thumb/{id}")) else {
                continue;
            };
            let Some(image) = decode_jpeg(&bytes) else {
                continue;
            };
            self.lock().thumbs.insert(id, Arc::new(image));
            (self.notify)();
        }
    }

    /// Une action (nommer, fusionner…), puis la relecture. L'échec s'affiche dans `error` ; un
    /// succès l'efface.
    pub fn send(&self, request: Request) {
        {
            let mut st = self.lock();
            if st.busy {
                return;
            }
            st.busy = true;
            st.error = None;
        }
        let feed = self.clone();
        let spawned = std::thread::Builder::new()
            .name("visages-action".into())
            .spawn(move || {
                let outcome = call(&request.with_timeout(TIMEOUT));
                {
                    let mut st = feed.lock();
                    st.busy = false;
                    st.error = outcome.err().map(|e| e.message());
                }
                feed.loading.store(false, Ordering::SeqCst);
                feed.refresh();
                (feed.notify)();
            });
        if spawned.is_err() {
            self.lock().busy = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::wire::{FaceGroupView, FacePersonView};

    #[test]
    fn only_hex_ids_are_asked_for_and_each_thumbnail_once() {
        assert!(valid_thumb("0123456789abcdef"));
        assert!(!valid_thumb("0123456789ABCDEF"));
        assert!(!valid_thumb("../../etc"));
        assert!(!valid_thumb(""));
        let group = |thumbs: &[&str]| FaceGroupView {
            id: "g".into(),
            count: thumbs.len(),
            ignored: false,
            first_seen: 0.0,
            last_seen: 0.0,
            thumbs: thumbs.iter().map(|t| t.to_string()).collect(),
            cameras: Vec::new(),
        };
        let person = |thumbs: &[&str]| FacePersonView {
            person: "u".into(),
            display_name: "Anna".into(),
            count: thumbs.len(),
            thumbs: thumbs.iter().map(|t| t.to_string()).collect(),
            contact: false,
        };
        let response = FaceGroupsResponse {
            groups: vec![group(&["a1", "a2", "a3", "a4", "a5"]), group(&["b1"])],
            people: vec![person(&["p1", "a1"])],
            consenting: vec![person(&["p1"])],
            without_consent: Vec::new(),
            contacts: Vec::new(),
            disabled: Vec::new(),
        };
        assert_eq!(wanted(&response), ["a1", "a2", "a3", "a4", "b1", "p1"]);
    }
}
