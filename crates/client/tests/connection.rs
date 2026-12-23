//! La couche connexion du client contre le vrai `ostal-server --demo`, lancé comme
//! processus sur 127.0.0.1 (dossier de données temporaire, HOME factice).

mod common;

use std::path::{Path, PathBuf};
use std::time::Duration;

use common::*;
use ostal_client::net::tls::Trust;
use ostal_client::net::{http, Body, Event, Link, NetError, Request, Saved, ServerAddr, Store};
use protocol::wire::{ErrorCode, HistoryResponse, ImportResponse, Metric, WireEvent};

const T: Duration = Duration::from_secs(30);

fn store_path(dir: &Path) -> PathBuf {
    dir.join("client").join("connexion.json")
}

fn saved_json(dir: &Path) -> serde_json::Value {
    serde_json::from_str(&std::fs::read_to_string(store_path(dir)).unwrap()).unwrap()
}

/// Requête directe, comme le ferait un autre client.
fn direct(server: &Server, token: &str, request: &Request) -> http::Response {
    http::exec(
        &ServerAddr::parse(&server.url()).unwrap(),
        &Trust::Pinned(server.fingerprint.clone()),
        Some(token),
        request,
    )
    .unwrap()
}

#[test]
fn first_connection_pins_the_certificate_and_receives_the_full_state() {
    let dir = temp_dir("first");
    let server = Server::start(&dir);
    let path = store_path(&dir);
    let mut client = TestClient::new(path.clone());
    client.wait_link(T, |l| {
        matches!(
            l,
            Link::LoggedOut {
                url: None,
                pinned: false,
                ..
            }
        )
    });

    // Rien n'est conservé tant que l'utilisateur n'a pas approuvé l'empreinte.
    client.backend.probe(&server.url());
    let fingerprint = client.wait_for(T, |e| match e {
        Event::Probed { fingerprint, .. } => Some(fingerprint.clone()),
        _ => None,
    });
    assert_eq!(
        fingerprint, server.fingerprint,
        "empreinte lue = empreinte du serveur"
    );
    assert!(!path.exists());
    assert!(
        !server.log().contains("connexion acceptée"),
        "la sonde n'a rien envoyé au serveur"
    );

    client
        .backend
        .login(&server.url(), &fingerprint, USER, PASSWORD);
    client.wait_link(T, |l| matches!(l, Link::Connecting));
    client.wait_link(T, |l| matches!(l, Link::Connected { .. }));
    let snapshot = client.wait_for(T, |e| match e {
        Event::Snapshot(s) => Some(s.clone()),
        _ => None,
    });
    assert!(
        snapshot.devices.len() >= 7,
        "appareils simulés : {}",
        snapshot.devices.len()
    );
    assert!(snapshot
        .devices
        .iter()
        .any(|d| d.device.node_id == LIVING
            && d.latest.iter().any(|l| l.metric == Metric::Temperature)));

    // Fichier : adresse, empreinte, jeton ; en 0600 ; pas le mot de passe.
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains(&fingerprint) && text.contains("token"));
    assert!(!text.contains(PASSWORD));
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }

    // Relance du client : la connexion se rétablit sans mot de passe, certificat déjà épinglé.
    drop(client);
    let mut again = TestClient::new(path);
    again.wait_link(T, |l| matches!(l, Link::Connected { .. }));
    again.wait_for(T, |e| matches!(e, Event::Snapshot(_)).then_some(()));
    // Le mot de passe n'a jamais été journalisé par le serveur.
    assert!(!server.log().contains(PASSWORD));
}

#[test]
fn wrong_password_is_translated_and_nothing_is_saved() {
    let dir = temp_dir("badpw");
    let server = Server::start(&dir);
    let path = store_path(&dir);
    let mut client = TestClient::new(path.clone());
    client.backend.login(
        &server.url(),
        &server.fingerprint,
        USER,
        "pas-le-bon-mot-de-passe",
    );
    let err = client.wait_for(T, |e| match e {
        Event::LoginFailed(err) => Some(err.clone()),
        _ => None,
    });
    assert_eq!(err.api_code(), Some(ErrorCode::InvalidCredentials));
    assert_eq!(err.message(), "Identifiant ou mot de passe incorrect.");
    assert!(!path.exists());
    assert!(!server.log().contains("pas-le-bon-mot-de-passe"));
}

#[test]
fn a_changed_certificate_is_refused_with_an_explicit_way_out() {
    let dir_a = temp_dir("pin-a");
    let mut server_a = Server::start(&dir_a);
    let path = store_path(&dir_a);
    let mut client = TestClient::new(path.clone());
    connect_first_time(&mut client, &server_a);
    let port = server_a.addr.port();
    let pinned = server_a.fingerprint.clone();
    drop(client);
    server_a.kill();

    // Un autre serveur (autre certificat) prend la même adresse.
    let dir_b = temp_dir("pin-b");
    let server_b = Server::start_on(&dir_b, &format!("127.0.0.1:{port}"));
    assert_ne!(server_b.fingerprint, pinned);
    let before = std::fs::read_to_string(&path).unwrap();

    let mut client = TestClient::new(path.clone());
    let link = client.wait_link(Duration::from_secs(60), |l| {
        matches!(l, Link::CertificateChanged { .. })
    });
    match link {
        Link::CertificateChanged {
            expected, found, ..
        } => {
            assert_eq!(expected, pinned);
            assert_eq!(found, server_b.fingerprint);
        }
        _ => unreachable!(),
    }
    // Pas de contournement silencieux : aucune reconnexion, aucune donnée, fichier intact.
    client.expect_quiet(Duration::from_secs(3), "après le refus du certificat");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
    assert!(!server_b.log().contains("connexion acceptée"));

    // Même pour une nouvelle connexion avec le mot de passe : refusée avant tout envoi.
    client
        .backend
        .login(&server_b.url(), &pinned, USER, PASSWORD);
    let err = client.wait_for(T, |e| match e {
        Event::LoginFailed(err) => Some(err.clone()),
        _ => None,
    });
    assert!(matches!(err, NetError::CertificateChanged { .. }));
    assert!(
        !server_b.log().contains("connexion acceptée"),
        "le mot de passe n'a pas été envoyé au faux serveur"
    );

    // Geste explicite : réinitialiser l'empreinte, puis approuver la nouvelle.
    client
        .backend
        .reset_pinned_certificate(Some(server_b.url()));
    client.wait_link(T, |l| {
        matches!(
            l,
            Link::LoggedOut {
                url: Some(_),
                pinned: false,
                ..
            }
        )
    });
    assert!(!path.exists());
    client.backend.probe(&server_b.url());
    let fp = client.wait_for(T, |e| match e {
        Event::Probed { fingerprint, .. } => Some(fingerprint.clone()),
        _ => None,
    });
    assert_eq!(fp, server_b.fingerprint);
}

#[test]
fn incompatible_protocol_is_reported_clearly() {
    let dir = temp_dir("proto");
    let server = Server::start(&dir);
    let path = store_path(&dir);
    // Un client qui parlerait la version 99.
    let mut client = TestClient::with_protocol(path.clone(), Some(99));
    client
        .backend
        .login(&server.url(), &server.fingerprint, USER, PASSWORD);
    let err = client.wait_for(T, |e| match e {
        Event::LoginFailed(err) => Some(err.clone()),
        _ => None,
    });
    assert_eq!(err.api_code(), Some(ErrorCode::VersionIncompatible));
    assert!(
        err.message().contains("version du protocole"),
        "{}",
        err.message()
    );
    assert!(!path.exists());

    // Jeton valide mais protocole différent : message clair, sans boucle de reconnexion.
    let mut ok = TestClient::new(path.clone());
    connect_first_time(&mut ok, &server);
    drop(ok);
    let mut stale = TestClient::with_protocol(path, Some(99));
    let link = stale.wait_link(T, |l| matches!(l, Link::Incompatible { .. }));
    match link {
        Link::Incompatible { message } => {
            assert!(
                message.contains("version 99")
                    && message.contains(&format!("version {}", protocol::wire::PROTOCOL_VERSION)),
                "{message}"
            )
        }
        _ => unreachable!(),
    }
    stale.expect_quiet(Duration::from_secs(2), "après l'incompatibilité");
}

#[test]
fn a_command_has_a_visible_effect_in_the_events() {
    let dir = temp_dir("cmd");
    let server = Server::start(&dir);
    let mut client = TestClient::new(store_path(&dir));
    connect_first_time(&mut client, &server);

    let reply = client
        .call(Request::json(
            "POST",
            format!("/api/devices/{PLUG}/on-off"),
            &serde_json::json!({"command": "Off"}),
        ))
        .unwrap();
    assert_eq!(reply.status, 202);
    // L'effet arrive par le WebSocket : la prise s'éteint.
    client.wait_for(Duration::from_secs(20), |e| match e {
        Event::Live(ev) => match **ev {
            WireEvent::Reading {
                node_id,
                metric: Metric::OnOff,
                value,
                ..
            } if node_id == PLUG && value == 0.0 => Some(()),
            _ => None,
        },
        // Machine lente : le client a pris du retard, l'effet est dans l'état complet renvoyé.
        Event::Snapshot(state) => state
            .devices
            .iter()
            .filter(|d| d.device.node_id == PLUG)
            .flat_map(|d| &d.latest)
            .any(|r| r.metric == Metric::OnOff && r.value == 0.0)
            .then_some(()),
        _ => None,
    });

    // Un identifiant inconnu : le code stable devient une phrase française.
    let err = client
        .call(Request::json(
            "POST",
            "/api/devices/42/on-off",
            &serde_json::json!({"command": "On"}),
        ))
        .unwrap_err();
    assert_eq!(err.api_code(), Some(ErrorCode::NotFound));
    assert!(
        err.message().starts_with("Introuvable"),
        "{}",
        err.message()
    );
}

#[test]
fn history_csv_and_plan_come_from_the_server() {
    let dir = temp_dir("hist");
    let server = Server::start(&dir);
    let mut client = TestClient::new(store_path(&dir));
    connect_first_time(&mut client, &server);

    // Les points de l'historique du mode démo sont écrits en tâche de fond : on les attend avec
    // un délai borné plutôt que de supposer qu'ils sont déjà là à la première lecture.
    let since = protocol::events::now_unix() - 3600.0;
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    let history: HistoryResponse = loop {
        let history: HistoryResponse = client
            .call(Request::get(format!(
                "/api/devices/{LIVING}/history?since={since}&metrics=temperature,humidity"
            )))
            .unwrap()
            .json()
            .unwrap();
        if history
            .points
            .iter()
            .any(|p| p.metric == Metric::Temperature)
        {
            break history;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "aucun point de température après 20 s : {} point(s)",
            history.points.len()
        );
        std::thread::sleep(Duration::from_millis(200));
    };
    assert!(history.points.windows(2).all(|w| w[0].at <= w[1].at));

    let csv = client
        .call(Request::get(format!(
            "/api/devices/{LIVING}/history.csv?since={since}"
        )))
        .unwrap();
    assert!(String::from_utf8(csv.body)
        .unwrap()
        .starts_with("timestamp_unix"));

    // Le plan : lu, remplacé, rediffusé à tous (dernière modification gagnante).
    let plan: serde_json::Value = client
        .call(Request::get("/api/plan"))
        .unwrap()
        .json()
        .unwrap();
    let mut changed = plan.clone();
    changed["floors"][0]["name"] = serde_json::json!("Rez-de-chaussée testé");
    let id = client
        .backend
        .call(Request::json("PUT", "/api/plan", &changed));
    // La diffusion peut arriver avant ou après la réponse : on attend les deux.
    let (mut replied, mut broadcast) = (false, false);
    client.wait_for(Duration::from_secs(20), |e| {
        match e {
            Event::Reply { id: got, result } if *got == id => {
                assert!(result.is_ok(), "{result:?}");
                replied = true;
            }
            Event::Live(ev) => {
                if let WireEvent::PlanChanged { plan } = &**ev {
                    broadcast |= plan.0.floors[0].name == "Rez-de-chaussée testé";
                }
            }
            _ => {}
        }
        (replied && broadcast).then_some(())
    });
}

/// Les fichiers (export, CSV, sauvegarde à importer) sont écrits et lus par les fils réseau, pas
/// par l'interface : le corps téléchargé va directement dans le fichier.
#[test]
fn files_are_written_and_read_by_the_network_threads() {
    let dir = temp_dir("files");
    let server = Server::start(&dir);
    let mut client = TestClient::new(store_path(&dir));
    connect_first_time(&mut client, &server);

    let since = protocol::events::now_unix() - 3600.0;
    let csv_path = format!("/api/devices/{LIVING}/history.csv?since={since}");
    let target = dir.join("releve.csv");
    let id = client
        .backend
        .download(Request::get(csv_path.clone()), target.clone(), false);
    let reply = client.wait_for(T, |e| match e {
        Event::Reply { id: got, result } if *got == id => Some(result.clone()),
        _ => None,
    });
    assert!(
        reply.unwrap().body.is_empty(),
        "le corps est dans le fichier"
    );
    assert!(std::fs::read_to_string(&target)
        .unwrap()
        .starts_with("timestamp_unix"));

    // Privé : en 0600 (la sauvegarde contient des clés).
    let secret = dir.join("secret.ostal");
    let id = client
        .backend
        .download(Request::get(csv_path), secret.clone(), true);
    client
        .wait_for(T, |e| match e {
            Event::Reply { id: got, result } if *got == id => Some(result.clone()),
            _ => None,
        })
        .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&secret).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    // Une écriture impossible est une erreur lisible, pas un silence.
    let id = client.backend.download(
        Request::get("/api/state"),
        dir.join("absent").join("x.json"),
        false,
    );
    let reply = client.wait_for(T, |e| match e {
        Event::Reply { id: got, result } if *got == id => Some(result.clone()),
        _ => None,
    });
    assert!(matches!(reply, Err(NetError::Local(_))), "{reply:?}");

    // Lecture : contenu partagé, plafond respecté, fichier absent signalé.
    let backup = dir.join("a-importer.ostal");
    std::fs::write(&backup, vec![b'x'; 1000]).unwrap();
    let mut read = |path: PathBuf, max: u64| {
        let id = client.backend.read_file(path, max);
        client.wait_for(T, |e| match e {
            Event::FileRead { id: got, result } if *got == id => Some(result.clone()),
            _ => None,
        })
    };
    assert_eq!(read(backup.clone(), 2000).unwrap().len(), 1000);
    assert!(matches!(read(backup, 10), Err(NetError::Local(m)) if m.contains("volumineux")));
    assert!(read(dir.join("absent.ostal"), 10).is_err());
}

/// Contrôleur minimal mais valide : clé P-256 valide et vrais certificats DER (l'import les décode).
const CONTROLLER: &str = r#"{"version":1,"identity":{"fabric_id":1,"controller_node_id":2,
    "ca_private_key":"0101010101010101010101010101010101010101010101010101010101010101","ca_cert_der":"308201973082013da00302010202022711300a06082a8648ce3d04030230223120301e060a2b0601040182a27c01040c1030303030303030303030303030303031301e170d3236313130393034343031315a170d3436313130343034343031315a30223120301e060a2b0601040182a27c01040c10303030303030303030303030303030313059301306072a8648ce3d020106082a8648ce3d030107034200046ff03b949241ce1dadd43519e6960e0a85b41a69a05c328103aa2bce1594ca163c4f753a55bf01dc53f6c0b0c7eee78b40c6ff7d25a96e2282b989cef71c144aa3633061300f0603551d130101ff040530030101ff300e0603551d0f0101ff040403020106301d0603551d0e041604142e062c79665e7cd2c32e461b7c57c32c00f41430301f0603551d230418301680142e062c79665e7cd2c32e461b7c57c32c00f41430300a06082a8648ce3d0403020348003045022100a0ad077f7009fe47e1b2e99f902dd9d488ff83c2d24a8c920b471bbecbf076d4022027849229042f7bab0ee158034ef6acc3771bcaf82569d4f79c1dee30a9a1164b","controller_private_key":"0101010101010101010101010101010101010101010101010101010101010101","controller_cert_der":"308201db30820180a00302010202022711300a06082a8648ce3d04030230223120301e060a2b0601040182a27c01040c1030303030303030303030303030303031301e170d3236313130393034343031315a170d3436313130343034343031315a30443120301e060a2b0601040182a27c01010c10303030303030303030303030303030323120301e060a2b0601040182a27c01050c10303030303030303030303030303030313059301306072a8648ce3d020106082a8648ce3d030107034200046ff03b949241ce1dadd43519e6960e0a85b41a69a05c328103aa2bce1594ca163c4f753a55bf01dc53f6c0b0c7eee78b40c6ff7d25a96e2282b989cef71c144aa38183308180300c0603551d130101ff04023000300e0603551d0f0101ff04040302078030200603551d250101ff0416301406082b0601050507030206082b06010505070301301d0603551d0e041604142e062c79665e7cd2c32e461b7c57c32c00f41430301f0603551d230418301680142e062c79665e7cd2c32e461b7c57c32c00f41430300a06082a8648ce3d0403020349003046022100a81b41f4af9c837b22b558e3da844b9d2392a52ab5ac13dd6bf7f6ec7d0ac8b1022100c665d7c8927aca81a8507f3c117edbdd2d58dd87261db6e153021a5b53a1ed9b"},
    "nodes":[{"node_id":7,"name":"Capteur"}]}"#;

#[test]
fn import_is_checked_first_then_applied_and_the_client_reconnects() {
    let dir = temp_dir("import");
    std::fs::write(dir.join("controller.json"), CONTROLLER).unwrap();
    let mut server = Server::start(&dir);
    let mut client = TestClient::new(store_path(&dir));
    connect_first_time(&mut client, &server);

    // Corps de plusieurs Mo : sans `flush` du flux TLS, le serveur attendrait la fin du corps
    // jusqu'à son délai (408 après 15 s). Ici il répond tout de suite que ce n'est pas une
    // sauvegarde.
    let junk = vec![b'x'; 3 * 1024 * 1024];
    let started = std::time::Instant::now();
    let err = client
        .call(Request {
            body: Body::Bytes(junk),
            ..Request::new("POST", "/api/import?dry_run=1")
        })
        .unwrap_err();
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(err.api_code(), Some(ErrorCode::InvalidImport), "{err:?}");
    assert!(err
        .message()
        .starts_with("Ce fichier n'est pas une sauvegarde"));

    // Une vraie sauvegarde, celle que le serveur exporte lui-même.
    let export = client.call(Request::get("/api/export")).unwrap();
    assert!(export.body.len() > 100);

    // 1. Vérification (dry_run) : un résumé, rien n'est engagé.
    let check: ImportResponse = client
        .call(Request {
            body: Body::Bytes(export.body.clone()),
            ..Request::new("POST", "/api/import?dry_run=1")
        })
        .unwrap()
        .json()
        .unwrap();
    assert!(!check.restarting);
    assert_eq!(check.summary.devices, 1);
    assert!(!dir.join("import-en-attente.ostal").exists());

    // 2. Import réel : accepté, puis le serveur s'arrête (code 75) pour être relancé.
    let applied: ImportResponse = client
        .call(Request {
            body: Body::Bytes(export.body),
            ..Request::new("POST", "/api/import")
        })
        .unwrap()
        .json()
        .unwrap();
    assert!(applied.restarting);
    let status = server
        .wait_exit(Duration::from_secs(20))
        .expect("le serveur doit quitter");
    assert_eq!(status.code(), Some(75));

    // Le client voit la liaison tomber, puis se reconnecte tout seul quand le serveur revient.
    client.wait_link(T, |l| matches!(l, Link::Reconnecting { .. }));
    let _server = Server::start_on(&dir, &format!("127.0.0.1:{}", server.addr.port()));
    client.wait_link(Duration::from_secs(90), |l| {
        matches!(l, Link::Connected { .. })
    });
    client.wait_for(T, |e| matches!(e, Event::Snapshot(_)).then_some(()));
}

#[test]
fn http_parallelism_is_bounded_below_the_server_limit_per_address() {
    let dir = temp_dir("par");
    let server = Server::start(&dir);
    let mut client = TestClient::new(store_path(&dir));
    connect_first_time(&mut client, &server);
    // 60 requêtes d'un coup : le serveur ferme sans réponse au-delà de 16 connexions par
    // adresse. Toutes doivent aboutir.
    let mut pending: std::collections::HashSet<u64> = (0..60)
        .map(|_| client.backend.call(Request::get("/api/rule-runs")))
        .collect();
    let mut ok = 0;
    while !pending.is_empty() {
        let (id, result) = client.wait_for(Duration::from_secs(60), |e| match e {
            Event::Reply { id, result } => Some((*id, result.clone())),
            _ => None,
        });
        assert!(pending.remove(&id));
        assert!(result.is_ok(), "{result:?}");
        ok += 1;
    }
    assert_eq!(ok, 60);
}

#[test]
fn connection_loss_then_automatic_reconnection_with_a_fresh_state() {
    let dir = temp_dir("cut");
    let mut server = Server::start(&dir);
    let mut client = TestClient::new(store_path(&dir));
    connect_first_time(&mut client, &server);
    let addr = server.addr;
    let pinned = server.fingerprint.clone();
    server.kill();

    // Coupure : l'interface est prévenue (elle affichera « Plus de connexion à la maison »).
    client.wait_link(T, |l| matches!(l, Link::Reconnecting { .. }));
    // Pendant la coupure, une commande échoue franchement.
    let err = client.call(Request::get("/api/state")).unwrap_err();
    assert!(
        matches!(err, NetError::Unreachable(_) | NetError::Timeout),
        "{err:?}"
    );

    // Le serveur revient (même dossier, même port, même certificat) : reconnexion sans
    // intervention, avec un nouvel état complet.
    let server = Server::start_on(&dir, &format!("127.0.0.1:{}", addr.port()));
    assert_eq!(server.fingerprint, pinned);
    client.wait_link(Duration::from_secs(90), |l| {
        matches!(l, Link::Connected { .. })
    });
    client.wait_for(T, |e| matches!(e, Event::Snapshot(_)).then_some(()));
    drop(server);
}

#[test]
fn a_revoked_token_sends_the_client_back_to_the_login_screen() {
    let dir = temp_dir("revoked");
    let server = Server::start(&dir);
    let mut client = TestClient::new(store_path(&dir));
    connect_first_time(&mut client, &server);
    let token = saved_json(&dir)["token"].as_str().unwrap().to_string();

    // Une autre session (un autre client) révoque ce jeton.
    let revoke = direct(&server, &token, &Request::new("POST", "/api/logout"));
    assert_eq!(revoke.status, 204);

    let link = client.wait_link(Duration::from_secs(20), |l| {
        matches!(l, Link::LoggedOut { .. })
    });
    match link {
        Link::LoggedOut {
            url,
            pinned,
            reason,
        } => {
            assert!(pinned, "le certificat reste approuvé");
            assert_eq!(url.as_deref(), Some(server.url().as_str()));
            assert!(reason.unwrap().contains("reconnectez-vous"));
        }
        _ => unreachable!(),
    }
    // Le jeton est oublié, l'adresse et l'empreinte restent (pas de nouvelle confirmation).
    let v = saved_json(&dir);
    assert!(v["token"].is_null() && v["fingerprint"] == server.fingerprint.as_str());
    client.expect_quiet(
        Duration::from_secs(2),
        "après le retour à l'écran de connexion",
    );

    // Reconnexion avec le mot de passe, empreinte déjà épinglée.
    client
        .backend
        .login(&server.url(), &server.fingerprint, USER, PASSWORD);
    client.wait_for(T, |e| matches!(e, Event::Snapshot(_)).then_some(()));
}

#[test]
fn an_unknown_token_at_startup_is_the_same_as_a_revoked_one() {
    let dir = temp_dir("stale");
    let server = Server::start(&dir);
    let path = store_path(&dir);
    Store::at(path.clone())
        .save(&Saved {
            url: server.url(),
            fingerprint: server.fingerprint.clone(),
            token: Some("jeton-qui-n-existe-pas".into()),
            alt_urls: Vec::new(),
        })
        .unwrap();
    let mut client = TestClient::new(path);
    client.wait_link(T, |l| {
        matches!(
            l,
            Link::LoggedOut {
                url: Some(_),
                pinned: true,
                reason: Some(_)
            }
        )
    });
}

#[test]
fn logout_revokes_the_token_and_keeps_only_the_address_and_the_fingerprint() {
    let dir = temp_dir("logout");
    let server = Server::start(&dir);
    let path = store_path(&dir);
    let mut client = TestClient::new(path.clone());
    connect_first_time(&mut client, &server);
    let token = saved_json(&dir)["token"].as_str().unwrap().to_string();

    client.backend.logout();
    let link = client.wait_link(T, |l| matches!(l, Link::LoggedOut { .. }));
    assert_eq!(
        link,
        Link::LoggedOut {
            url: Some(server.url()),
            pinned: true,
            reason: None
        }
    );
    let notice = client.wait_for(T, |e| match e {
        Event::Notice(n) => Some(n.clone()),
        _ => None,
    });
    assert!(notice.contains("révoqué"), "{notice}");
    // Le fichier garde l'adresse et l'empreinte, jamais le jeton révoqué.
    let kept = saved_json(&dir);
    assert_eq!(kept["url"], server.url());
    assert_eq!(kept["fingerprint"], server.fingerprint);
    assert!(kept["token"].is_null(), "{kept}");
    assert!(!std::fs::read_to_string(&path).unwrap().contains(&token));
    // Le jeton ne vaut plus rien côté serveur.
    let check = direct(&server, &token, &Request::get("/api/state"));
    assert_eq!(check.status, 401);
    // Un `Live` déjà parti du fil de lecture au moment de la déconnexion peut encore arriver
    // juste après `LoggedOut` : on le laisse passer pendant 500 ms, puis plus rien ne doit venir
    // (la lecture est bien arrêtée), et aucune commande n'est possible.
    let settle = std::time::Instant::now() + Duration::from_millis(500);
    while let Some(left) = settle.checked_duration_since(std::time::Instant::now()) {
        match client.events.recv_timeout(left) {
            Ok(Event::Live(_)) | Err(_) => {}
            Ok(other) => panic!("après la déconnexion : événement inattendu {other:?}"),
        }
    }
    client.expect_quiet(Duration::from_secs(2), "après la déconnexion");
    let err = client.call(Request::get("/api/state")).unwrap_err();
    assert!(matches!(err, NetError::Unreachable(_)));
}

#[test]
fn events_arrive_in_unbroken_sequence_without_resync() {
    let dir = temp_dir("seq");
    let server = Server::start(&dir);
    let mut client = TestClient::new(store_path(&dir));
    connect_first_time(&mut client, &server);
    let mut seen = 0;
    client.wait_for(Duration::from_secs(20), |e| match e {
        Event::Live(_) => {
            seen += 1;
            (seen >= 5).then_some(())
        }
        Event::Link(Link::Resyncing | Link::Reconnecting { .. }) => {
            panic!("resynchronisation inattendue")
        }
        _ => None,
    });
}

/// Le serveur ferme une connexion muette après 60 s sans signe de vie du client : le client doit
/// répondre à ses pings (toutes les 20 s). La liaison doit donc survivre bien au-delà.
#[test]
fn the_link_survives_the_servers_pings_beyond_its_idle_limit() {
    let dir = temp_dir("pings");
    let server = Server::start(&dir);
    let mut client = TestClient::new(store_path(&dir));
    connect_first_time(&mut client, &server);
    let until = std::time::Instant::now() + Duration::from_secs(75);
    while let Some(left) = until.checked_duration_since(std::time::Instant::now()) {
        match client.events.recv_timeout(left) {
            // Le serveur peut renvoyer un état complet sur la même liaison (client « en retard »
            // au démarrage, quand un processus affamé de CPU rate une rafale d'événements) : le
            // client annonce alors `Connected` puis `Snapshot`, sans rien perdre. Ce n'est pas
            // ce que le test surveille. Toute vraie coupure passe, elle, par un autre état
            // (`Reconnecting`, `Connecting`, `Resyncing`, `LoggedOut`…) : celle-là échoue.
            Ok(Event::Link(Link::Connected { .. }) | Event::Snapshot(_)) => {}
            Ok(Event::Link(link)) => panic!("la liaison a changé d'état : {link:?}"),
            Ok(_) | Err(_) => {}
        }
    }
}

#[test]
fn a_second_address_takes_over_when_the_first_does_not_answer() {
    let dir = temp_dir("alts");
    let server = Server::start(&dir);
    let path = store_path(&dir);
    // Adresse « maison » qui ne répond pas (port 1), adresse « à distance » qui est le vrai
    // serveur : même certificat, donc même empreinte.
    let dead = "https://127.0.0.1:1".to_string();
    let mut client = TestClient::new(path.clone());
    client.backend.set_alt_urls(vec![server.url()]);
    client
        .backend
        .login(&dead, &server.fingerprint, USER, PASSWORD);
    client.wait_link(T, |l| matches!(l, Link::Connected { .. }));
    client.wait_for(T, |e| matches!(e, Event::Snapshot(_)).then_some(()));
    // Le fichier garde l'adresse principale et la liste des autres ; jamais un seul champ de plus.
    let saved = saved_json(&dir);
    assert_eq!(saved["url"], dead);
    assert_eq!(saved["alt_urls"][0], server.url());
    // Les requêtes passent par l'adresse qui répond.
    assert!(client.call(Request::get("/api/version")).is_ok());

    // Relance : même repli, sans mot de passe.
    drop(client);
    let mut again = TestClient::new(path);
    again.wait_link(T, |l| matches!(l, Link::Connected { .. }));
    again.wait_for(T, |e| matches!(e, Event::Snapshot(_)).then_some(()));
}

#[test]
fn this_mac_is_a_named_connection_with_a_stable_id_and_old_protocol_stays_unknown() {
    let dir = temp_dir("install");
    let server = Server::start(&dir);
    let path = store_path(&dir);
    let mut client = TestClient::new(path.clone());
    connect_first_time(&mut client, &server);
    let list = |client: &mut TestClient| -> Vec<serde_json::Value> {
        let resp = client
            .call(Request::get("/api/me/installations"))
            .expect("liste des connexions");
        resp.json::<serde_json::Value>().unwrap()["connections"]
            .as_array()
            .unwrap()
            .clone()
    };
    let first = list(&mut client);
    assert_eq!(first.len(), 1, "{first:?}");
    assert_eq!(first[0]["kind"], "mac");
    assert_eq!(first[0]["device"], "computer");
    assert_eq!(first[0]["current"], true);
    assert_eq!(first[0]["unknown"], false);
    let id = first[0]["id"].as_str().unwrap().to_string();
    assert!(!first[0]["name"].as_str().unwrap().is_empty());

    // Se déconnecter puis se reconnecter depuis ce Mac : la même connexion, pas une de plus.
    client.backend.logout();
    client.wait_link(T, |l| matches!(l, Link::LoggedOut { .. }));
    client.backend.login_saved(USER, PASSWORD);
    client.wait_for(T, |e| matches!(e, Event::Snapshot(_)).then_some(()));
    let second = list(&mut client);
    assert_eq!(second.len(), 1, "{second:?}");
    assert_eq!(second[0]["id"].as_str().unwrap(), id);
    drop(client);

    // Un client qui parle encore la version 3 ne dit rien de lui : connexion inconnue, et il marche.
    let mut old = TestClient::with_protocol(dir.join("ancien").join("connexion.json"), Some(3));
    connect_first_time(&mut old, &server);
    let mine = {
        let resp = old.call(Request::get("/api/me/installations")).unwrap();
        resp.json::<serde_json::Value>().unwrap()["connections"]
            .as_array()
            .unwrap()
            .clone()
    };
    // La connexion de ce Mac (fermée à l'instant, mais sa session reste ouverte côté serveur) et
    // celle de l'ancien client, qui ne dit rien de lui.
    assert_eq!(mine.len(), 2, "{mine:?}");
    let unknown: Vec<_> = mine.iter().filter(|c| c["unknown"] == true).collect();
    assert_eq!(unknown.len(), 1);
    assert_eq!(unknown[0]["name"], "Connexion inconnue");
    assert_eq!(unknown[0]["current"], true);
}

#[test]
fn back_on_the_home_network_the_client_returns_to_the_main_address() {
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};

    let dir = temp_dir("home");
    let server = Server::start(&dir);
    let path = store_path(&dir);
    // L'adresse « maison » est d'abord morte : un port réservé puis libéré.
    let home_port = {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().port()
    };
    let home = format!("https://127.0.0.1:{home_port}");
    ostal_client::net::set_home_check_interval(Duration::from_millis(500));
    let mut client = TestClient::new(path.clone());
    client.backend.set_alt_urls(vec![server.url()]);
    client
        .backend
        .login(&home, &server.fingerprint, USER, PASSWORD);
    client.wait_link(T, |l| matches!(l, Link::Connected { .. }));

    // La maison redevient joignable : un relais TCP vers le même serveur (même certificat).
    let upstream = server.addr;
    let relay = TcpListener::bind(("127.0.0.1", home_port)).unwrap();
    std::thread::spawn(move || {
        for incoming in relay.incoming().map_while(Result::ok) {
            std::thread::spawn(move || {
                let Ok(out) = TcpStream::connect(upstream) else {
                    return;
                };
                let (mut a, mut b) = (incoming.try_clone().unwrap(), out.try_clone().unwrap());
                let (mut c, mut d) = (incoming, out);
                std::thread::spawn(move || {
                    let mut buf = [0u8; 8192];
                    while let Ok(n) = a.read(&mut buf) {
                        if n == 0 || b.write_all(&buf[..n]).is_err() {
                            break;
                        }
                    }
                });
                let mut buf = [0u8; 8192];
                while let Ok(n) = d.read(&mut buf) {
                    if n == 0 || c.write_all(&buf[..n]).is_err() {
                        break;
                    }
                }
            });
        }
    });
    let notice = client.wait_for(Duration::from_secs(30), |e| match e {
        Event::Notice(text) if text.contains("Retour à l'adresse principale") => {
            Some(text.clone())
        }
        _ => None,
    });
    assert!(notice.contains(&home_port.to_string()), "{notice}");
    client.wait_link(T, |l| matches!(l, Link::Connected { .. }));
    ostal_client::net::set_home_check_interval(Duration::from_secs(30));
}

/// Une demande d'agent d'IA, de bout en bout contre le vrai serveur de démonstration : l'agent
/// demande, l'app la lit et l'autorise, l'agent obtient ce qu'il a demandé, pas autre chose.
#[test]
fn an_agent_request_is_listed_approved_and_then_passes() {
    use ostal_client::requests;
    use serde_json::{json, Value};

    let dir = temp_dir("agent-request");
    let server = Server::start(&dir);
    let mut client = TestClient::new(dir.join("client/connexion.json"));
    connect_first_time(&mut client, &server);

    // Le jeton de l'agent est créé depuis la session, avec le seul droit de lire et de changer le
    // mode ; l'interrupteur général s'allume en ligne de commande.
    let created = client
        .call(Request::json(
            "POST",
            "/api/agents",
            &json!({"label": "Claude Code", "scopes": ["read", "mode"]}),
        ))
        .unwrap();
    let token = created.json::<Value>().unwrap()["token"]
        .as_str()
        .unwrap()
        .to_string();
    enable_agents(&dir);

    let tool = |name: &str, arguments: Value| -> Value {
        let call = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                          "params": {"name": name, "arguments": arguments}});
        mcp(&server, &token, &call)["result"]["structuredContent"].clone()
    };
    let wait = tool("ostal_set_mode", json!({"mode": "vacances"}));
    assert_eq!(wait["status"], "confirmation_required", "{wait}");
    let id = wait["confirmation_id"].as_str().unwrap().to_string();

    let list = client.call(Request::get(requests::PATH)).unwrap();
    let cards = requests::cards(&list.json::<Value>().unwrap(), 0.0);
    assert_eq!(cards.len(), 1);
    assert_eq!(
        (cards[0].id.as_str(), cards[0].title().as_str()),
        (id.as_str(), "Claude Code demande")
    );
    assert!(cards[0].text.contains("Vacances"), "{:?}", cards[0]);

    let path = requests::decision_path(&id, true);
    assert_eq!(client.call(Request::new("POST", path)).unwrap().status, 202);
    let done = tool(
        "ostal_set_mode",
        json!({"mode": "vacances", "confirmation_id": id}),
    );
    assert_eq!(done["changed"], true, "{done}");
}

/// Un appel MCP : la requête est écrite à la main, l'app n'envoie pas l'en-tête de version du
/// protocole que ce serveur exige.
fn mcp(server: &Server, token: &str, message: &serde_json::Value) -> serde_json::Value {
    use std::io::{Read, Write};
    let addr = ServerAddr::parse(&server.url()).unwrap();
    let mut stream =
        ostal_client::net::tls::connect(&addr, &Trust::Pinned(server.fingerprint.clone()))
            .unwrap()
            .stream;
    let body = message.to_string();
    write!(
        stream,
        "POST /mcp HTTP/1.1\r\nHost: {}\r\nAuthorization: Bearer {token}\r\n\
         Accept: application/json\r\nContent-Type: application/json\r\n\
         MCP-Protocol-Version: 2025-11-25\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        addr.authority(),
        body.len(),
    )
    .unwrap();
    stream.flush().unwrap();
    let mut answer = Vec::new();
    // Une fermeture sans `close_notify` rend une erreur après les données : elles suffisent.
    let _ = stream.read_to_end(&mut answer);
    let answer = String::from_utf8_lossy(&answer);
    let (head, body) = answer.split_once("\r\n\r\n").expect("réponse HTTP");
    assert!(head.starts_with("HTTP/1.1 200"), "{head} {body}");
    serde_json::from_str(body).unwrap()
}
