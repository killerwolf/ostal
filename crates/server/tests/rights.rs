//! La fondation des droits : chaque route qui modifie la maison passe par `can()`.
//!
//! - un administrateur n'est refusé sur aucune route de la table ; un membre l'est sur toutes celles
//!   qui ne sont pas de tous les jours, et rien ne change dans la maison ;
//! - quand on retire une capacité (le crochet de test `Rights::deny`), toutes les routes qui la
//!   demandent répondent 403 `forbidden`, avant d'avoir agi ou cherché l'équipement, et
//!   aucune autre n'est refusée ;
//! - un inventaire des `.route(` du code source oblige à classer toute nouvelle route : soit
//!   elle est dans la table (donc testée), soit elle est déclarée sans effet sur la maison.
//!
//! Un vrai serveur HTTPS dans le processus, dossier jetable, 127.0.0.1.

mod common;
#[path = "support/fake_camera.rs"]
mod fake_camera;
#[path = "support/in_process.rs"]
mod in_process;

use std::collections::BTreeSet;
use std::time::Duration;

use common::Client;
use ostal_server::rights::{Capability, HIDDEN_WEBHOOK};
use ostal_server::security::account::{self, Role};
use ostal_server::security::server_dir;
use protocol::wire::PROTOCOL_VERSION;
use serde_json::{json, Value};

const PASSWORD: &str = "mot-de-passe-jetable-du-test";

/// Une route qui modifie la maison : sa méthode, son chemin tel qu'écrit dans le code, un chemin
/// réel, un corps valide et la capacité qu'elle demande.
struct Gated {
    method: &'static str,
    route: &'static str,
    path: &'static str,
    body: Option<Value>,
    needs: Capability,
}

fn gated() -> Vec<Gated> {
    use Capability::*;
    let g = |method, route, path, body: Option<Value>, needs| Gated {
        method,
        route,
        path,
        body,
        needs,
    };
    vec![
        g(
            "PUT",
            "/api/plan",
            "/api/plan",
            Some(json!({"floors": []})),
            EditPlan,
        ),
        g(
            "PUT",
            "/api/rules",
            "/api/rules",
            Some(json!({"rules": []})),
            EditAutomations,
        ),
        g(
            "POST",
            "/api/rules/{id}/test",
            "/api/rules/1/test",
            None,
            EditAutomations,
        ),
        g(
            "POST",
            "/api/pairing",
            "/api/pairing",
            Some(json!({"code": "00000000000"})),
            Pair,
        ),
        g("DELETE", "/api/devices/{id}", "/api/devices/1", None, Pair),
        g(
            "POST",
            "/api/devices/{id}/retry",
            "/api/devices/1/retry",
            None,
            ControlDevices,
        ),
        g(
            "PUT",
            "/api/devices/{id}/customization",
            "/api/devices/1/customization",
            Some(json!({"name": "Salon"})),
            EditPlan,
        ),
        g(
            "POST",
            "/api/devices/{id}/on-off",
            "/api/devices/1/on-off",
            Some(json!({"command": "On"})),
            ControlDevices,
        ),
        g(
            "POST",
            "/api/devices/{id}/cover",
            "/api/devices/1/cover",
            Some(json!({"command": "Open"})),
            ControlDevices,
        ),
        g(
            "DELETE",
            "/api/devices/{id}/history",
            "/api/devices/1/history",
            None,
            EraseRecords,
        ),
        g("GET", "/api/export", "/api/export", None, ExportImport),
        g(
            "POST",
            "/api/import",
            "/api/import?dry_run=1",
            Some(json!({})),
            ExportImport,
        ),
        g(
            "PUT",
            "/api/mode",
            "/api/mode",
            Some(json!({"mode": "nuit"})),
            ChangeMode,
        ),
        g(
            "PUT",
            "/api/presence",
            "/api/presence",
            Some(json!({"state": "home"})),
            ChangeMode,
        ),
        g(
            "PUT",
            "/api/push",
            "/api/push",
            Some(json!({"enabled": true})),
            EditAutomations,
        ),
        // Créer un agent demande le droit d'en avoir, et de donner ceux qu'il porte : ici la lecture
        // (`ALSO_VIEW`) ; les droits « commandes » et « mode » demandent ceux du compte (prouvé par
        // agents_web::the_account_can_only_give_the_rights_it_has_itself).
        g(
            "POST",
            "/api/agents",
            "/api/agents",
            Some(json!({"label": "Table des droits", "scopes": ["read"]})),
            UseAgents,
        ),
        g(
            "DELETE",
            "/api/events/{id}",
            "/api/events/1763500000000-1",
            None,
            EraseRecords,
        ),
        // Reconnaissance des visages : nommer, corriger et oublier ceux des autres.
        g(
            "POST",
            "/api/faces/groups/{id}/assign",
            "/api/faces/groups/0123456789abcdef/assign",
            Some(json!({"person": "abc"})),
            ManageFaces,
        ),
        g(
            "POST",
            "/api/faces/groups/{id}/merge",
            "/api/faces/groups/0123456789abcdef/merge",
            Some(json!({"b": "fedcba9876543210"})),
            ManageFaces,
        ),
        g(
            "POST",
            "/api/faces/groups/{id}/ignore",
            "/api/faces/groups/0123456789abcdef/ignore",
            Some(json!({})),
            ManageFaces,
        ),
        g(
            "POST",
            "/api/events/{id}/faces/{slot}/assign",
            "/api/events/1763500000000-1/faces/0/assign",
            Some(json!({"person": null})),
            ManageFaces,
        ),
        // Les contacts sans compte : les créer, les modifier et les oublier demandent le même droit.
        g(
            "POST",
            "/api/faces/contacts",
            "/api/faces/contacts",
            Some(json!({"display_name": "Marie", "agreed": true})),
            ManageFaces,
        ),
        g(
            "PUT",
            "/api/faces/contacts/{id}",
            "/api/faces/contacts/c-0123456789abcdef",
            Some(json!({"counts_as_house": false})),
            ManageFaces,
        ),
        g(
            "DELETE",
            "/api/faces/contacts/{id}",
            "/api/faces/contacts/c-0123456789abcdef",
            None,
            ManageFaces,
        ),
        g(
            "DELETE",
            "/api/faces/accounts/{id}",
            "/api/faces/accounts/anna0123",
            None,
            ManageFaces,
        ),
        g(
            "POST",
            "/api/faces/{signature}/assign",
            "/api/faces/0123456789abcdef/assign",
            Some(json!({"person": null})),
            ManageFaces,
        ),
    ]
}

/// Les routes qui ne modifient pas la maison, avec la raison : lecture, ou ce qui ne concerne que
/// la personne elle-même (sa session, ses connexions, ses jetons, ses abonnements).
const EXEMPT: &[(&str, &str)] = &[
    ("/api/version", "lecture, publique"),
    (
        "/api/extensions",
        "lecture (jamais un secret : seulement « défini » ou non)",
    ),
    ("/api/weather", "lecture"),
    (
        "/api/mode/history",
        "lecture (le mode de la maison jour par jour, jamais qui l'a changé)",
    ),
    (
        "/api/energy",
        "lecture (jamais le numéro du compteur, le PCE, le jeton, l'identifiant ni le mot de passe)",
    ),
    (
        "/api/extensions/{id}",
        "lecture ; le PUT est refusé à tous (403) : les extensions se règlent dans Ostal Server, sur le Mac",
    ),
    (
        "/api/extensions/weather/search",
        "refusé à tous (403) : la recherche de lieu se fait dans Ostal Server, sur le Mac",
    ),
    (
        "/api/extensions/somfy/devices",
        "refusé à tous (403) : le choix des volets se fait dans Ostal Server, sur le Mac",
    ),
    (
        "/api/extensions/somfy/refresh",
        "refusé à tous (403) : « Actualiser » se fait dans Ostal Server, sur le Mac",
    ),
    (
        "/mcp",
        "jeton d'agent, pas une session : can(UseAgents), can(View), can(ControlDevices) et can(ChangeMode) sont vérifiés outil par outil dans net/mcp/tools.rs::call, prouvé par the_account_right_to_control_is_checked_and_journaled et every_tool_is_refused_when_the_account_loses_the_right_to_read",
    ),
    (
        "/api/agents/{id}",
        "révoque l'un de ses propres agents d'IA (jamais celui d'une autre personne : 404) ; la lecture et la création sont dans la table",
    ),
    (
        "/api/agent-requests",
        "lecture de ses propres demandes d'agent (jamais celles d'une autre personne)",
    ),
    (
        "/api/agent-requests/{id}/approve",
        "sa propre demande d'agent : le droit demandé dépend de l'action (commander ou changer le mode), vérifié par confirmations.rs avec can() de la capacité de la demande, prouvé par the_account_right_to_change_the_mode_is_checked_at_the_call_and_at_the_approval",
    ),
    (
        "/api/agent-requests/{id}/refuse",
        "refuser sa propre demande d'agent ne change rien dans la maison",
    ),
    ("/api/login", "ouvre une session"),
    ("/api/logout", "ferme sa propre session"),
    ("/api/me", "lecture de son nom et de son rôle"),
    ("/api/me/installations", "lecture de ses connexions"),
    ("/api/me/installations/{id}", "coupe sa propre connexion"),
    ("/api/state", "lecture (un membre n'y voit pas les adresses de webhook)"),
    ("/api/ws", "lecture (flux d'événements)"),
    ("/api/rule-runs", "lecture"),
    ("/api/cameras", "lecture"),
    (
        "/api/devices/{id}/history",
        "lecture (la suppression est dans la table)",
    ),
    ("/api/devices/{id}/history.csv", "lecture"),
    ("/api/tokens", "lecture de ses jetons"),
    ("/api/tokens/mode", "révoque ses propres raccourcis"),
    ("/api/tokens/read", "révoque son propre widget"),
    ("/api/tokens/{id}", "révoque l'un de ses propres jetons"),
    (
        "/api/tokens/mode/shortcuts",
        "prépare ses propres raccourcis",
    ),
    ("/api/tokens/read/widget", "prépare son propre widget"),
    (
        "/app/raccourcis/perso/{id}/{file}",
        "téléchargement de ses raccourcis",
    ),
    ("/app", "fichiers de l'app web"),
    ("/app/", "fichiers de l'app web"),
    ("/app/{name}", "fichiers de l'app web"),
    (
        "wire::PUSH_SUBSCRIPTIONS_PATH",
        "ses propres abonnements aux notifications",
    ),
    (
        "wire::PUSH_SUBSCRIPTION_PATH",
        "ses propres abonnements aux notifications",
    ),
    (
        "wire::PUSH_TEST_PATH",
        "notification d'essai vers son propre appareil",
    ),
    (
        "protocol::presence::PEOPLE_PATH",
        "lecture (prénoms et états)",
    ),
    (
        "protocol::presence::PHONES_PATH",
        "lecture (noms de téléphones libres, jamais d'adresse)",
    ),
    (
        "protocol::presence::PHONES_REFRESH_PATH",
        "relève la box en lecture seule",
    ),
    (
        "protocol::presence::PHONE_PATH",
        "choisit son propre téléphone",
    ),
    ("wire::EVENT_SNAPSHOT_PATH", "lecture"),
    ("wire::FACES_STATUS_PATH", "lecture (interrupteur en lecture seule)"),
    (
        "/api/faces/settings",
        "refusé à tous (403) : l'interrupteur de la reconnaissance des visages se règle dans Ostal Server, sur le Mac",
    ),
    (
        "wire::FACES_GROUPS_PATH",
        "lecture ; sans `ManageFaces`, les noms et ses propres vignettes seulement",
    ),
    ("wire::FACES_THUMB_PATH", "lecture ; sans `ManageFaces`, ses propres vignettes seulement"),
    (
        "/api/me/faces/consent",
        "son propre accord à la reconnaissance : jamais celui d'un autre compte",
    ),
    (
        "/api/me/faces",
        "« oublier mon visage » : efface seulement les données de son propre compte, toujours permis",
    ),
    ("wire::EVENT_CLIP_PATH", "lecture"),
    ("wire::CAMERA_STREAM_PATH", "lecture (flux caméra)"),
    ("wire::CAMERA_SNAPSHOT_PATH", "lecture"),
];

/// Cette route demande aussi `View` : on ne donne pas à un agent la lecture qu'on n'a pas.
const ALSO_VIEW: &str = "/api/agents";

/// Les chemins de la table, tels que le code source les écrit (les constantes du protocole y
/// gardent leur nom).
fn gated_routes_in_source_form() -> BTreeSet<String> {
    gated().iter().map(|g| source_form(g.route)).collect()
}

fn source_form(route: &str) -> String {
    match route {
        "/api/push" => "wire::PUSH_PATH".to_string(),
        "/api/events/{id}" => "wire::EVENT_PATH".to_string(),
        "/api/events/{id}/faces/{slot}/assign" => "wire::FACES_EVENT_ASSIGN_PATH".to_string(),
        "/api/faces/contacts" => "wire::FACES_CONTACTS_PATH".to_string(),
        "/api/faces/contacts/{id}" => "wire::FACES_CONTACT_PATH".to_string(),
        "/api/faces/accounts/{id}" => "wire::FACES_ACCOUNT_PATH".to_string(),
        other => other.to_string(),
    }
}

/// Tous les `.route(` du code de `src/net`, hors modules de test : le chemin, et le texte de l'appel.
fn route_calls() -> Vec<(String, String)> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/net");
    let mut found = Vec::new();
    // Les sous-dossiers aussi (`net/mcp/`).
    let mut files = Vec::new();
    let mut folders = vec![dir];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap().flatten() {
            if entry.path().is_dir() {
                folders.push(entry.path());
            } else {
                files.push(entry.path());
            }
        }
    }
    for file in files {
        let text = std::fs::read_to_string(file).unwrap();
        let code = text.split("#[cfg(test)]").next().unwrap();
        for part in code.split(".route(").skip(1) {
            let expr = part.split(',').next().unwrap().trim();
            found.push((expr.trim_matches('"').to_string(), part.to_string()));
        }
    }
    found
}

fn routes_in_source() -> BTreeSet<String> {
    let mut found: BTreeSet<String> = route_calls().into_iter().map(|(path, _)| path).collect();
    // Les routes de lecture seule d'un module qui expose aussi une écriture portent la même
    // expression : l'ensemble les confond, c'est voulu (la table teste chaque méthode).
    found.remove("wire::EVENTS_PATH");
    found.insert("wire::EVENTS_PATH".to_string());
    found
}

/// Les écritures permises à toute personne connectée (ou refusées à toutes), méthode par méthode : une
/// écriture ajoutée sur un chemin déjà connu doit être rangée ici ou dans la table.
const EXEMPT_WRITES: &[&str] = &[
    "ANY /mcp",
    "DELETE /api/agents/{id}",
    "DELETE /api/me/faces",
    "DELETE /api/me/installations/{id}",
    "DELETE /api/tokens/mode",
    "DELETE /api/tokens/read",
    "DELETE /api/tokens/{id}",
    "DELETE wire::PUSH_SUBSCRIPTION_PATH",
    "POST /api/agent-requests/{id}/approve",
    "POST /api/agent-requests/{id}/refuse",
    "POST /api/extensions/somfy/refresh",
    "POST /api/faces/settings",
    "POST /api/login",
    "POST /api/logout",
    "POST /api/me/faces/consent",
    "POST /api/tokens/mode/shortcuts",
    "POST /api/tokens/read/widget",
    "POST protocol::presence::PHONES_REFRESH_PATH",
    "POST wire::PUSH_SUBSCRIPTIONS_PATH",
    "POST wire::PUSH_TEST_PATH",
    "PUT /api/extensions/{id}",
    "PUT /api/faces/settings",
    "PUT protocol::presence::PHONE_PATH",
    "PUT wire::PUSH_SUBSCRIPTION_PATH",
];

/// Les méthodes d'écriture d'un appel `.route(…)`, lues dans son texte (jusqu'à sa parenthèse).
fn writes_of(call: &str) -> Vec<&'static str> {
    let mut depth = 1;
    let end = call.char_indices().find(|(_, c)| {
        depth += match c {
            '(' => 1,
            ')' => -1,
            _ => 0,
        };
        depth == 0
    });
    let call = &call[..end.map_or(call.len(), |(i, _)| i)];
    [
        ("post(", "POST"),
        ("put(", "PUT"),
        ("delete(", "DELETE"),
        ("patch(", "PATCH"),
        ("any(", "ANY"),
    ]
    .into_iter()
    .filter(|(word, _)| {
        call.match_indices(word)
            .any(|(i, _)| !call[..i].ends_with(|c: char| c.is_alphanumeric() || c == '_'))
    })
    .map(|(_, method)| method)
    .collect()
}

#[test]
fn every_write_method_is_either_gated_or_declared_harmless() {
    let known: BTreeSet<String> = gated()
        .iter()
        .filter(|g| g.method != "GET")
        .map(|g| format!("{} {}", g.method, source_form(g.route)))
        .chain(EXEMPT_WRITES.iter().map(|w| w.to_string()))
        .collect();
    let mut found = BTreeSet::new();
    for (path, call) in route_calls() {
        for method in writes_of(&call) {
            found.insert(format!("{method} {path}"));
        }
    }
    let (new, gone): (Vec<_>, Vec<_>) = (
        found.difference(&known).collect(),
        known.difference(&found).collect(),
    );
    assert!(
        new.is_empty() && gone.is_empty(),
        "écritures non rangées : {new:?} ; rangées mais absentes : {gone:?}"
    );
}

#[test]
fn every_route_is_either_gated_or_declared_harmless() {
    let known: BTreeSet<String> = gated_routes_in_source_form()
        .into_iter()
        .chain(EXEMPT.iter().map(|(r, _)| r.to_string()))
        .chain(["wire::EVENTS_PATH".to_string()])
        .collect();
    let found = routes_in_source();
    let unclassified: Vec<_> = found.difference(&known).collect();
    assert!(
        unclassified.is_empty(),
        "route(s) ni dans la table de rights.rs (donc sans can()), ni déclarée(s) sans effet sur la \
         maison : {unclassified:?}"
    );
    let vanished: Vec<_> = known.difference(&found).collect();
    assert!(
        vanished.is_empty(),
        "classée(s) mais absente(s) du code : {vanished:?}"
    );
}

#[test]
fn each_modifying_route_asks_can_for_its_capability() {
    let dir = common::temp_dir("rights");
    let rig = in_process::start(in_process::Setup {
        data_dir: &dir,
        listen: "127.0.0.1:0",
        password: PASSWORD,
        camera_addr: "127.0.0.1:0",
        camera: Default::default(),
        client_write_timeout: Duration::from_secs(10),
    });
    let client = Client::new(rig.server.addr, &rig.fingerprint);
    let mut table = gated();
    common::runtime().block_on(async {
        let resp = client
            .login_as(in_process::USER, PASSWORD, PROTOCOL_VERSION)
            .await;
        assert_eq!(resp.status, 200, "{}", resp.text());
        let token = resp.json()["token"].as_str().unwrap().to_string();

        // Le plan et les règles : on renvoie ceux que le serveur a (un corps valide).
        for g in table.iter_mut() {
            if g.path == "/api/plan" || g.path == "/api/rules" {
                g.body = Some(client.get(g.path, &token).await.json());
            }
        }
        let table = table;

        let call = |g: &Gated| {
            let body = g.body.as_ref().map(|b| b.to_string());
            let (client, token) = (client.clone(), token.clone());
            let (method, path) = (g.method, g.path);
            async move {
                client
                    .request(
                        method,
                        path,
                        Some(&token),
                        body.as_deref().map(str::as_bytes),
                    )
                    .await
            }
        };

        // Le compte est administrateur : rien n'est refusé.
        rig.hub.rights().allow_all();
        for g in &table {
            let r = call(g).await;
            assert_ne!(
                r.status, 403,
                "{} {} refusée alors que can() dit oui",
                g.method, g.path
            );
        }

        // Une capacité retirée : exactement les routes qui la demandent répondent 403.
        for capability in Capability::ALL {
            rig.hub.rights().allow_all();
            rig.hub.rights().deny(capability);
            for g in &table {
                let r = call(g).await;
                if g.needs == capability || (g.route == ALSO_VIEW && capability == Capability::View)
                {
                    assert_eq!(
                        (r.status, r.code().as_str()),
                        (403, "forbidden"),
                        "{} {} ne demande pas {capability:?} : {}",
                        g.method,
                        g.path,
                        r.text()
                    );
                } else {
                    assert_ne!(
                        r.status, 403,
                        "{} {} refusée alors que seule {capability:?} est retirée",
                        g.method, g.path
                    );
                }
            }
        }

        // Tout refusé : rien n'a changé dans la maison (mode, plan).
        rig.hub.rights().allow_all();
        let mode_before = client.get("/api/state", &token).await.json()["mode"].clone();
        let plan_before = client.get("/api/plan", &token).await.json();
        assert!(
            !mode_before.is_null(),
            "le mode doit figurer dans /api/state"
        );
        rig.hub.rights().deny_all();
        for g in &table {
            assert_eq!(call(g).await.status, 403, "{} {}", g.method, g.path);
        }
        // Les lectures, elles, restent ouvertes.
        for path in [
            "/api/state",
            "/api/plan",
            "/api/rules",
            "/api/cameras",
            "/api/events",
        ] {
            assert_eq!(client.get(path, &token).await.status, 200, "{path}");
        }
        assert_eq!(
            client.get("/api/state", &token).await.json()["mode"],
            mode_before
        );
        assert_eq!(client.get("/api/plan", &token).await.json(), plan_before);
    });
}

const MEMBER_PASSWORD: &str = "le-mot-de-passe-de-sam";

/// Un serveur, son administrateur, et Sam, membre. Rend leurs deux jetons.
fn house(tag: &str) -> (std::path::PathBuf, in_process::Rig, Client) {
    let dir = common::temp_dir(tag);
    let rig = in_process::start(in_process::Setup {
        data_dir: &dir,
        listen: "127.0.0.1:0",
        password: PASSWORD,
        camera_addr: "127.0.0.1:0",
        camera: Default::default(),
        client_write_timeout: Duration::from_secs(10),
    });
    let sam = account::add(
        &server_dir(&dir).unwrap(),
        "sam",
        Some("Sam"),
        MEMBER_PASSWORD,
    )
    .unwrap();
    assert_eq!(sam.role, Role::Member, "un compte ajouté est membre");
    let client = Client::new(rig.server.addr, &rig.fingerprint);
    (dir, rig, client)
}

async fn login(client: &Client, who: &str, password: &str) -> String {
    let resp = client.login_as(who, password, PROTOCOL_VERSION).await;
    assert_eq!(resp.status, 200, "{}", resp.text());
    resp.json()["token"].as_str().unwrap().to_string()
}

/// La preuve par les comptes, sans le crochet de test : deux vraies sessions sur chaque route.
#[test]
fn a_member_is_refused_every_admin_route_and_an_administrator_none() {
    let (dir, rig, client) = house("rights-roles");
    // De quoi exporter : la vraie route rendrait les clés.
    std::fs::write(
        dir.join("controller.json"),
        "{\"ca_private_key\":\"CLE-FACTICE\"}",
    )
    .unwrap();
    common::runtime().block_on(async {
        let admin = login(&client, in_process::USER, PASSWORD).await;
        let sam = login(&client, "sam", MEMBER_PASSWORD).await;
        for (token, name, is_admin) in [(&admin, "demo", true), (&sam, "Sam", false)] {
            let me = client.get("/api/me", token).await.json();
            assert_eq!(
                (&me["name"], &me["admin"]),
                (&json!(name), &json!(is_admin))
            );
        }
        let mut table = gated();
        for g in table.iter_mut() {
            if g.path == "/api/plan" || g.path == "/api/rules" {
                g.body = Some(client.get(g.path, &admin).await.json());
            }
        }
        // Un plan et un réglage vraiment différents : un oubli se verrait dans l'état.
        for g in table.iter_mut() {
            match g.route {
                "/api/plan" => g.body.as_mut().unwrap()["floors"][0]["name"] = json!("Changé"),
                "/api/push" => g.body = Some(json!({"enabled": false})),
                _ => {}
            }
        }
        let house = || async {
            [
                client.get("/api/plan", &admin).await.json(),
                client.get("/api/rules", &admin).await.json(),
                client.get("/api/push", &admin).await.json()["enabled"].clone(),
                client.get("/api/agents", &sam).await.json()["agents"].clone(),
            ]
        };
        let before = house().await;
        for g in &table {
            let body = g.body.as_ref().map(|b| b.to_string());
            let r = client
                .request(
                    g.method,
                    g.path,
                    Some(&sam),
                    body.as_deref().map(str::as_bytes),
                )
                .await;
            if g.needs.for_member() {
                assert_ne!(r.status, 403, "{} {} : {}", g.method, g.path, r.text());
                continue;
            }
            assert_eq!(
                (r.status, r.code().as_str()),
                (403, "forbidden"),
                "{} {} : {}",
                g.method,
                g.path,
                r.text()
            );
            let text = r.text();
            assert!(text.contains("administrateurs"), "phrase claire : {text}");
            assert!(!text.contains("CLE-FACTICE"), "{} {}", g.method, g.path);
        }
        assert_eq!(house().await, before, "rien n'a changé");

        // Le refus passe avant la lecture du fichier (sinon : 400, ce n'est pas une sauvegarde).
        let r = client
            .request(
                "POST",
                "/api/import",
                Some(&sam),
                Some(b"pas une sauvegarde"),
            )
            .await;
        assert_eq!(r.status, 403, "{}", r.text());

        for g in &table {
            let body = g.body.as_ref().map(|b| b.to_string());
            let r = client
                .request(
                    g.method,
                    g.path,
                    Some(&admin),
                    body.as_deref().map(str::as_bytes),
                )
                .await;
            assert_ne!(r.status, 403, "{} {} : {}", g.method, g.path, r.text());
        }
        assert_ne!(
            house().await,
            before,
            "les mêmes demandes agissent pour l'administrateur"
        );
    });
    drop(rig);
}

fn rules_with_key() -> Value {
    json!({"version": 1, "rules": [{
        "id": "7", "name": "Alerte", "enabled": true,
        "trigger": {"type": "Time", "hour": 3, "minute": 0},
        "conditions": [],
        "actions": [{"type": "Webhook", "url": "http://127.0.0.1:9/CLE-FACTICE", "body": "CORPS-FACTICE"}]
    }]})
}

fn leaks(text: &str) -> bool {
    text.contains("CLE-FACTICE") || text.contains("CORPS-FACTICE")
}

/// L'adresse d'un webhook porte souvent une clé : aucun chemin ne la donne à un membre, et une app
/// qui renverrait l'adresse cachée n'efface pas la vraie.
#[test]
fn a_member_never_receives_the_webhook_addresses() {
    // Le serveur de démonstration, entier : le moteur des règles tourne.
    let dir = common::temp_dir("rights-webhooks");
    let demo = common::Server::start(&dir);
    let client = demo.client();
    let server = server_dir(&dir).unwrap();
    account::add(&server, "sam", Some("Sam"), MEMBER_PASSWORD).unwrap();
    common::runtime().block_on(async {
        let admin = client.login().await;
        client.wait_startup_burst_over(&admin).await;
        let sam = login(&client, "sam", MEMBER_PASSWORD).await;
        let mut live = client.ws(&sam, PROTOCOL_VERSION).await.unwrap();
        let mut rules = client.get("/api/rules", &admin).await.json();
        rules["rules"] = rules_with_key()["rules"].clone();
        let put = |token: String, body: String| {
            let client = client.clone();
            async move {
                client
                    .request("PUT", "/api/rules", Some(&token), Some(body.as_bytes()))
                    .await
            }
        };
        let r = put(admin.clone(), rules.to_string()).await;
        assert_eq!(r.status, 200, "{}", r.text());

        for path in ["/api/rules", "/api/state"] {
            assert!(leaks(&client.get(path, &admin).await.text()), "{path}");
            let seen = client.get(path, &sam).await.text();
            assert!(!leaks(&seen), "{path} : {seen}");
            assert!(
                seen.contains(HIDDEN_WEBHOOK) && seen.contains("Alerte"),
                "{seen}"
            );
        }
        // En direct, puis l'état complet d'une nouvelle liaison.
        let changed = loop {
            let m = common::next_json(&mut live, Duration::from_secs(5))
                .await
                .expect("rules_changed attendu");
            assert!(!leaks(&m.to_string()), "{m}");
            if m.to_string().contains("rules_changed") {
                break m.to_string();
            }
        };
        assert!(changed.contains(HIDDEN_WEBHOOK), "{changed}");
        let mut again = client.ws(&sam, PROTOCOL_VERSION).await.unwrap();
        loop {
            let m = common::next_json(&mut again, Duration::from_secs(5))
                .await
                .expect("état complet attendu")
                .to_string();
            assert!(!leaks(&m), "{m}");
            if m.contains("Alerte") {
                break;
            }
        }

        // La règle essayée par l'administrateur échoue (port fermé) : le compte rendu que lit Sam
        // ne cite ni l'adresse ni le corps.
        let r = client
            .request("POST", "/api/rules/7/test", Some(&admin), None)
            .await;
        assert_eq!(r.status, 202, "{}", r.text());
        let mut runs = String::new();
        for _ in 0..50 {
            runs = client.get("/api/rule-runs", &sam).await.text();
            if runs.contains("Alerte") {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        assert!(runs.contains("Alerte") && !leaks(&runs), "{runs}");

        // Sam devient administrateur : son flux se ferme (l'app le rouvre et relit tout)…
        account::set_role(&server, "sam", Role::Admin).unwrap();
        while common::next_json(&mut again, Duration::from_secs(5))
            .await
            .is_some()
        {}
        assert_eq!(client.get("/api/me", &sam).await.json()["admin"], true);
        assert!(leaks(&client.get("/api/rules", &sam).await.text()));
        // … et ses anciennes règles, sans les adresses, n'écrasent pas les vraies.
        let stale = rules
            .to_string()
            .replace("http://127.0.0.1:9/CLE-FACTICE", HIDDEN_WEBHOOK);
        let r = put(sam.clone(), stale).await;
        assert_eq!(
            (r.status, r.code().as_str()),
            (400, "bad_request"),
            "{}",
            r.text()
        );
        assert!(leaks(&client.get("/api/rules", &admin).await.text()));
        // Redevenu membre : refusé tout de suite, sans se reconnecter.
        account::set_role(&server, "sam", Role::Member).unwrap();
        assert_eq!(client.get("/api/export", &sam).await.status, 403);
        assert_eq!(client.get("/api/state", &sam).await.status, 200);
    });
}
