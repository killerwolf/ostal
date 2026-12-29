//! La reconnaissance des visages de bout en bout (lot 2, serveur) : un vrai serveur HTTPS dans le
//! processus, dossier jetable, 127.0.0.1, moteur **factice** et visages factices (aucune photo,
//! aucun modèle).

mod common;
#[path = "support/fake_camera.rs"]
mod fake_camera;
#[path = "support/in_process.rs"]
mod in_process;

use std::sync::Arc;
use std::time::Duration;

use serde_json::json;

use common::Client;
use ostal_server::faces::fake::{image, FakeEngine};
use ostal_server::faces::settings::Settings;
use ostal_server::rights::Capability;
use protocol::wire::{DetectedClass, DetectionEventView, PROTOCOL_VERSION};

const PASSWORD: &str = "mot-de-passe-jetable-du-test";

fn event(rig: &in_process::Rig, n: u64) -> DetectionEventView {
    DetectionEventView {
        id: format!("{}-{}", 1_763_500_000_000 + n, rig.with_sub),
        camera_id: rig.with_sub,
        camera_name: "Entrée".into(),
        classes: vec![DetectedClass::Personne],
        score: 0.9,
        start: 1_763_500_000.0 + n as f64,
        end: 1_763_500_012.0 + n as f64,
        has_clip: false,
        clip_s: 0.0,
        in_progress: false,
        description: None,
        niveau: None,
        faces: Vec::new(),
    }
}

#[test]
fn faces_end_to_end_with_the_fake_engine() {
    let dir = common::temp_dir("faces");
    let rig = in_process::start(in_process::Setup {
        data_dir: &dir,
        listen: "127.0.0.1:0",
        password: PASSWORD,
        camera_addr: "127.0.0.1:0",
        camera: Default::default(),
        client_write_timeout: Duration::from_secs(10),
    });
    let client = Client::new(rig.server.addr, &rig.fingerprint);
    let faces = rig.hub.detection().faces();
    common::runtime().block_on(async {
        // Sans jeton : tout est refusé.
        for (method, path) in [
            ("GET", "/api/faces/status"),
            ("GET", "/api/faces/groups"),
            ("GET", "/api/faces/thumb/0123456789abcdef"),
            ("POST", "/api/me/faces/consent"),
            ("DELETE", "/api/me/faces"),
        ] {
            assert_eq!(
                client.request(method, path, None, None).await.status,
                401,
                "{path}"
            );
        }
        let resp = client
            .login_as(in_process::USER, PASSWORD, PROTOCOL_VERSION)
            .await;
        assert_eq!(resp.status, 200, "{}", resp.text());
        let token = resp.json()["token"].as_str().unwrap().to_string();

        // Éteinte par défaut ; l'interrupteur est en lecture seule pour l'API.
        let status = client.get("/api/faces/status", &token).await.json();
        assert_eq!(status["enabled"], false);
        assert_eq!(status["available"], false);
        assert_eq!(status["engine"], "éteinte");
        for method in ["PUT", "POST"] {
            let r = client
                .send_json(
                    method,
                    "/api/faces/settings",
                    &token,
                    &json!({"enabled": true}),
                )
                .await;
            assert_eq!(
                (r.status, r.code().as_str()),
                (403, "forbidden"),
                "{method}"
            );
            assert!(r.text().contains("Ostal Server"), "{}", r.text());
        }
        assert!(!faces.settings().enabled, "l'API n'a rien changé");
        assert!(
            !dir.join("serveur").join("visages").exists(),
            "rien d'écrit"
        );

        // Allumée sur le Mac, sans moteur réel : « moteur indisponible ».
        faces
            .update(Settings {
                enabled: true,
                ..Settings::default()
            })
            .unwrap();
        let status = client.get("/api/faces/status", &token).await.json();
        assert_eq!(status["engine"], "moteur indisponible");
        assert_eq!(status["available"], false);
        // Avec le moteur factice : prête.
        faces.set_engine(Some(Arc::new(FakeEngine)));
        let status = client.get("/api/faces/status", &token).await.json();
        assert_eq!(status["available"], true);
        assert_eq!(status["my_consent"], false);

        // Mon accord : sans lui, je ne suis pas proposé.
        let mut ws = client.ws(&token, PROTOCOL_VERSION).await.expect("ws");
        let me = &rig.user_id;
        let groups = client.get("/api/faces/groups", &token).await.json();
        assert_eq!(groups["consenting"].as_array().unwrap().len(), 0);
        let r = client
            .send_json(
                "POST",
                "/api/me/faces/consent",
                &token,
                &json!({"consent": true}),
            )
            .await;
        assert_eq!(r.status, 202, "{}", r.text());
        let status = client.get("/api/faces/status", &token).await.json();
        assert_eq!(status["my_consent"], true);

        // Un passage fini : le fil des visages cherche, regroupe, et le dit.
        let ev = event(&rig, 1);
        let jpeg = image("7");
        rig.hub
            .detection()
            .store()
            .save(ev.clone(), Some(&jpeg), None)
            .unwrap();
        faces.on_close(&rig.hub, &ev, &jpeg, 0);
        common::wait_event(&mut ws, "faces_changed", Duration::from_secs(10), |_| true).await;
        let one = client
            .get(&format!("/api/events/{}", ev.id), &token)
            .await
            .json();
        assert_eq!(one["faces"].as_array().unwrap().len(), 1);
        assert!(one["faces"][0]["person"].is_null(), "pas encore nommé");

        let groups = client.get("/api/faces/groups", &token).await.json();
        let list = groups["groups"].as_array().unwrap();
        assert_eq!(list.len(), 1);
        let group = list[0]["id"].as_str().unwrap().to_string();
        let thumb_id = list[0]["thumbs"][0].as_str().unwrap().to_string();
        assert_eq!(groups["consenting"][0]["person"], me.as_str());
        // Jamais de signature dans ce qui sort.
        assert!(!groups.to_string().contains("vec"), "{groups}");

        // La vignette : un JPEG ; identifiant invalide 400, inconnu 404.
        let thumb = client
            .get(&format!("/api/faces/thumb/{thumb_id}"), &token)
            .await;
        assert_eq!(thumb.status, 200);
        assert_eq!(thumb.headers["content-type"], "image/jpeg");
        assert_eq!(&thumb.body[..2], b"\xff\xd8");
        assert_eq!(
            client
                .get("/api/faces/thumb/../../etc", &token)
                .await
                .status,
            404
        );
        assert_eq!(client.get("/api/faces/thumb/zz", &token).await.status, 400);
        assert_eq!(
            client
                .get("/api/faces/thumb/0123456789abcdef", &token)
                .await
                .status,
            404
        );

        // Nommer demande le droit ; un compte inconnu ou invalide est refusé.
        rig.hub.rights().deny(Capability::ManageFaces);
        // Sans ce droit, ni les inconnus ni leurs vignettes ; les noms restent. Le refus ne dit pas si
        // la vignette existe.
        let seen = client.get("/api/faces/groups", &token).await.json();
        assert!(seen["groups"].as_array().unwrap().is_empty(), "{seen}");
        let status = client.get("/api/faces/status", &token).await.json();
        assert_eq!(status["unknown_groups"], 0);
        assert_eq!(seen["consenting"][0]["person"], me.as_str());
        for id in [thumb_id.as_str(), "0123456789abcdef"] {
            let r = client.get(&format!("/api/faces/thumb/{id}"), &token).await;
            assert_eq!((r.status, r.code().as_str()), (403, "forbidden"));
        }
        let path = format!("/api/faces/groups/{group}/assign");
        let r = client
            .send_json("POST", &path, &token, &json!({"person": me}))
            .await;
        assert_eq!((r.status, r.code().as_str()), (403, "forbidden"));
        rig.hub.rights().allow_all();
        let r = client
            .send_json("POST", &path, &token, &json!({"person": "inconnu"}))
            .await;
        assert_eq!(r.status, 404, "{}", r.text());
        let r = client
            .send_json("POST", &path, &token, &json!({"person": "../x"}))
            .await;
        assert_eq!(r.status, 400);
        let r = client.send_json("POST", &path, &token, &json!({})).await;
        assert_eq!(r.status, 400, "compte manquant");
        let r = client
            .send_json("POST", &path, &token, &json!({"person": me}))
            .await;
        assert_eq!(r.status, 202, "{}", r.text());
        let one = client
            .get(&format!("/api/events/{}", ev.id), &token)
            .await
            .json();
        assert_eq!(one["faces"][0]["person"], me.as_str());
        let status = client.get("/api/faces/status", &token).await.json();
        assert_eq!(status["my_signatures"], 1);
        assert_eq!(status["unknown_groups"], 0);

        // Sans le droit, on ne met un nom sur aucun visage, pas même le sien.
        let event_path = format!("/api/events/{}/faces/0/assign", ev.id);
        rig.hub.rights().deny(Capability::ManageFaces);
        let r = client
            .send_json("POST", &event_path, &token, &json!({"person": me}))
            .await;
        assert_eq!(r.status, 403, "{}", r.text());
        // Mes propres vignettes me restent ouvertes.
        let seen = client.get("/api/faces/groups", &token).await.json();
        let own = seen["people"][0]["thumbs"][0].as_str().unwrap().to_string();
        let r = client.get(&format!("/api/faces/thumb/{own}"), &token).await;
        assert_eq!(r.status, 200);
        // « Ce n'est pas moi » marche même sans le droit : le passage porte mon nom.
        // Corriger depuis l'événement : « Ce n'est pas moi » (le serveur apprend : la signature quitte ma
        // fiche et retourne aux inconnus, avec sa caméra), puis « C'est moi ».
        let r = client
            .send_json("POST", &event_path, &token, &json!({"person": null}))
            .await;
        assert_eq!(r.status, 202, "{}", r.text());
        // Il ne porte plus mon nom : ce n'est plus à moi de le corriger.
        let r = client
            .send_json("POST", &event_path, &token, &json!({"person": null}))
            .await;
        assert_eq!(r.status, 403, "{}", r.text());
        rig.hub.rights().allow_all();
        let one = client
            .get(&format!("/api/events/{}", ev.id), &token)
            .await
            .json();
        assert!(one["faces"][0]["person"].is_null());
        let groups = client.get("/api/faces/groups", &token).await.json();
        assert_eq!(groups["groups"][0]["cameras"][0], rig.with_sub.to_string());
        assert_eq!(groups["without_consent"].as_array().unwrap().len(), 0);
        let r = client
            .send_json("POST", &event_path, &token, &json!({"person": me}))
            .await;
        assert_eq!(r.status, 202, "{}", r.text());
        let one = client
            .get(&format!("/api/events/{}", ev.id), &token)
            .await
            .json();
        assert_eq!(one["faces"][0]["person"], me.as_str());
        for (path, status) in [
            (format!("/api/events/{}/faces/9/assign", ev.id), 404),
            ("/api/events/MAJ/faces/0/assign".to_string(), 400),
        ] {
            let r = client
                .send_json("POST", &path, &token, &json!({"person": null}))
                .await;
            assert_eq!(r.status, status, "{path}");
        }

        // Corriger : « ce n'est pas moi » renvoie la signature aux inconnus ; « c'est moi » la reprend.
        let sig_path = format!("/api/faces/{thumb_id}/assign");
        let r = client
            .send_json("POST", &sig_path, &token, &json!({"person": null}))
            .await;
        assert_eq!(r.status, 202, "{}", r.text());
        let status = client.get("/api/faces/status", &token).await.json();
        assert_eq!(
            (
                status["my_signatures"].as_u64(),
                status["unknown_groups"].as_u64()
            ),
            (Some(0), Some(1))
        );
        let r = client
            .send_json("POST", &sig_path, &token, &json!({"person": me}))
            .await;
        assert_eq!(r.status, 202);
        // Réunir, ignorer : identifiants vérifiés.
        let r = client
            .send_json(
                "POST",
                "/api/faces/groups/0123456789abcdef/ignore",
                &token,
                &json!({}),
            )
            .await;
        assert_eq!(r.status, 404);
        let r = client
            .send_json(
                "POST",
                "/api/faces/groups/xyz/merge",
                &token,
                &json!({"b": "zz"}),
            )
            .await;
        assert_eq!(r.status, 400);

        // Oublier mon visage : toujours permis, même sans le droit « commandes », même éteinte.
        rig.hub.rights().deny(Capability::ManageFaces);
        faces.update(Settings::default()).unwrap();
        let r = client
            .request("DELETE", "/api/me/faces", Some(&token), None)
            .await;
        assert_eq!(r.status, 202, "{}", r.text());
        rig.hub.rights().allow_all();
        let one = client
            .get(&format!("/api/events/{}", ev.id), &token)
            .await
            .json();
        assert!(
            one["faces"].as_array().is_none_or(Vec::is_empty),
            "« Personne »"
        );
        let status = client.get("/api/faces/status", &token).await.json();
        assert_eq!(status["my_signatures"], 0);
        assert_eq!(
            client
                .get(&format!("/api/faces/thumb/{thumb_id}"), &token)
                .await
                .status,
            404,
            "plus de vignette"
        );
        let leftovers: Vec<_> = std::fs::read_dir(dir.join("serveur/visages/vignettes"))
            .map(|d| d.flatten().collect())
            .unwrap_or_default();
        assert!(leftovers.is_empty(), "{leftovers:?}");
        let r = client
            .send_json(
                "POST",
                "/api/me/faces/consent",
                &token,
                &json!({"consent": false}),
            )
            .await;
        assert_eq!(r.status, 202);
    });
}

#[test]
fn contacts_without_an_account_end_to_end_and_the_question_screen_only_uses_guarded_routes() {
    let dir = common::temp_dir("faces-contacts");
    let rig = in_process::start(in_process::Setup {
        data_dir: &dir,
        listen: "127.0.0.1:0",
        password: PASSWORD,
        camera_addr: "127.0.0.1:0",
        camera: Default::default(),
        client_write_timeout: Duration::from_secs(10),
    });
    let client = Client::new(rig.server.addr, &rig.fingerprint);
    let faces = rig.hub.detection().faces();
    common::runtime().block_on(async {
        // Sans session : tout est refusé, y compris ce que l'écran de la question appelle.
        for (method, path) in [
            ("POST", "/api/faces/contacts"),
            ("PUT", "/api/faces/contacts/c-0123456789abcdef"),
            ("DELETE", "/api/faces/contacts/c-0123456789abcdef"),
            ("PUT", "/api/mode"),
            ("POST", "/api/events/1763500000001-1/faces/0/assign"),
        ] {
            assert_eq!(
                client.request(method, path, None, None).await.status,
                401,
                "{method} {path}"
            );
        }
        let resp = client
            .login_as(in_process::USER, PASSWORD, PROTOCOL_VERSION)
            .await;
        assert_eq!(resp.status, 200, "{}", resp.text());
        let token = resp.json()["token"].as_str().unwrap().to_string();
        faces
            .update(Settings {
                enabled: true,
                ..Settings::default()
            })
            .unwrap();
        faces.set_engine(Some(Arc::new(FakeEngine)));
        let mut ws = client.ws(&token, PROTOCOL_VERSION).await.expect("ws");

        // L'accord de la personne est obligatoire ; le nom aussi.
        for body in [
            json!({"display_name": "Marie"}),
            json!({"display_name": "Marie", "agreed": false}),
            json!({"display_name": "  ", "agreed": true}),
        ] {
            let r = client
                .send_json("POST", "/api/faces/contacts", &token, &body)
                .await;
            assert_eq!(r.status, 400, "{body}: {}", r.text());
        }
        assert!(!dir.join("serveur/visages/contacts.json").exists());
        // Sans le droit « commandes » : refusé, avant tout.
        rig.hub.rights().deny(Capability::ManageFaces);
        for (method, path, body) in [
            (
                "POST",
                "/api/faces/contacts",
                json!({"display_name": "Marie", "agreed": true}),
            ),
            (
                "PUT",
                "/api/faces/contacts/c-0123456789abcdef",
                json!({"counts_as_house": false}),
            ),
            ("DELETE", "/api/faces/contacts/c-0123456789abcdef", json!({})),
        ] {
            let r = client.send_json(method, path, &token, &body).await;
            assert_eq!((r.status, r.code().as_str()), (403, "forbidden"), "{method}");
        }
        rig.hub.rights().allow_all();

        // Un contact, avec l'accord attesté par ce compte ; un enfant et la case décochée sont gardés.
        let r = client
            .send_json(
                "POST",
                "/api/faces/contacts",
                &token,
                &json!({"display_name": "Marie", "agreed": true, "child": true, "counts_as_house": false}),
            )
            .await;
        assert_eq!(r.status, 201, "{}", r.text());
        let contact = r.json();
        let id = contact["person"].as_str().unwrap().to_string();
        assert!(id.starts_with("c-") && id.len() == 18, "{id}");
        assert_eq!(contact["display_name"], "Marie");
        assert_eq!(contact["child"], true);
        assert_eq!(contact["counts_as_house"], false);
        assert!(!contact["agreed_by"].as_str().unwrap().is_empty());
        let groups = client.get("/api/faces/groups", &token).await.json();
        assert_eq!(groups["contacts"].as_array().unwrap().len(), 1);
        let proposed = groups["consenting"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["person"] == id.as_str())
            .expect("« C'est… » la propose");
        assert_eq!(proposed["contact"], true);
        assert!(
            groups["without_consent"]
                .as_array()
                .unwrap()
                .iter()
                .all(|p| p["person"] != id.as_str())
        );

        // La reconnaître : un visage inconnu devient Marie, qui n'est pas « de la maison » (case décochée).
        let ev = event(&rig, 2);
        let jpeg = image("9");
        rig.hub
            .detection()
            .store()
            .save(ev.clone(), Some(&jpeg), None)
            .unwrap();
        faces.on_close(&rig.hub, &ev, &jpeg, 0);
        common::wait_event(&mut ws, "faces_changed", Duration::from_secs(10), |_| true).await;
        let groups = client.get("/api/faces/groups", &token).await.json();
        let group = groups["groups"][0]["id"].as_str().unwrap().to_string();
        let r = client
            .send_json(
                "POST",
                &format!("/api/faces/groups/{group}/assign"),
                &token,
                &json!({"person": id}),
            )
            .await;
        assert_eq!(r.status, 202, "{}", r.text());
        let one = client
            .get(&format!("/api/events/{}", ev.id), &token)
            .await
            .json();
        assert_eq!(one["faces"][0]["person"], id.as_str());
        assert_eq!(one["faces"][0]["outside"], true);

        // Renommer, recocher : les identifiants sont vérifiés.
        let path = format!("/api/faces/contacts/{id}");
        let r = client
            .send_json(
                "PUT",
                &path,
                &token,
                &json!({"display_name": "Marie D.", "counts_as_house": true}),
            )
            .await;
        assert_eq!(r.status, 200, "{}", r.text());
        assert_eq!(r.json()["display_name"], "Marie D.");
        assert_eq!(r.json()["counts_as_house"], true);
        for (method, bad, status) in [
            ("PUT", "/api/faces/contacts/zz", 400),
            ("DELETE", "/api/faces/contacts/anna0123", 400),
            ("PUT", "/api/faces/contacts/c-ffffffffffffffff", 404),
            ("DELETE", "/api/faces/contacts/c-ffffffffffffffff", 404),
        ] {
            let r = client.send_json(method, bad, &token, &json!({})).await;
            assert_eq!(r.status, status, "{method} {bad}");
        }

        // Oubli complet : aucune trace sur le disque, le passage repasse à « Personne ».
        let r = client.request("DELETE", &path, Some(&token), None).await;
        assert_eq!(r.status, 202, "{}", r.text());
        let one = client
            .get(&format!("/api/events/{}", ev.id), &token)
            .await
            .json();
        assert!(one["faces"].as_array().is_none_or(Vec::is_empty));
        let groups = client.get("/api/faces/groups", &token).await.json();
        assert!(groups["contacts"].as_array().unwrap().is_empty());
        let visages = dir.join("serveur/visages");
        assert!(!visages.join("contacts.json").exists());
        for sub in ["personnes", "vignettes"] {
            let left: Vec<_> = std::fs::read_dir(visages.join(sub))
                .map(|d| d.flatten().collect())
                .unwrap_or_default();
            assert!(left.is_empty(), "{sub}: {left:?}");
        }

        // L'écran de la question n'emploie que des routes gardées : changer le mode demande le droit
        // « mode » (rien ne bouge sans lui), et « Ce n'est pas moi » ne touche que son propre nom.
        let mode_before = rig.hub.mode();
        rig.hub.rights().deny(Capability::ChangeMode);
        let r = client
            .send_json("PUT", "/api/mode", &token, &json!({"mode": "present"}))
            .await;
        assert_eq!((r.status, r.code().as_str()), (403, "forbidden"));
        assert_eq!(rig.hub.mode(), mode_before);
        rig.hub.rights().allow_all();
    });
}

#[test]
fn the_api_refuses_face_rules_that_open_or_change_the_mode_and_active_accounts_are_not_forgotten_for_them(
) {
    let dir = common::temp_dir("faces-rules");
    let rig = in_process::start(in_process::Setup {
        data_dir: &dir,
        listen: "127.0.0.1:0",
        password: PASSWORD,
        camera_addr: "127.0.0.1:0",
        camera: Default::default(),
        client_write_timeout: Duration::from_secs(10),
    });
    let client = Client::new(rig.server.addr, &rig.fingerprint);
    common::runtime().block_on(async {
        let resp = client
            .login_as(in_process::USER, PASSWORD, PROTOCOL_VERSION)
            .await;
        let token = resp.json()["token"].as_str().unwrap().to_string();
        use protocol::automation::{
            Action, CoverCommand, FaceFilter, OnOffCommand, Rule, RuleSet, Trigger,
        };
        let rule = |filter: FaceFilter, action: Action| {
            let mut r = Rule::new(1);
            r.name = "Retour d'Anna".into();
            r.trigger = Trigger::Detection {
                camera_id: None,
                classes: Vec::new(),
                faces: Some(filter),
            };
            r.actions = vec![action];
            serde_json::to_value(protocol::wire::TextIds(RuleSet {
                version: 1,
                rules: vec![r],
            }))
            .unwrap()
        };
        let house = FaceFilter::House;
        let person = FaceFilter::Person {
            person: "anna0123".into(),
        };
        for filter in [house.clone(), person] {
            for action in [
                Action::SetMode {
                    mode: protocol::mode::HomeMode::Present,
                },
                Action::Webhook {
                    url: "https://example.org/ouvre".into(),
                    body: String::new(),
                },
                Action::SetCover {
                    node_id: 5,
                    command: CoverCommand::Open,
                },
                Action::SetOnOff {
                    node_id: 5,
                    command: OnOffCommand::On,
                },
            ] {
                let r = client
                    .send_json(
                        "PUT",
                        "/api/rules",
                        &token,
                        &rule(filter.clone(), action.clone()),
                    )
                    .await;
                assert_eq!(r.status, 400, "{action:?}: {}", r.text());
                assert!(r.text().contains("visage"), "{}", r.text());
            }
        }
        // Une notification et la fermeture d'un volet passent ; le filtre « inconnu » ne change rien.
        let ok = client
            .send_json(
                "PUT",
                "/api/rules",
                &token,
                &rule(
                    house,
                    Action::Notify {
                        title: "{qui}".into(),
                        message: "x".into(),
                    },
                ),
            )
            .await;
        // 503 : le banc d'essai n'a pas de moteur d'automatisations ; ce qui compte, c'est que la validation passe.
        assert_ne!(ok.status, 400, "{}", ok.text());
        let mut free = Rule::new(1);
        free.trigger = Trigger::Detection {
            camera_id: None,
            classes: Vec::new(),
            faces: Some(FaceFilter::Unknown),
        };
        free.actions = vec![Action::SetMode {
            mode: protocol::mode::HomeMode::Present,
        }];
        let unknown = client
            .send_json(
                "PUT",
                "/api/rules",
                &token,
                &serde_json::to_value(protocol::wire::TextIds(RuleSet {
                    version: 1,
                    rules: vec![free],
                }))
                .unwrap(),
            )
            .await;
        assert_ne!(unknown.status, 400, "{}", unknown.text());
        // Cette connexion ne s'est pas nommée (`installation`), comme une app 2.0.0 : elle ne peut pas
        // effacer le filtre « qui » qu'elle ne connaît pas.
        let mut blind = Rule::new(1);
        blind.trigger = Trigger::Detection {
            camera_id: None,
            classes: Vec::new(),
            faces: None,
        };
        let body = serde_json::to_value(protocol::wire::TextIds(RuleSet {
            version: 1,
            rules: vec![blind],
        }))
        .unwrap();
        let r = client.send_json("PUT", "/api/rules", &token, &body).await;
        assert_eq!(r.status, 400, "{}", r.text());
        assert!(r.text().contains("trop ancienne"), "{}", r.text());
        // Oublier le visage d'un compte ACTIF par un autre : refusé (il s'oublie lui-même).
        let me = rig.user_id.clone();
        let r = client
            .request(
                "DELETE",
                &format!("/api/faces/accounts/{me}"),
                Some(&token),
                None,
            )
            .await;
        assert_eq!(r.status, 400, "{}", r.text());
        let r = client
            .request(
                "DELETE",
                "/api/faces/accounts/c-0123456789abcdef",
                Some(&token),
                None,
            )
            .await;
        assert_eq!(r.status, 400);
    });
}
