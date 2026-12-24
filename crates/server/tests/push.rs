//! Les notifications web push (ticket n° 17), de bout en bout : routes sous le jeton, abonnement,
//! essai, règle « Notifier » nettoyée puis chiffrée, abonnement expiré (410) oublié, révocation.
//! Un vrai serveur HTTPS dans le processus, dossier jetable, 127.0.0.1 ; l'envoi passe par un faux
//! service de push en mémoire : **rien ne sort de la machine**.

mod common;
#[path = "support/fake_camera.rs"]
mod fake_camera;
#[path = "support/in_process.rs"]
mod in_process;

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use serde_json::{json, Value};

use ostal_server::cameras::CameraDraft;
use ostal_server::events::Event;
use ostal_server::push::crypto;
use ostal_server::push::transport::{PushReply, PushRequest, SendError, Transport};
use protocol::wire::PROTOCOL_VERSION;

use common::Client;

const PASSWORD: &str = "mot-de-passe-jetable-du-test";
// Clés de l'appareil du RFC 8291, annexe A.
const UA_PRIVATE: &str = "q1dXpw3UpT5VOmu_cf_v6ih07Aems3njxI-JWgLcM94";
const UA_PUBLIC: &str =
    "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4";
const AUTH: &str = "BTBZMqHH6r4Tts7J_aSIgg";
const ENDPOINT: &str = "https://web.push.apple.com/QGuQyavXutnMH-test";

/// Le faux service : garde les envois, répond ce qu'on lui dit (201 par défaut).
#[derive(Default)]
struct FakeService {
    sent: Mutex<Vec<PushRequest>>,
    next: Mutex<Option<u16>>,
}

impl Transport for FakeService {
    fn post(&self, request: &PushRequest) -> Result<PushReply, SendError> {
        self.sent.lock().unwrap().push(request.clone());
        Ok(PushReply {
            status: self.next.lock().unwrap().take().unwrap_or(201),
            retry_after: None,
        })
    }
}

impl FakeService {
    fn wait_for(&self, n: usize) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while self.sent.lock().unwrap().len() < n {
            assert!(Instant::now() < deadline, "pas d'envoi n° {n}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Le message n° `i`, déchiffré comme le ferait le navigateur.
    fn message(&self, i: usize) -> Value {
        let body = self.sent.lock().unwrap()[i].body.clone();
        let d = |t: &str| URL_SAFE_NO_PAD.decode(t).unwrap();
        let as_public = &body[21..86];
        let secret = p256::SecretKey::from_slice(&d(UA_PRIVATE)).unwrap();
        let peer = p256::PublicKey::from_sec1_bytes(as_public).unwrap();
        let shared = p256::ecdh::diffie_hellman(secret.to_nonzero_scalar(), peer.as_affine());
        let keys = crypto::derive(
            shared.raw_secret_bytes(),
            &d(AUTH),
            &d(UA_PUBLIC),
            as_public,
            &body[..16],
        );
        let key = ring::aead::LessSafeKey::new(
            ring::aead::UnboundKey::new(&ring::aead::AES_128_GCM, &keys.cek).unwrap(),
        );
        let nonce = ring::aead::Nonce::try_assume_unique_for_key(&keys.nonce).unwrap();
        let mut record = body[86..].to_vec();
        let plain = key
            .open_in_place(nonce, ring::aead::Aad::empty(), &mut record)
            .unwrap();
        assert_eq!(plain.last(), Some(&0x02));
        serde_json::from_slice(&plain[..plain.len() - 1]).unwrap()
    }
}

fn rig(tag: &str) -> in_process::Rig {
    let dir = common::temp_dir(tag);
    in_process::start(in_process::Setup {
        data_dir: &dir,
        listen: "127.0.0.1:0",
        password: PASSWORD,
        camera_addr: "127.0.0.1:0",
        camera: Default::default(),
        client_write_timeout: Duration::from_secs(10),
    })
}

async fn send(client: &Client, method: &str, path: &str, token: &str, body: Value) -> common::Resp {
    client
        .request(method, path, Some(token), Some(body.to_string().as_bytes()))
        .await
}

#[test]
fn a_subscribed_device_gets_encrypted_clean_notifications_and_can_be_revoked() {
    let rig = rig("push");
    let fake = Arc::new(FakeService::default());
    rig.hub.push().set_transport(fake.clone());
    // Une caméra avec identifiant et mot de passe : ils ne doivent jamais apparaître.
    rig.hub
        .add_camera(&CameraDraft {
            name: "Garage".into(),
            url: format!("rtsp://127.0.0.1:{}/live/ch02_0", rig.camera.port),
            username: "gardien".into(),
            password: Some("Sesame-1234".into()),
            ..CameraDraft::default()
        })
        .unwrap();
    let client = Client::new(rig.server.addr, &rig.fingerprint);
    common::runtime().block_on(async {
        // Sans jeton : refusé.
        let anonymous = client.request("GET", "/api/push", None, None).await;
        assert_eq!(anonymous.status, 401);
        let login = client
            .login_as(in_process::USER, PASSWORD, PROTOCOL_VERSION)
            .await;
        let token = login.json()["token"].as_str().unwrap().to_string();

        let status = client.get("/api/push", &token).await;
        assert_eq!(status.status, 200, "{}", status.text());
        let status = status.json();
        assert_eq!(status["enabled"], true);
        assert_eq!(
            URL_SAFE_NO_PAD
                .decode(status["public_key"].as_str().unwrap())
                .unwrap()
                .len(),
            65
        );
        assert_eq!(status["subscriptions"], json!([]));

        // Une adresse qui n'est pas un service de push : refusée (pas de SSRF).
        let bad = send(&client, "POST", "/api/push/subscriptions", &token, json!({
            "endpoint": "https://192.168.1.1/push", "keys": {"p256dh": UA_PUBLIC, "auth": AUTH}
        }))
        .await;
        assert_eq!((bad.status, bad.code().as_str()), (400, "bad_request"));

        let sub = send(&client, "POST", "/api/push/subscriptions", &token, json!({
            "endpoint": ENDPOINT, "expirationTime": null,
            "keys": {"p256dh": UA_PUBLIC, "auth": AUTH}, "label": "iPhone"
        }))
        .await;
        assert_eq!(sub.status, 200, "{}", sub.text());
        let sub = sub.json();
        let id = sub["id"].as_str().unwrap().to_string();
        assert_eq!(sub["service"], "Apple");
        assert!(sub.get("endpoint").is_none());
        let listed = client.get("/api/push", &token).await.text();
        assert!(!listed.contains("QGuQyavXutnMH"), "l'adresse n'est jamais renvoyée");

        // L'essai.
        let test = client
            .request("POST", &format!("/api/push/subscriptions/{id}/test"), Some(&token), None)
            .await;
        assert_eq!(test.status, 202, "{}", test.text());
        fake.wait_for(1);
        assert_eq!(fake.message(0)["title"], "Notifications activées");
        {
            let sent = fake.sent.lock().unwrap();
            assert_eq!(sent[0].endpoint, ENDPOINT);
            assert!(sent[0].authorization.starts_with("vapid t="));
        }

        // Une règle « Notifier » dont le texte cite la caméra : nettoyé avant l'envoi.
        rig.hub.apply(&Event::Notification {
            title: "Garage".into(),
            message: format!(
                "Flux rtsp://gardien:Sesame-1234@127.0.0.1:{}/live/ch02_0 coupé (gardien, Sesame-1234, 00000000DEADBEEF)",
                rig.camera.port
            ),
            at: 0.0,
            passage: None,
        });
        fake.wait_for(2);
        let message = fake.message(1);
        let text = message.to_string();
        for leak in ["rtsp", "127.0.0.1", "gardien", "Sesame", "DEADBEEF"] {
            assert!(!text.contains(leak), "{leak} dans {text}");
        }
        assert_eq!(message["url"], "/app/");
        assert_eq!(fake.sent.lock().unwrap()[1].urgency, "high");

        // Catégorie décochée : la règle ne part plus vers cet appareil.
        let off = send(&client, "PUT", &format!("/api/push/subscriptions/{id}"), &token, json!({
            "categories": {"rules": false}
        }))
        .await;
        assert_eq!(off.json()["categories"]["rules"], false);
        rig.hub.apply(&Event::Notification {
            title: "x".into(),
            message: "y".into(),
            at: 0.0,
            passage: None,
        });
        // Réactivée ; le service répond 410 : l'abonnement est oublié.
        send(&client, "PUT", &format!("/api/push/subscriptions/{id}"), &token, json!({
            "categories": {"rules": true}
        }))
        .await;
        *fake.next.lock().unwrap() = Some(410);
        rig.hub.apply(&Event::Notification {
            title: "Porte".into(),
            message: "Ouverte".into(),
            at: 0.0,
            passage: None,
        });
        fake.wait_for(3);
        assert_eq!(fake.message(2)["title"], "Porte", "le message décoché n'est pas parti");
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let subs = client.get("/api/push", &token).await.json()["subscriptions"].clone();
            if subs == json!([]) {
                break;
            }
            assert!(Instant::now() < deadline, "abonnement expiré gardé");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }

        // Réabonné puis révoqué ; coupé, l'essai est refusé.
        let again = send(&client, "POST", "/api/push/subscriptions", &token, json!({
            "endpoint": ENDPOINT, "keys": {"p256dh": UA_PUBLIC, "auth": AUTH}, "label": "iPhone"
        }))
        .await
        .json();
        let id = again["id"].as_str().unwrap().to_string();
        let off = send(&client, "PUT", "/api/push", &token, json!({"enabled": false})).await;
        assert_eq!(off.json()["enabled"], false);
        let test = client
            .request("POST", &format!("/api/push/subscriptions/{id}/test"), Some(&token), None)
            .await;
        assert_eq!(test.status, 503);
        let gone = client
            .request("DELETE", &format!("/api/push/subscriptions/{id}"), Some(&token), None)
            .await;
        assert_eq!(gone.status, 202);
        let missing = client
            .request("DELETE", &format!("/api/push/subscriptions/{id}"), Some(&token), None)
            .await;
        assert_eq!(missing.status, 404);
        let invalid = client
            .request("DELETE", "/api/push/subscriptions/..%2F..", Some(&token), None)
            .await;
        assert_eq!(invalid.status, 400);
    });
    assert_eq!(fake.sent.lock().unwrap().len(), 3);
}

// ---------------------------------------------------------------------------
// Un abonnement vit autant que sa connexion, et un accès retiré ne revient pas tout seul
// ---------------------------------------------------------------------------

const SAM_PASSWORD: &str = "autre-mot-de-passe-du-test";
const PHONE: &str = "https://web.push.apple.com/telephone";
const PHONE_RENEWED: &str = "https://web.push.apple.com/telephone-renouvele";
const MAC: &str = "https://web.push.apple.com/ordinateur";
const TABLET: &str = "https://web.push.apple.com/tablette";

async fn login_from(client: &Client, password: &str, id: &str) -> String {
    login_user(client, in_process::USER, password, id).await
}

async fn login_user(client: &Client, username: &str, password: &str, id: &str) -> String {
    let body = json!({
        "username": username, "password": password,
        "protocol_version": PROTOCOL_VERSION,
        "installation": {"id": id, "name": id, "kind": "browser", "device": "iphone"},
    });
    let r = client
        .request(
            "POST",
            "/api/login",
            None,
            Some(body.to_string().as_bytes()),
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.text());
    r.json()["token"].as_str().unwrap().to_string()
}

/// `explicit` : la personne a touché « Autoriser » ; sinon le renvoi de l'app à son démarrage.
async fn post(client: &Client, token: &str, endpoint: &str, explicit: bool) -> common::Resp {
    let mut body = json!({
        "endpoint": endpoint, "keys": {"p256dh": UA_PUBLIC, "auth": AUTH}, "label": "iPhone"
    });
    if explicit {
        body["explicit"] = json!(true);
    }
    send(client, "POST", "/api/push/subscriptions", token, body).await
}

async fn subscriptions(client: &Client, token: &str) -> Vec<Value> {
    client.get("/api/push", token).await.json()["subscriptions"]
        .as_array()
        .unwrap()
        .clone()
}

/// Envoie un message à tous ; rend les adresses qui l'ont reçu, triées. Le Mac, toujours abonné, dit
/// que le tour a commencé (un seul fil, un faux service immédiat).
fn reached(rig: &in_process::Rig, fake: &FakeService) -> Vec<String> {
    let before = fake.sent.lock().unwrap().len();
    rig.hub.apply(&Event::Notification {
        title: "Porte".into(),
        message: "Ouverte".into(),
        at: 0.0,
        passage: None,
    });
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut settled = false;
    loop {
        let mut got: Vec<String> = fake.sent.lock().unwrap()[before..]
            .iter()
            .map(|r| r.endpoint.clone())
            .collect();
        if got.iter().any(|e| e == MAC) {
            if settled {
                got.sort();
                return got;
            }
            settled = true;
            std::thread::sleep(Duration::from_millis(400));
            continue;
        }
        assert!(Instant::now() < deadline, "rien n'est parti");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_subscription_ends_with_its_connection_and_comes_back_with_its_choices() {
    let rig = rig("push-lien");
    let fake = Arc::new(FakeService::default());
    rig.hub.push().set_transport(fake.clone());
    let client = Client::new(rig.server.addr, &rig.fingerprint);
    let rt = common::runtime();
    let (phone, mac) = rt.block_on(async {
        let phone = login_from(&client, PASSWORD, "iphone-a-001").await;
        let mac = login_from(&client, PASSWORD, "mac-demo-0001").await;
        let sub = post(&client, &phone, PHONE, true).await;
        assert_eq!(sub.status, 200, "{}", sub.text());
        let id = sub.json()["id"].as_str().unwrap().to_string();
        let r = send(
            &client,
            "PUT",
            &format!("/api/push/subscriptions/{id}"),
            &phone,
            json!({"label": "Mon téléphone", "categories": {"battery": false}}),
        )
        .await;
        assert_eq!(r.status, 200);
        assert_eq!(post(&client, &mac, MAC, true).await.status, 200);
        (phone, mac)
    });
    assert_eq!(reached(&rig, &fake), [MAC, PHONE]);

    // Coupé depuis le Mac.
    rt.block_on(async {
        let r = client
            .request(
                "DELETE",
                "/api/me/installations/iphone-a-001",
                Some(&mac),
                None,
            )
            .await;
        assert_eq!(r.status, 204);
        assert_eq!(subscriptions(&client, &mac).await.len(), 1);
        assert_eq!(client.get("/api/push", &phone).await.status, 401);
    });
    assert_eq!(reached(&rig, &fake), [MAC]);

    // Le même téléphone se reconnecte : l'app renvoie son abonnement, qui retrouve ses choix.
    let phone = rt.block_on(async {
        let phone = login_from(&client, PASSWORD, "iphone-a-001").await;
        let back = post(&client, &phone, PHONE, false).await;
        assert_eq!(back.status, 200, "{}", back.text());
        assert_eq!(back.json()["categories"]["battery"], false);
        assert_eq!(back.json()["label"], "Mon téléphone");
        phone
    });
    assert_eq!(reached(&rig, &fake).len(), 2);

    // Déconnexion.
    rt.block_on(async {
        let r = client
            .request("POST", "/api/logout", Some(&phone), None)
            .await;
        assert_eq!(r.status, 204);
        assert_eq!(subscriptions(&client, &mac).await.len(), 1);
    });
    assert_eq!(reached(&rig, &fake), [MAC]);
}

#[test]
fn a_new_password_stops_the_notifications_of_every_device() {
    let dir = common::temp_dir("push-mdp");
    let rig = in_process::start(in_process::Setup {
        data_dir: &dir,
        listen: "127.0.0.1:0",
        password: PASSWORD,
        camera_addr: "127.0.0.1:0",
        camera: Default::default(),
        client_write_timeout: Duration::from_secs(10),
    });
    let fake = Arc::new(FakeService::default());
    rig.hub.push().set_transport(fake.clone());
    let client = Client::new(rig.server.addr, &rig.fingerprint);
    let rt = common::runtime();
    rt.block_on(async {
        let phone = login_from(&client, PASSWORD, "iphone-a-001").await;
        assert_eq!(post(&client, &phone, PHONE, true).await.status, 200);
    });
    let new = "un-nouveau-mot-de-passe-jetable";
    let sdir = ostal_server::security::server_dir(&dir).unwrap();
    ostal_server::security::account::set_password(&sdir, in_process::USER, new).unwrap();
    rt.block_on(async {
        let mac = login_from(&client, new, "mac-demo-0001").await;
        assert_eq!(post(&client, &mac, MAC, true).await.status, 200);
    });
    // Avant même le ménage de chaque minute.
    assert_eq!(reached(&rig, &fake), [MAC]);
    rig.hub.push().sweep_links();
    assert_eq!(rig.hub.push().status().subscriptions.len(), 1);
}

#[test]
fn a_removed_device_does_not_subscribe_itself_again() {
    let rig = rig("push-retire");
    let fake = Arc::new(FakeService::default());
    rig.hub.push().set_transport(fake.clone());
    let client = Client::new(rig.server.addr, &rig.fingerprint);
    common::runtime().block_on(async {
        let phone = login_from(&client, PASSWORD, "iphone-a-001").await;
        let mac = login_from(&client, PASSWORD, "mac-demo-0001").await;
        let id = post(&client, &phone, PHONE, true).await.json()["id"]
            .as_str()
            .unwrap()
            .to_string();
        let path = format!("/api/push/subscriptions/{id}");
        send(
            &client,
            "PUT",
            &path,
            &phone,
            json!({"categories": {"detections": false}}),
        )
        .await;
        // « Retirer l'accès », depuis le Mac.
        assert_eq!(
            client
                .request("DELETE", &path, Some(&mac), None)
                .await
                .status,
            202
        );
        // L'app se rouvre sur le téléphone : même adresse, adresse renouvelée, puis après une
        // reconnexion.
        for endpoint in [PHONE, PHONE_RENEWED] {
            let r = post(&client, &phone, endpoint, false).await;
            assert_eq!((r.status, r.code().as_str()), (403, "forbidden"));
            assert!(r.text().contains("Autoriser"), "{}", r.text());
        }
        let phone = login_from(&client, PASSWORD, "iphone-a-001").await;
        assert_eq!(post(&client, &phone, PHONE, false).await.status, 403);
        assert!(subscriptions(&client, &phone).await.is_empty());
        // Un autre appareil n'est pas concerné.
        assert_eq!(post(&client, &mac, MAC, false).await.status, 200);
        // « Autoriser » le remet, sans tout recocher ; les renvois suivants passent.
        let again = post(&client, &phone, PHONE_RENEWED, true).await;
        assert_eq!(again.status, 200, "{}", again.text());
        assert_eq!(again.json()["categories"]["detections"], false);
        assert_eq!(
            post(&client, &phone, PHONE_RENEWED, false).await.status,
            200
        );
    });
}

fn start(dir: &std::path::Path) -> in_process::Rig {
    in_process::start(in_process::Setup {
        data_dir: dir,
        listen: "127.0.0.1:0",
        password: PASSWORD,
        camera_addr: "127.0.0.1:0",
        camera: Default::default(),
        client_write_timeout: Duration::from_secs(10),
    })
}

/// Un serveur dont le `push.json` date d'avant le lien : un téléphone et une tablette abonnés.
fn rig_from_before(tag: &str) -> (std::path::PathBuf, in_process::Rig) {
    let dir = common::temp_dir(tag);
    // La clé du serveur existe déjà (sinon les abonnements sont oubliés).
    drop(ostal_server::push::Push::new(&dir, false));
    let old = |id: &str, endpoint: &str, label: &str| {
        json!({
            "id": id, "endpoint": endpoint, "p256dh": UA_PUBLIC, "auth": AUTH,
            "label": label, "created_at": 1_700_000_000.0,
        })
    };
    let file = json!({
        "enabled": true, "battery_alerted": [], "battery_percent": [],
        "subscriptions": [
            old("0123456789abcdef", PHONE, "iPhone"),
            old("fedcba9876543210", TABLET, "iPad"),
        ],
    });
    std::fs::write(dir.join("serveur/push.json"), file.to_string()).unwrap();
    let rig = start(&dir);
    (dir, rig)
}

async fn cut(client: &Client, token: &str, id: &str) -> u16 {
    let path = format!("/api/me/installations/{id}");
    client
        .request("DELETE", &path, Some(token), None)
        .await
        .status
}

/// Un `push.json` d'avant le lien : les appareils reçoivent toujours, et se rattachent en rouvrant
/// l'app. Des comptes illisibles n'effacent rien ; un nouveau mot de passe arrête tout.
#[test]
fn a_subscription_from_before_the_link_keeps_working_until_the_app_links_it() {
    let (dir, rig) = rig_from_before("push-ancien");
    let fake = Arc::new(FakeService::default());
    rig.hub.push().set_transport(fake.clone());
    let client = Client::new(rig.server.addr, &rig.fingerprint);
    let rt = common::runtime();
    rt.block_on(async {
        let phone = login_from(&client, PASSWORD, "iphone-a-001").await;
        let mac = login_from(&client, PASSWORD, "mac-demo-0001").await;
        assert_eq!(post(&client, &mac, MAC, true).await.status, 200);
        let r = post(&client, &phone, PHONE, false).await.json();
        assert_eq!(r["id"], "0123456789abcdef", "le même abonnement");
        assert!(r["unlinked"].is_null());
        let unlinked: Vec<Value> = subscriptions(&client, &mac)
            .await
            .into_iter()
            .filter(|s| s["unlinked"] == true)
            .collect();
        assert_eq!(unlinked.len(), 1);
        assert_eq!(unlinked[0]["label"], "iPad");
    });
    rig.hub.push().sweep_links();
    assert_eq!(reached(&rig, &fake), [MAC, TABLET, PHONE]);
    // Des comptes illisibles n'effacent aucun abonnement, lié ou non.
    let accounts = dir.join("serveur/comptes.json");
    let good = std::fs::read(&accounts).unwrap();
    std::fs::write(&accounts, b"{").unwrap();
    rig.hub.push().sweep_links();
    std::fs::write(&accounts, good).unwrap();
    assert_eq!(rig.hub.push().status().subscriptions.len(), 3);
    // Jamais rattachée : le nouveau mot de passe arrête aussi la tablette.
    let new = "un-nouveau-mot-de-passe-jetable";
    let sdir = dir.join("serveur");
    ostal_server::security::account::set_password(&sdir, in_process::USER, new).unwrap();
    rt.block_on(async {
        let mac = login_from(&client, new, "mac-demo-0001").await;
        assert_eq!(post(&client, &mac, MAC, false).await.status, 200);
    });
    assert_eq!(reached(&rig, &fake), [MAC]);
}

/// Un téléphone perdu dont l'abonnement n'est pas encore rattaché : le couper l'arrête quand même.
/// Rien ne dit lequel est le sien : tous ceux de la personne sans lien partent, sans refus retenu.
#[test]
fn cutting_a_phone_also_stops_the_subscriptions_nobody_linked_yet() {
    let (_dir, rig) = rig_from_before("push-ancien-coupe");
    let fake = Arc::new(FakeService::default());
    rig.hub.push().set_transport(fake.clone());
    let client = Client::new(rig.server.addr, &rig.fingerprint);
    let rt = common::runtime();
    let mac = rt.block_on(async {
        login_from(&client, PASSWORD, "iphone-a-001").await;
        let mac = login_from(&client, PASSWORD, "mac-demo-0001").await;
        assert_eq!(post(&client, &mac, MAC, true).await.status, 200);
        mac
    });
    assert_eq!(reached(&rig, &fake).len(), 3);
    rt.block_on(async {
        assert_eq!(cut(&client, &mac, "iphone-a-001").await, 204);
    });
    assert_eq!(reached(&rig, &fake), [MAC]);
    // La tablette, elle, revient à sa prochaine ouverture, sans toucher « Autoriser ».
    rt.block_on(async {
        let tablet = login_from(&client, PASSWORD, "ipad-demo-001").await;
        let back = post(&client, &tablet, TABLET, false).await;
        assert_eq!(back.status, 200, "{}", back.text());
        assert_eq!(back.json()["label"], "iPad");
    });
    assert_eq!(reached(&rig, &fake), [MAC, TABLET]);
}

/// Une session expirée n'est pas une coupure : les alertes continuent, l'appareil reste dans la liste,
/// se retire, et se rattache quand la personne se reconnecte.
#[test]
fn an_expired_session_does_not_stop_the_notifications() {
    let dir = common::temp_dir("push-expire");
    let rt = common::runtime();
    let phone = {
        let rig = start(&dir);
        let client = Client::new(rig.server.addr, &rig.fingerprint);
        rt.block_on(async {
            let phone = login_from(&client, PASSWORD, "iphone-a-001").await;
            assert_eq!(post(&client, &phone, PHONE, true).await.status, 200);
            let tablet = login_from(&client, PASSWORD, "ipad-demo-001").await;
            assert_eq!(post(&client, &tablet, TABLET, true).await.status, 200);
            phone
        })
    };
    // 30 jours sans ouvrir l'app : la session du téléphone et celle de la tablette sont finies.
    let file = dir.join("serveur/sessions.json");
    let mut saved: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    for s in saved["sessions"].as_array_mut().unwrap() {
        s["expires"] = json!(1_700_000_000.0);
    }
    std::fs::write(&file, saved.to_string()).unwrap();

    let rig = start(&dir);
    let fake = Arc::new(FakeService::default());
    rig.hub.push().set_transport(fake.clone());
    let client = Client::new(rig.server.addr, &rig.fingerprint);
    let mac = rt.block_on(async {
        assert_eq!(client.get("/api/state", &phone).await.status, 401);
        let mac = login_from(&client, PASSWORD, "mac-demo-0001").await;
        assert_eq!(post(&client, &mac, MAC, true).await.status, 200);
        mac
    });
    rig.hub.push().sweep_links();
    assert_eq!(reached(&rig, &fake), [MAC, TABLET, PHONE]);
    // Toujours visible, et retirable.
    rt.block_on(async {
        let list = subscriptions(&client, &mac).await;
        assert_eq!(list.len(), 3);
        let id = rig.hub.push().status().subscriptions[1].id.clone();
        let path = format!("/api/push/subscriptions/{id}");
        let r = client.request("DELETE", &path, Some(&mac), None).await;
        assert_eq!(r.status, 202);
    });
    assert_eq!(reached(&rig, &fake), [MAC, PHONE]);
    // La personne se reconnecte sur le téléphone, puis le coupe : cette fois tout s'arrête.
    rt.block_on(async {
        let phone = login_from(&client, PASSWORD, "iphone-b-002").await;
        assert_eq!(post(&client, &phone, PHONE, false).await.status, 200);
        assert_eq!(subscriptions(&client, &mac).await.len(), 2);
        assert_eq!(cut(&client, &mac, "iphone-b-002").await, 204);
    });
    assert_eq!(reached(&rig, &fake), [MAC]);
}

/// Une autre personne ouvre l'app dans le même navigateur : l'abonnement (même adresse) devient le sien,
/// avec les choix par défaut, que la première se soit déconnectée ou non. Ce qui est pour la première
/// n'arrive plus ici, et elle ne peut rien retirer à la seconde.
#[test]
fn another_person_in_the_same_browser_takes_the_subscription_over() {
    for logout in [false, true] {
        let dir = common::temp_dir("push-reprise");
        std::fs::create_dir_all(&dir).unwrap();
        let server_dir = ostal_server::security::server_dir(&dir).unwrap();
        let add = |user, password| {
            ostal_server::security::account::add(&server_dir, user, None, password).unwrap()
        };
        add(in_process::USER, PASSWORD);
        let sam_id = add("sam", SAM_PASSWORD).id;
        let rig = start(&dir);
        let fake = Arc::new(FakeService::default());
        let push = rig.hub.push().clone();
        push.set_transport(fake.clone());
        let client = Client::new(rig.server.addr, &rig.fingerprint);
        let rt = common::runtime();
        let mac = rt.block_on(async {
            let mac = login_from(&client, PASSWORD, "mac-demo-0001").await;
            assert_eq!(post(&client, &mac, MAC, true).await.status, 200);
            let first = login_from(&client, PASSWORD, "navigateur-01").await;
            let sub = post(&client, &first, PHONE, true).await.json();
            let path = format!("/api/push/subscriptions/{}", sub["id"].as_str().unwrap());
            let choices = json!({"categories": {"rules": false, "battery": false}});
            let r = send(&client, "PUT", &path, &first, choices).await;
            assert_eq!(r.status, 200, "{}", r.text());
            if logout {
                let r = client.request("POST", "/api/logout", Some(&first), None);
                assert_eq!(r.await.status, 204);
            }
            mac
        });
        assert_eq!(reached(&rig, &fake), [MAC], "règles décochées");

        let sam = rt.block_on(async {
            let sam = login_user(&client, "sam", SAM_PASSWORD, "navigateur-01").await;
            // Le renvoi de l'app à son démarrage, sans geste.
            let r = post(&client, &sam, PHONE, false).await;
            assert_eq!(r.status, 200, "{}", r.text());
            let sub = r.json();
            assert_eq!(sub["categories"]["rules"], true, "{sub}");
            assert_eq!(sub["categories"]["battery"], true, "{sub}");
            assert_eq!(subscriptions(&client, &sam).await.len(), 1);
            let left = subscriptions(&client, &mac).await;
            assert_eq!(left.len(), 1, "la première ne le voit plus");
            sam
        });
        assert_eq!(reached(&rig, &fake), [MAC, PHONE], "un seul message");

        // Un message personnel va aux appareils de sa personne, et à eux seuls.
        let personal = |user: &str| {
            let before = fake.sent.lock().unwrap().len();
            let ask = ostal_server::push::content::test_message();
            push.notify_user(user, ostal_server::push::Category::Rules, ask);
            fake.wait_for(before + 1);
            std::thread::sleep(Duration::from_millis(300));
            let sent = fake.sent.lock().unwrap();
            let to: Vec<String> = sent[before..].iter().map(|r| r.endpoint.clone()).collect();
            to
        };
        assert_eq!(personal(&rig.user_id), [MAC]);
        assert_eq!(personal(&sam_id), [PHONE]);

        // La connexion de Sam a remplacé celle de la première : elle ne peut plus la couper.
        rt.block_on(async {
            assert_eq!(cut(&client, &mac, "navigateur-01").await, 404);
            assert_eq!(client.get("/api/push", &sam).await.status, 200);
        });
        assert_eq!(reached(&rig, &fake), [MAC, PHONE]);
    }
}

/// Disque plein : la coupure le dit, l'appareil ne reçoit plus rien, et recommencer l'oublie pour de bon.
#[test]
fn a_cut_that_cannot_be_written_still_silences_the_phone() {
    use std::os::unix::fs::PermissionsExt;
    let dir = common::temp_dir("push-plein");
    let rig = start(&dir);
    let fake = Arc::new(FakeService::default());
    rig.hub.push().set_transport(fake.clone());
    let client = Client::new(rig.server.addr, &rig.fingerprint);
    let rt = common::runtime();
    let mac = rt.block_on(async {
        let phone = login_from(&client, PASSWORD, "iphone-a-001").await;
        assert_eq!(post(&client, &phone, PHONE, true).await.status, 200);
        let mac = login_from(&client, PASSWORD, "mac-demo-0001").await;
        assert_eq!(post(&client, &mac, MAC, true).await.status, 200);
        mac
    });
    let sdir = dir.join("serveur");
    let mode = |m| std::fs::set_permissions(&sdir, std::fs::Permissions::from_mode(m)).unwrap();
    mode(0o500);
    let refused = rt.block_on(cut(&client, &mac, "iphone-a-001"));
    let during = reached(&rig, &fake);
    mode(0o700);
    assert_eq!(refused, 500);
    assert_eq!(during, [MAC]);
    assert_eq!(rt.block_on(cut(&client, &mac, "iphone-a-001")), 204);
    let saved = std::fs::read_to_string(sdir.join("push.json")).unwrap();
    assert!(!saved.contains(PHONE), "effacé du disque");
}
