use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use protocol::wire::{
    DetectedClass, DetectionEventView, PushCategories, PushKeys, PushPayload, PushSubscribeRequest,
    PushUpdateRequest,
};

use super::content::{self, Sanitizer};
use super::crypto::{self, b64url, b64url_decode, VapidKey};
use super::transport::{self, PushReply, PushRequest, SendError, Transport};
use super::*;
use crate::events::{Event, MeasureKind, NodeStatus};

// ---------------------------------------------------------------------------
// RFC 8291, annexe A
// ---------------------------------------------------------------------------

const PLAINTEXT: &str = "When I grow up, I want to be a watermelon";
const AS_PRIVATE: &str = "yfWPiYE-n46HLnH0KqZOF1fJJU3MYrct3AELtAQ-oRw";
const AS_PUBLIC: &str =
    "BP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27mlmlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A8";
pub(crate) const UA_PRIVATE: &str = "q1dXpw3UpT5VOmu_cf_v6ih07Aems3njxI-JWgLcM94";
const UA_PUBLIC: &str =
    "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4";
pub(crate) const AUTH: &str = "BTBZMqHH6r4Tts7J_aSIgg";
const SALT: &str = "DGv6ra1nlYgDCS1FRnbzlw";
const ECDH_SECRET: &str = "kyrL1jIIOHEzg3sM2ZWRHDRB62YACZhhSlknJ672kSs";
const IKM: &str = "S4lYMb_L0FxCeq0WhDx813KgSYqU26kOyzWUdsXYyrg";
const CEK: &str = "oIhVW04MRdy2XN9CiKLxTg";
const NONCE: &str = "4h_95klXJ5E_qnoN";
const BODY: &str = "DGv6ra1nlYgDCS1FRnbzlwAAEABBBP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27mlmlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A_yl95bQpu6cVPTpK4Mqgkf1CXztLVBSt2Ks3oZwbuwXPXLWyouBWLVWGNWQexSgSxsj_Qulcy4a-fN";

pub(crate) fn d(text: &str) -> Vec<u8> {
    b64url_decode(text).expect("base64url")
}

fn public_of(private: &str) -> Vec<u8> {
    let secret = p256::SecretKey::from_slice(&d(private)).unwrap();
    use p256::elliptic_curve::sec1::ToEncodedPoint;
    secret
        .public_key()
        .to_encoded_point(false)
        .as_bytes()
        .to_vec()
}

fn ecdh(private: &str, public: &[u8]) -> Vec<u8> {
    let secret = p256::SecretKey::from_slice(&d(private)).unwrap();
    let peer = p256::PublicKey::from_sec1_bytes(public).unwrap();
    p256::ecdh::diffie_hellman(secret.to_nonzero_scalar(), peer.as_affine())
        .raw_secret_bytes()
        .to_vec()
}

/// Déchiffre un corps `aes128gcm` avec la clé privée de l'appareil (ce que fait le navigateur).
pub(crate) fn decrypt(ua_private: &str, auth: &[u8], body: &[u8]) -> Result<Vec<u8>, &'static str> {
    let salt = &body[..16];
    let rs = u32::from_be_bytes(body[16..20].try_into().unwrap());
    assert_eq!(rs, 4096);
    let idlen = body[20] as usize;
    assert_eq!(idlen, 65);
    let as_public = &body[21..21 + idlen];
    let ua_public = public_of(ua_private);
    let secret = ecdh(ua_private, as_public);
    let keys = crypto::derive(&secret, auth, &ua_public, as_public, salt);
    let key = ring::aead::LessSafeKey::new(
        ring::aead::UnboundKey::new(&ring::aead::AES_128_GCM, &keys.cek).unwrap(),
    );
    let nonce = ring::aead::Nonce::try_assume_unique_for_key(&keys.nonce).unwrap();
    let mut record = body[21 + idlen..].to_vec();
    let plain = key
        .open_in_place(nonce, ring::aead::Aad::empty(), &mut record)
        .map_err(|_| "étiquette GCM refusée")?;
    let end = plain.iter().rposition(|b| *b != 0).ok_or("vide")?;
    if plain[end] != 0x02 {
        return Err("délimiteur absent");
    }
    Ok(plain[..end].to_vec())
}

#[test]
fn rfc8291_keys_match_their_private_keys() {
    assert_eq!(public_of(AS_PRIVATE), d(AS_PUBLIC));
    assert_eq!(public_of(UA_PRIVATE), d(UA_PUBLIC));
    assert_eq!(ecdh(AS_PRIVATE, &d(UA_PUBLIC)), d(ECDH_SECRET));
    assert_eq!(ecdh(UA_PRIVATE, &d(AS_PUBLIC)), d(ECDH_SECRET));
}

#[test]
fn rfc8291_intermediate_values() {
    let keys = crypto::derive(
        &d(ECDH_SECRET),
        &d(AUTH),
        &d(UA_PUBLIC),
        &d(AS_PUBLIC),
        &d(SALT),
    );
    assert_eq!(b64url(&keys.ikm), IKM);
    assert_eq!(b64url(&keys.cek), CEK);
    assert_eq!(b64url(&keys.nonce), NONCE);
}

#[test]
fn rfc8291_appendix_a_body_is_exact() {
    let salt: [u8; 16] = d(SALT).try_into().unwrap();
    let body = crypto::encrypt_with(
        &d(ECDH_SECRET),
        &d(AS_PUBLIC),
        &d(UA_PUBLIC),
        &d(AUTH),
        &salt,
        PLAINTEXT.as_bytes(),
    )
    .unwrap();
    assert_eq!(b64url(&body), BODY);
    // Et le navigateur le relit.
    assert_eq!(
        decrypt(UA_PRIVATE, &d(AUTH), &d(BODY)).unwrap(),
        PLAINTEXT.as_bytes()
    );
}

#[test]
fn a_real_message_is_readable_only_with_the_right_secret() {
    let body = crypto::encrypt(&d(UA_PUBLIC), &d(AUTH), b"{\"title\":\"x\"}").unwrap();
    assert_eq!(
        decrypt(UA_PRIVATE, &d(AUTH), &body).unwrap(),
        b"{\"title\":\"x\"}"
    );
    assert!(decrypt(UA_PRIVATE, &[7u8; 16], &body).is_err());
    // Une clé éphémère et un sel neufs à chaque message.
    let again = crypto::encrypt(&d(UA_PUBLIC), &d(AUTH), b"{\"title\":\"x\"}").unwrap();
    assert_ne!(body[..86], again[..86]);
    // Clés invalides : refusées.
    assert!(crypto::encrypt(&[4u8; 65], &d(AUTH), b"x").is_err());
    assert!(crypto::encrypt(&d(UA_PUBLIC), &[0u8; 8], b"x").is_err());
    assert!(crypto::encrypt(&d(UA_PUBLIC), &d(AUTH), &vec![b'a'; 5000]).is_err());
}

// ---------------------------------------------------------------------------
// VAPID
// ---------------------------------------------------------------------------

#[test]
fn the_vapid_jwt_is_an_es256_token_signed_by_the_server_key() {
    let key = VapidKey::generate().unwrap();
    let jwt = key
        .jwt("https://web.push.apple.com", 1_800_000_000)
        .unwrap();
    let parts: Vec<&str> = jwt.split('.').collect();
    assert_eq!(parts.len(), 3);
    let header: serde_json::Value = serde_json::from_slice(&d(parts[0])).unwrap();
    assert_eq!(header["alg"], "ES256");
    assert_eq!(header["typ"], "JWT");
    let claims: serde_json::Value = serde_json::from_slice(&d(parts[1])).unwrap();
    assert_eq!(claims["aud"], "https://web.push.apple.com");
    assert_eq!(claims["exp"], 1_800_000_000u64);
    let sub = claims["sub"].as_str().unwrap();
    assert!(sub.starts_with("https://") || sub.starts_with("mailto:"));
    let signature = d(parts[2]);
    assert_eq!(signature.len(), 64, "r ‖ s, 32 octets chacun");
    let public = ring::signature::UnparsedPublicKey::new(
        &ring::signature::ECDSA_P256_SHA256_FIXED,
        key.public_key(),
    );
    let input = format!("{}.{}", parts[0], parts[1]);
    public.verify(input.as_bytes(), &signature).unwrap();
    assert!(public.verify(b"autre chose", &signature).is_err());
    // L'en-tête complet.
    let auth = key
        .authorization("https://web.push.apple.com", 1_000)
        .unwrap();
    assert!(auth.starts_with("vapid t="));
    assert!(auth.ends_with(&format!(", k={}", key.public_key_b64())));
    assert_eq!(key.public_key().len(), 65);
    // Relue depuis son PKCS#8 : la même clé.
    let again = VapidKey::from_pkcs8(key.pkcs8()).unwrap();
    assert_eq!(again.public_key(), key.public_key());
}

// ---------------------------------------------------------------------------
// Liste des services
// ---------------------------------------------------------------------------

#[test]
fn only_known_push_services_over_https_are_accepted() {
    for (url, service) in [
        ("https://web.push.apple.com/QGuQyavXutnMH...", "Apple"),
        ("https://api.push.apple.com/3/device/x", "Apple"),
        ("https://fcm.googleapis.com/fcm/send/abc:def", "Google"),
        (
            "https://updates.push.services.mozilla.com/wpush/v2/gAAA",
            "Mozilla",
        ),
        (
            "https://wns2-par02p.notify.windows.com/w/?token=AQE",
            "Microsoft",
        ),
        ("https://WEB.PUSH.APPLE.COM/x", "Apple"),
    ] {
        assert_eq!(transport::service_of(url), Some(service), "{url}");
    }
    for url in [
        "http://web.push.apple.com/x",
        "https://web.push.apple.com:8443/x",
        "https://user:pw@web.push.apple.com/x",
        "https://push.apple.com/x",
        "https://evilpush.apple.com/x",
        "https://web.push.apple.com.evil.example/x",
        "https://notify.windows.com/x",
        "https://127.0.0.1/x",
        "https://[::1]/x",
        "https://192.168.1.1/x",
        "https://localhost/x",
        "rtsp://web.push.apple.com/x",
        "https://web.push.apple.com/a\"b",
        "https://web.push.apple.com/a b",
        "https://web.push.apple.com/a\\b",
        "https://web.push.apple.com/x#frag",
        "",
    ] {
        assert_eq!(transport::service_of(url), None, "{url}");
    }
    assert_eq!(
        transport::origin_of("https://web.push.apple.com/abc").as_deref(),
        Some("https://web.push.apple.com")
    );
}

#[test]
fn the_curl_config_carries_the_address_and_headers_never_the_arguments() {
    let request = PushRequest {
        endpoint: "https://web.push.apple.com/abc".into(),
        authorization: "vapid t=a.b.c, k=xyz".into(),
        ttl_s: 3600,
        urgency: "high",
        body: vec![1, 2, 3],
    };
    let config = transport::curl_config(&request).unwrap();
    assert!(config.contains("url = \"https://web.push.apple.com/abc\""));
    assert!(config.contains("header = \"Authorization: vapid t=a.b.c, k=xyz\""));
    assert!(config.contains("header = \"TTL: 3600\""));
    assert!(config.contains("header = \"Urgency: high\""));
    assert!(config.contains("Content-Encoding: aes128gcm"));
    let args = transport::curl_args(
        std::path::Path::new("/tmp/corps.bin"),
        Duration::from_secs(15),
    );
    let joined = args.join(" ");
    assert!(!joined.contains("apple"), "l'adresse n'est pas un argument");
    assert!(!joined.contains("vapid"));
    assert!(joined.contains("--proto =https"));
    assert!(joined.contains("--noproxy *"));
    assert!(joined.ends_with("@/tmp/corps.bin -K -"));
}

// ---------------------------------------------------------------------------
// Faux service de push
// ---------------------------------------------------------------------------

#[derive(Default)]
struct Fake {
    sent: Mutex<Vec<PushRequest>>,
    replies: Mutex<VecDeque<Result<u16, bool>>>,
}

impl Fake {
    fn reply(&self, replies: &[Result<u16, bool>]) {
        self.replies.lock().unwrap().extend(replies.iter().copied());
    }
    fn count(&self) -> usize {
        self.sent.lock().unwrap().len()
    }
    /// Les messages reçus par cet appareil (adresse d'abonnement), déchiffrés.
    fn to(&self, endpoint: &str) -> Vec<PushPayload> {
        self.sent
            .lock()
            .unwrap()
            .iter()
            .filter(|r| r.endpoint == endpoint)
            .map(|r| {
                serde_json::from_slice(&decrypt(UA_PRIVATE, &d(AUTH), &r.body).unwrap()).unwrap()
            })
            .collect()
    }
    /// Le dernier message, déchiffré avec la clé de l'appareil du vecteur de test.
    fn last(&self) -> PushPayload {
        let sent = self.sent.lock().unwrap();
        let body = &sent.last().expect("un envoi").body;
        serde_json::from_slice(&decrypt(UA_PRIVATE, &d(AUTH), body).unwrap()).unwrap()
    }
}

impl Transport for Fake {
    fn post(&self, request: &PushRequest) -> Result<PushReply, SendError> {
        self.sent.lock().unwrap().push(request.clone());
        match self.replies.lock().unwrap().pop_front().unwrap_or(Ok(201)) {
            Ok(status) => Ok(PushReply {
                status,
                retry_after: None,
            }),
            Err(retryable) => Err(SendError {
                retryable,
                why: "réseau".into(),
            }),
        }
    }
}

fn temp(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "mh-push-test-{tag}-{}-{:x}",
        std::process::id(),
        rand::random::<u32>()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn rig(tag: &str) -> (Arc<Push>, Arc<Fake>, PathBuf) {
    let dir = temp(tag);
    let push = Arc::new(Push::new(&dir, false));
    let fake = Arc::new(Fake::default());
    push.set_transport(fake.clone());
    push.set_retry_default(Duration::from_millis(1));
    push.manual();
    (push, fake, dir)
}

fn request(endpoint: &str) -> PushSubscribeRequest {
    PushSubscribeRequest {
        endpoint: endpoint.into(),
        keys: PushKeys {
            p256dh: UA_PUBLIC.into(),
            auth: AUTH.into(),
        },
        label: "iPhone\nde test".into(),
        categories: None,
        explicit: false,
    }
}

const APPLE: &str = "https://web.push.apple.com/QGuQyavXutnMH";

fn rule_message() -> PushPayload {
    content::payload(&|s| s.to_string(), "Porte", "Ouverte", "/app/".into(), None)
}

#[test]
fn subscriptions_are_stored_0600_listed_updated_and_revoked() {
    let (push, _fake, dir) = rig("store");
    let v = push
        .subscribe(request(APPLE), "Mozilla/5.0 (iPhone)")
        .unwrap();
    assert_eq!(v.label, "iPhone de test");
    assert_eq!(v.service, "Apple");
    assert!(protocol::wire::is_push_id(&v.id));
    assert_eq!(v.categories, PushCategories::default());
    // Même adresse : même abonnement.
    let again = push.subscribe(request(APPLE), "Mozilla/5.0").unwrap();
    assert_eq!(again.id, v.id);
    assert_eq!(push.status().subscriptions.len(), 1);
    assert!(push.status().enabled, "activé par défaut");
    // Le fichier et la clé VAPID : 0600, et l'adresse n'apparaît jamais dans la vue.
    use std::os::unix::fs::PermissionsExt;
    for name in [store::FILE, store::VAPID_FILE] {
        let path = dir.join(crate::persistence::SERVER_DIR).join(name);
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "{name}");
    }
    let json = serde_json::to_string(&push.status()).unwrap();
    assert!(!json.contains("QGuQyavXutnMH"));
    assert!(!json.contains(AUTH));
    // Rechargé depuis le disque : la même clé, le même abonnement.
    let key = push.public_key();
    let reloaded = Push::new(&dir, false);
    assert_eq!(reloaded.public_key(), key);
    assert_eq!(reloaded.status().subscriptions[0].id, v.id);
    // Choix et révocation.
    let updated = push
        .update(
            &v.id,
            PushUpdateRequest {
                categories: Some(PushCategories {
                    detections: false,
                    ..PushCategories::default()
                }),
                label: None,
            },
        )
        .unwrap();
    assert!(!updated.categories.detections);
    assert_eq!(push.remove(&v.id), Ok(()));
    assert_eq!(push.remove(&v.id), Err(PushError::NotFound));
    assert!(Push::new(&dir, false).status().subscriptions.is_empty());
}

const GOOGLE: &str = "https://fcm.googleapis.com/fcm/send/abc123";

#[test]
fn each_person_sees_and_changes_only_their_own_devices() {
    let (push, _fake, _dir) = rig("owners");
    let lea = push.subscribe_for("lea", request(APPLE), "").unwrap();
    let adam = push.subscribe_for("adam", request(GOOGLE), "").unwrap();
    assert_eq!(push.status_for("lea").subscriptions.len(), 1);
    assert_eq!(push.status_for("lea").subscriptions[0].id, lea.id);
    assert_eq!(push.status_for("adam").subscriptions[0].id, adam.id);
    assert!(push.status_for("sam").subscriptions.is_empty());
    // La fenêtre du serveur voit tout.
    assert_eq!(push.status().subscriptions.len(), 2);
    // Ni régler, ni essayer, ni révoquer l'appareil d'un autre : « inconnu ».
    let change = PushUpdateRequest {
        categories: Some(PushCategories {
            rules: false,
            ..PushCategories::default()
        }),
        label: None,
    };
    assert_eq!(
        push.update_for("adam", &lea.id, change.clone()),
        Err(PushError::NotFound)
    );
    assert_eq!(
        push.send_test_for("adam", &lea.id),
        Err(PushError::NotFound)
    );
    assert_eq!(push.remove_for("adam", &lea.id), Err(PushError::NotFound));
    assert!(push.update_for("lea", &lea.id, change).is_ok());
    assert_eq!(push.remove_for("adam", &adam.id), Ok(()));
    assert_eq!(push.status().subscriptions.len(), 1);
}

#[test]
fn a_phone_that_changes_account_belongs_to_the_new_person_with_default_choices() {
    let (push, _fake, _dir) = rig("owner-change");
    let first = push
        .subscribe_for(
            "lea",
            PushSubscribeRequest {
                categories: Some(PushCategories {
                    detections: false,
                    ..PushCategories::default()
                }),
                ..request(APPLE)
            },
            "",
        )
        .unwrap();
    assert!(!first.categories.detections);
    let again = push.subscribe_for("adam", request(APPLE), "").unwrap();
    assert_eq!(again.id, first.id, "même appareil");
    assert!(
        again.categories.detections,
        "les choix de Léa ne le suivent pas"
    );
    assert!(push.status_for("lea").subscriptions.is_empty());
    assert_eq!(push.status_for("adam").subscriptions.len(), 1);
}

#[test]
fn messages_go_to_every_active_person_with_their_own_categories() {
    let (push, fake, _dir) = rig("owner-send");
    let lea = push.subscribe_for("lea", request(APPLE), "").unwrap();
    push.subscribe_for("adam", request(GOOGLE), "").unwrap();
    push.update_for(
        "lea",
        &lea.id,
        PushUpdateRequest {
            categories: Some(PushCategories {
                rules: false,
                ..PushCategories::default()
            }),
            label: None,
        },
    )
    .unwrap();
    push.notify(Category::Rules, rule_message());
    push.run_pending();
    assert_eq!(fake.count(), 1, "Léa a décoché les règles, Adam non");
    push.notify(Category::Battery, rule_message());
    push.run_pending();
    assert_eq!(fake.count(), 3);
    // Une personne désactivée ne reçoit plus rien.
    push.set_link_filter(Arc::new(|user, _| {
        if user == "adam" {
            links::Link::Paused
        } else {
            links::Link::Alive
        }
    }));
    push.notify(Category::Battery, rule_message());
    push.run_pending();
    assert_eq!(fake.count(), 4);
}

/// Un appareil d'avant la mise à jour, jamais rouvert : prévenu une fois, puis arrêté à l'échéance.
#[test]
fn an_unlinked_device_is_told_to_open_the_app_once_before_it_stops() {
    let (push, _, dir) = rig("rappel");
    push.subscribe_for("lea", request(APPLE), "").unwrap();
    push.subscribe_from(
        "lea",
        links::Origin {
            connection_id: "tel-00001",
            epoch: 0,
        },
        request(GOOGLE),
        "",
    )
    .unwrap();
    let file = dir.join(crate::persistence::SERVER_DIR).join(store::FILE);
    let restart = |until: f64| {
        let mut saved: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        saved["unlinked_until"] = until.into();
        // Le temps passe aussi pour un message déjà parti.
        for s in saved["subscriptions"].as_array_mut().unwrap() {
            if s["reminded_at"].is_number() {
                s["reminded_at"] = (now_unix() - 6.0 * 86_400.0).into();
            }
        }
        std::fs::write(&file, saved.to_string()).unwrap();
        let push = Arc::new(Push::new(&dir, false));
        let fake = Arc::new(Fake::default());
        push.set_transport(fake.clone());
        push.manual();
        push.set_link_filter(Arc::new(|_, _| links::Link::Alive));
        (push, fake)
    };
    let (push, fake) = restart(now_unix() + 10.0 * 86_400.0);
    push.sweep_links();
    push.run_pending();
    assert_eq!(fake.count(), 0, "encore dix jours");
    // L'échéance passée, Internet coupé au moment du message (deux essais ratés) : pas prévenu, donc
    // toujours là, et le message repart une heure plus tard.
    let (push, fake) = restart(now_unix() - 1.0);
    fake.replies.lock().unwrap().extend([Ok(500), Ok(500)]);
    push.sweep_links();
    push.run_pending();
    push.sweep_links();
    push.run_pending();
    assert_eq!(
        fake.count(),
        2,
        "un message, deux essais, pas un par minute"
    );
    push.sweep_links_at(now_unix() + 30.0 * 86_400.0);
    assert_eq!(push.status().subscriptions.len(), 2, "jamais prévenu");
    push.run_pending();
    assert_eq!(fake.count(), 3, "nouvel essai");
    push.sweep_links();
    push.run_pending();
    assert_eq!((fake.count(), push.status().subscriptions.len()), (3, 2));
    // Ailleurs, le cas ordinaire : à quatre jours de la fin.
    let mut saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    for s in saved["subscriptions"].as_array_mut().unwrap() {
        s.as_object_mut().unwrap().remove("reminded_at");
    }
    std::fs::write(&file, saved.to_string()).unwrap();
    let (push, fake) = restart(now_unix() + 4.0 * 86_400.0);
    push.sweep_links();
    push.sweep_links();
    push.run_pending();
    push.sweep_links();
    push.run_pending();
    assert_eq!(
        fake.count(),
        1,
        "une fois, et seulement l'appareil non rattaché"
    );
    let told = &fake.to(APPLE)[0];
    assert_eq!(
        told.body,
        "Ouvrez Ostal pour continuer à recevoir les alertes."
    );
    // Un redémarrage ne le renvoie pas ; l'échéance passée, seul l'appareil rattaché reste.
    let (push, fake) = restart(now_unix() - 1.0);
    push.sweep_links();
    push.run_pending();
    assert_eq!(fake.count(), 0);
    let left = push.status().subscriptions;
    assert_eq!(left.len(), 1);
    assert!(!left[0].unlinked);
}

#[test]
fn an_agent_request_goes_to_the_devices_of_its_owner_only_and_says_nothing_of_the_request() {
    let (push, fake, _dir) = rig("agent-request");
    let lea = push.subscribe_for("lea", request(APPLE), "").unwrap();
    push.subscribe_for("adam", request(GOOGLE), "").unwrap();
    // Un appareil abonné avant les comptes (sans propriétaire) n'est à personne : il ne reçoit rien.
    push.subscribe(
        request("https://updates.push.services.mozilla.com/wpush/v2/gAAA"),
        "",
    )
    .unwrap();
    let payload = content::agent_request(&|s| s.to_string(), "Claude Code sur le portable");
    push.notify_user("lea", Category::AgentRequests, payload.clone());
    push.run_pending();
    assert_eq!(fake.count(), 1, "seulement l'appareil de Léa");
    let sent = fake.last();
    // Le texte reste générique : ni mode, ni appareil, rien qui dise que la maison est vide.
    assert_eq!(sent.title, "Demande à valider");
    assert!(
        sent.body.contains("Claude Code sur le portable"),
        "{sent:?}"
    );
    for word in ["Vacances", "vacances", "mode", "volet", "prise"] {
        assert!(
            !sent.body.contains(word) && !sent.title.contains(word),
            "{word}"
        );
    }
    assert_eq!(sent.url, "/app/");
    // Une personne sans appareil : rien ne part, et rien ne reste en file.
    push.notify_user("personne", Category::AgentRequests, payload.clone());
    push.run_pending();
    assert_eq!(fake.count(), 1);
    // Léa décoche la catégorie : plus rien pour elle, Adam n'en reçoit pas pour autant.
    push.update_for(
        "lea",
        &lea.id,
        PushUpdateRequest {
            categories: Some(PushCategories {
                agent_requests: false,
                ..PushCategories::default()
            }),
            label: None,
        },
    )
    .unwrap();
    push.notify_user("lea", Category::AgentRequests, payload.clone());
    push.run_pending();
    assert_eq!(fake.count(), 1);
    // Notifications coupées : rien. Compte désactivé : rien non plus.
    push.set_enabled(false).unwrap();
    push.notify_user("adam", Category::AgentRequests, payload.clone());
    push.run_pending();
    assert_eq!(fake.count(), 1);
    push.set_enabled(true).unwrap();
    push.set_link_filter(Arc::new(|user, _| {
        if user == "adam" {
            links::Link::Paused
        } else {
            links::Link::Alive
        }
    }));
    push.notify_user("adam", Category::AgentRequests, payload);
    push.run_pending();
    assert_eq!(fake.count(), 1);
}

#[test]
fn the_agent_request_text_is_cleaned_and_short() {
    let long = "x".repeat(300);
    let p = content::agent_request(&|s| s.replace("secret", "•••"), &format!("secret {long}"));
    assert!(!p.body.contains("secret"));
    assert!(p.body.chars().count() <= content::BODY_MAX);
    let anonymous = content::agent_request(&|_| String::new(), "   ");
    assert!(anonymous.body.starts_with("Un agent d'IA"));
}

#[test]
fn old_subscriptions_go_to_the_first_user_once_and_nothing_else_changes() {
    let (push, _fake, dir) = rig("adopt");
    let v = push.subscribe(request(APPLE), "").unwrap();
    let server = dir.join(crate::persistence::SERVER_DIR);
    // Sans compte : rien à rattacher, l'abonnement reste libre.
    assert!(Push::new(&dir, false)
        .status_for("premier")
        .subscriptions
        .is_empty());
    // Un compte de la 2.0.0 : l'abonnement lui revient au démarrage, tel quel.
    std::fs::write(
        server.join("compte.json"),
        r#"{"version":1,"id":"premier","username":"hamdi","password_hash":"x","created":1.0}"#,
    )
    .unwrap();
    let before: serde_json::Value =
        serde_json::from_slice(&std::fs::read(server.join(store::FILE)).unwrap()).unwrap();
    assert!(before["subscriptions"][0].get("user_id").is_none());
    let reloaded = Push::new(&dir, false);
    let mine = reloaded.status_for("premier");
    assert_eq!(mine.subscriptions.len(), 1);
    assert_eq!(mine.subscriptions[0].id, v.id);
    assert_eq!(mine.subscriptions[0].categories, v.categories);
    let after: serde_json::Value =
        serde_json::from_slice(&std::fs::read(server.join(store::FILE)).unwrap()).unwrap();
    assert_eq!(after["subscriptions"][0]["user_id"], "premier");
    assert_eq!(
        after["subscriptions"][0]["endpoint"],
        before["subscriptions"][0]["endpoint"]
    );
    assert_eq!(
        after["subscriptions"][0]["auth"],
        before["subscriptions"][0]["auth"]
    );
    // Idempotent : une deuxième fois, rien n'est réécrit.
    assert_eq!(reloaded.adopt_unowned("autre"), Ok(0));
    assert_eq!(
        Push::new(&dir, false)
            .status_for("premier")
            .subscriptions
            .len(),
        1
    );
}

#[test]
fn bad_subscriptions_are_refused() {
    let (push, _fake, _dir) = rig("bad");
    assert!(matches!(
        push.subscribe(request("https://192.168.1.10/push"), ""),
        Err(PushError::Invalid(_))
    ));
    let mut r = request(APPLE);
    r.keys.p256dh = "AAAA".into();
    assert!(matches!(push.subscribe(r, ""), Err(PushError::Invalid(_))));
    let mut r = request(APPLE);
    r.keys.auth = b64url(&[1u8; 8]);
    assert!(matches!(push.subscribe(r, ""), Err(PushError::Invalid(_))));
    // Un point hors de la courbe.
    let mut r = request(APPLE);
    let mut bad = d(UA_PUBLIC);
    bad[64] ^= 1;
    r.keys.p256dh = b64url(&bad);
    assert!(matches!(push.subscribe(r, ""), Err(PushError::Invalid(_))));
    // Plafond du nombre d'abonnements.
    for i in 0..protocol::wire::PUSH_MAX_SUBSCRIPTIONS {
        push.subscribe(request(&format!("{APPLE}{i}")), "").unwrap();
    }
    assert_eq!(
        push.subscribe(request(&format!("{APPLE}x")), ""),
        Err(PushError::TooMany)
    );
}

#[test]
fn a_new_vapid_key_forgets_the_subscriptions() {
    let (push, _fake, dir) = rig("vapid");
    push.subscribe(request(APPLE), "").unwrap();
    std::fs::remove_file(
        dir.join(crate::persistence::SERVER_DIR)
            .join(store::VAPID_FILE),
    )
    .unwrap();
    let reloaded = Push::new(&dir, false);
    assert_ne!(reloaded.public_key(), push.public_key());
    assert!(reloaded.status().subscriptions.is_empty());
}

#[test]
fn a_message_is_encrypted_signed_and_sent_to_those_who_want_it() {
    let (push, fake, _dir) = rig("send");
    // Personne d'abonné : rien.
    push.notify(Category::Rules, rule_message());
    push.run_pending();
    assert_eq!(fake.count(), 0);
    let v = push.subscribe(request(APPLE), "").unwrap();
    push.notify(Category::Rules, rule_message());
    push.run_pending();
    assert_eq!(fake.count(), 1);
    let sent = fake.sent.lock().unwrap()[0].clone();
    assert_eq!(sent.urgency, "high");
    assert_eq!(sent.ttl_s, 3600);
    assert!(sent.authorization.starts_with("vapid t="));
    let jwt = sent.authorization["vapid t=".len()..]
        .split(',')
        .next()
        .unwrap();
    let claims: serde_json::Value =
        serde_json::from_slice(&d(jwt.split('.').nth(1).unwrap())).unwrap();
    assert_eq!(claims["aud"], "https://web.push.apple.com");
    assert_eq!(fake.last().title, "Porte");
    assert!(push.status().subscriptions[0].last_sent_at.is_some());
    // Catégorie décochée : rien.
    push.update(
        &v.id,
        PushUpdateRequest {
            categories: Some(PushCategories {
                rules: false,
                ..PushCategories::default()
            }),
            label: None,
        },
    )
    .unwrap();
    push.notify(Category::Rules, rule_message());
    push.run_pending();
    assert_eq!(fake.count(), 1);
    // Coupé : rien, et l'essai est refusé.
    push.set_enabled(false).unwrap();
    push.notify(Category::Battery, rule_message());
    push.run_pending();
    assert_eq!(fake.count(), 1);
    assert_eq!(push.send_test(&v.id), Err(PushError::Disabled));
    push.set_enabled(true).unwrap();
    push.send_test(&v.id).unwrap();
    push.run_pending();
    assert_eq!(fake.count(), 2);
    assert_eq!(fake.last().title, "Notifications activées");
}

#[test]
fn a_gone_subscription_is_forgotten_and_busy_services_get_one_retry() {
    let (push, fake, _dir) = rig("gone");
    push.subscribe(request(APPLE), "").unwrap();
    // 503 puis 201 : un nouvel essai, réussi.
    fake.reply(&[Ok(503), Ok(201)]);
    push.notify(Category::Rules, rule_message());
    push.run_pending();
    assert_eq!(fake.count(), 2);
    assert!(push.status().subscriptions[0].last_error.is_none());
    // 429 deux fois : abandon après un seul nouvel essai, l'échec est noté.
    fake.reply(&[Ok(429), Ok(429)]);
    push.notify(Category::Rules, rule_message());
    push.run_pending();
    assert_eq!(fake.count(), 4);
    assert_eq!(
        push.status().subscriptions[0].last_error.as_deref(),
        Some("HTTP 429")
    );
    // 400 : pas de nouvel essai.
    fake.reply(&[Ok(400)]);
    push.notify(Category::Rules, rule_message());
    push.run_pending();
    assert_eq!(fake.count(), 5);
    // 410 : oublié.
    fake.reply(&[Ok(410)]);
    push.notify(Category::Rules, rule_message());
    push.run_pending();
    assert_eq!(fake.count(), 6);
    assert!(push.status().subscriptions.is_empty());
    // 404 aussi.
    push.subscribe(request(APPLE), "").unwrap();
    fake.reply(&[Ok(404)]);
    push.notify(Category::Rules, rule_message());
    push.run_pending();
    assert!(push.status().subscriptions.is_empty());
}

/// Un passage, loin dans le temps de ceux des autres identifiants : chacun est un événement à part
/// (le regroupement a ses propres tests, voir [`passage_at`]).
fn event(id: &str, description: Option<&str>) -> DetectionEventView {
    let (at, n) = id.split_once('-').unwrap();
    let rank = at.parse::<u64>().unwrap() % 1000 * 10 + n.parse::<u64>().unwrap();
    let start = 1_800_000_000.0 + rank as f64 * 1000.0;
    DetectionEventView {
        id: id.into(),
        camera_id: 0xFFFF_FFFE_0000_0001,
        camera_name: "Entrée".into(),
        classes: vec![DetectedClass::Personne],
        score: 0.9,
        start,
        end: start + 10.0,
        has_clip: true,
        clip_s: 12.0,
        in_progress: false,
        description: description.map(str::to_string),
        niveau: description.map(|_| 1),
        faces: Vec::new(),
    }
}

#[test]
fn one_message_per_passage_at_its_end_or_with_its_description() {
    let (push, fake, _dir) = rig("det");
    push.subscribe(request(APPLE), "").unwrap();
    let id = |s: &str| s.to_string();
    // Sans description attendue : à la fin, une seule fois.
    push.detection_closed(&event("1800000000-1", None), || false, &id);
    push.detection_closed(&event("1800000000-1", None), || false, &id);
    push.detection_described(&event("1800000000-1", Some("x")), &id);
    push.run_pending();
    assert_eq!(fake.count(), 1);
    let p = fake.last();
    assert_eq!(p.title, "Personne · Entrée");
    assert!(p.body.starts_with("Passage détecté à "));
    assert_eq!(p.url, "/app/#evenement=1800000000-1");
    // Description attendue : rien à la fin, le message part avec elle.
    push.detection_closed(&event("1800000000-2", None), || true, &id);
    push.run_pending();
    assert_eq!(fake.count(), 1);
    push.detection_described(&event("1800000000-2", Some("Un livreur sonne.")), &id);
    push.detection_described(&event("1800000000-2", Some("Un livreur sonne.")), &id);
    push.run_pending();
    assert_eq!(fake.count(), 2);
    assert_eq!(fake.last().body, "Un livreur sonne. (menace : suspect)");
    // Une description arrivée en cours de passage (« dès l'ouverture ») n'envoie rien avant la fin.
    push.detection_described(&event("1800000000-3", Some("tôt")), &id);
    push.run_pending();
    assert_eq!(fake.count(), 2);
}

#[test]
fn low_battery_is_announced_once_until_it_recovers() {
    let (push, fake, dir) = rig("pile");
    push.subscribe(request(APPLE), "").unwrap();
    let now = crate::events::now_unix();
    let battery = |value: f64, at: f64| Event::Measurement {
        node_id: 7,
        kind: MeasureKind::Battery,
        value,
        at,
    };
    // Une vieille mesure (historique rejoué) : rien.
    push.observe(&battery(5.0, now - 3600.0), Some("Capteur salon"), true);
    push.run_pending();
    assert_eq!(fake.count(), 0);
    push.observe(&battery(12.0, now), Some("Capteur salon"), true);
    push.observe(&battery(11.0, now), Some("Capteur salon"), true);
    push.run_pending();
    assert_eq!(fake.count(), 1);
    let p = fake.last();
    assert_eq!(p.title, "Pile faible");
    assert_eq!(
        p.body,
        "Capteur salon : pile à 12 %. Pensez à la remplacer."
    );
    assert_eq!(fake.sent.lock().unwrap()[0].urgency, "normal");
    // Un redémarrage ne réannonce pas.
    let reloaded = Arc::new(Push::new(&dir, false));
    reloaded.set_transport(fake.clone());
    reloaded.manual();
    reloaded.observe(&battery(10.0, now), Some("Capteur salon"), true);
    reloaded.run_pending();
    assert_eq!(fake.count(), 1);
    // 17 % : toujours pas réarmé ; 20 % : réarmé.
    push.observe(&battery(17.0, now), None, true);
    push.observe(&battery(14.0, now), None, true);
    push.run_pending();
    assert_eq!(fake.count(), 1);
    push.observe(&battery(80.0, now), None, true);
    push.observe(&battery(9.0, now), None, true);
    push.run_pending();
    assert_eq!(fake.count(), 2);
    // Sans nom : « Un appareil », jamais l'identifiant.
    assert!(fake.last().body.starts_with("Un appareil : pile à 9 %"));
}

/// Le pourcentage et le drapeau « pile faible » d'un même appareil se contredisent : une seule
/// annonce, même après un redémarrage, et pas d'écriture du fichier à chaque mesure.
#[test]
fn a_battery_percentage_and_a_contradicting_low_flag_never_repeat_the_alert() {
    let (push, fake, dir) = rig("pile-sources");
    push.subscribe(request(APPLE), "").unwrap();
    let now = crate::events::now_unix();
    let percent = |node_id: u64, value: f64| Event::Measurement {
        node_id,
        kind: MeasureKind::Battery,
        value,
        at: now,
    };
    let flag = |node_id: u64, value: bool| Event::State {
        node_id,
        kind: crate::events::StateKind::BatteryLow,
        value,
        at: now,
    };
    // 12 % alors que l'appareil dit « pile correcte » : une annonce, jamais réarmée par le drapeau.
    for _ in 0..3 {
        push.observe(&percent(1, 12.0), Some("Capteur A"), true);
        push.observe(&flag(1, false), Some("Capteur A"), true);
    }
    // 25 % alors que l'appareil dit « pile faible » : le pourcentage fait foi, rien.
    for _ in 0..3 {
        push.observe(&percent(2, 25.0), Some("Capteur B"), true);
        push.observe(&flag(2, true), Some("Capteur B"), true);
    }
    push.run_pending();
    assert_eq!(fake.count(), 1);
    assert!(fake.last().body.starts_with("Capteur A : pile à 12 %"));
    // Le fichier n'est plus réécrit par les mesures qui ne changent rien.
    let file = dir.join(crate::persistence::SERVER_DIR).join(store::FILE);
    let before = std::fs::metadata(&file).unwrap().modified().unwrap();
    std::thread::sleep(Duration::from_millis(20));
    push.observe(&percent(1, 11.0), None, true);
    push.observe(&flag(1, false), None, true);
    push.observe(&percent(2, 30.0), None, true);
    assert_eq!(
        std::fs::metadata(&file).unwrap().modified().unwrap(),
        before
    );
    // Après un redémarrage, le drapeau arrive le premier : il ne réarme toujours pas.
    let reloaded = Arc::new(Push::new(&dir, false));
    reloaded.set_transport(fake.clone());
    reloaded.manual();
    reloaded.observe(&flag(1, false), None, true);
    reloaded.observe(&percent(1, 12.0), Some("Capteur A"), true);
    reloaded.observe(&flag(2, true), None, true);
    reloaded.run_pending();
    assert_eq!(fake.count(), 1);
    // Un appareil sans pourcentage : le drapeau annonce et réarme.
    reloaded.observe(&flag(3, true), Some("Capteur C"), true);
    reloaded.observe(&flag(3, true), Some("Capteur C"), true);
    reloaded.observe(&flag(3, false), None, true);
    reloaded.observe(&flag(3, true), Some("Capteur C"), true);
    reloaded.run_pending();
    assert_eq!(fake.count(), 3);
    assert_eq!(
        fake.last().body,
        "Capteur C : pile faible. Pensez à la remplacer."
    );
}

/// Sans destinataire, une pile faible n'est pas retenue comme « annoncée » : elle le sera quand
/// un appareil voudra la recevoir.
#[test]
fn a_low_battery_nobody_receives_is_not_marked_as_announced() {
    let (push, fake, _dir) = rig("pile-personne");
    let now = crate::events::now_unix();
    let low = Event::Measurement {
        node_id: 4,
        kind: MeasureKind::Battery,
        value: 8.0,
        at: now,
    };
    push.observe(&low, Some("Capteur"), true);
    let v = push.subscribe(request(APPLE), "").unwrap();
    push.set_enabled(false).unwrap();
    push.observe(&low, Some("Capteur"), true);
    push.set_enabled(true).unwrap();
    push.update(
        &v.id,
        PushUpdateRequest {
            categories: Some(PushCategories {
                battery: false,
                ..PushCategories::default()
            }),
            label: None,
        },
    )
    .unwrap();
    push.observe(&low, Some("Capteur"), true);
    push.run_pending();
    assert_eq!(fake.count(), 0);
    push.update(
        &v.id,
        PushUpdateRequest {
            categories: Some(PushCategories::default()),
            label: None,
        },
    )
    .unwrap();
    push.observe(&low, Some("Capteur"), true);
    push.run_pending();
    assert_eq!(fake.count(), 1);
}

#[test]
fn the_subscription_address_is_stored_normalised() {
    let (push, fake, _dir) = rig("normalise");
    let v = push
        .subscribe(request("https://WEB.Push.Apple.com/abc"), "")
        .unwrap();
    let again = push
        .subscribe(request("https://web.push.apple.com/abc"), "")
        .unwrap();
    assert_eq!(v.id, again.id);
    // Un nom choisi survit au renvoi de l'abonnement (démarrage de l'app web).
    push.update(
        &v.id,
        PushUpdateRequest {
            categories: None,
            label: Some("iPhone du salon".into()),
        },
    )
    .unwrap();
    let resent = push
        .subscribe(request("https://web.push.apple.com/abc"), "")
        .unwrap();
    assert_eq!(resent.label, "iPhone du salon");
    push.send_test(&v.id).unwrap();
    push.run_pending();
    assert_eq!(
        fake.sent.lock().unwrap()[0].endpoint,
        "https://web.push.apple.com/abc"
    );
}

#[test]
fn an_unreachable_device_is_announced_once_per_outage() {
    let (push, fake, _dir) = rig("panne");
    push.subscribe(request(APPLE), "").unwrap();
    let down = Event::Status {
        node_id: 9,
        status: NodeStatus::Unreachable {
            error: "délai".into(),
            retry_in_s: 30,
        },
    };
    push.observe(&down, Some("Prise du four"), true);
    let start = Instant::now();
    push.check_outages(start, Duration::from_secs(600));
    push.run_pending();
    assert_eq!(fake.count(), 0, "pas avant 10 minutes");
    // « Connexion… » ne remet pas le compteur à zéro.
    push.observe(
        &Event::Status {
            node_id: 9,
            status: NodeStatus::Connecting,
        },
        None,
        true,
    );
    push.observe(&down, None, true);
    push.check_outages(start + Duration::from_secs(700), Duration::from_secs(600));
    push.check_outages(start + Duration::from_secs(900), Duration::from_secs(600));
    push.run_pending();
    assert_eq!(fake.count(), 1);
    let p = fake.last();
    assert_eq!(p.title, "Appareil injoignable");
    assert!(
        p.body.starts_with("Prise du four ne répond plus depuis 1"),
        "{}",
        p.body
    );
    // De retour puis de nouveau en panne : une nouvelle annonce.
    push.observe(
        &Event::Status {
            node_id: 9,
            status: NodeStatus::Online,
        },
        None,
        true,
    );
    push.observe(&down, Some("Prise du four"), true);
    push.check_outages(
        Instant::now() + Duration::from_secs(601),
        Duration::from_secs(600),
    );
    push.run_pending();
    assert_eq!(fake.count(), 2);
}

// ---------------------------------------------------------------------------
// Contenu
// ---------------------------------------------------------------------------

#[test]
fn notification_text_never_carries_addresses_passwords_or_raw_ids() {
    let s = Sanitizer::new([
        "192.168.1.30".to_string(),
        "admin".to_string(),
        "MotDePasse!42".to_string(),
        "x".to_string(),
    ]);
    let cleaned = s.clean(
        "Caméra rtsp://admin:MotDePasse!42@192.168.1.30:554/live/ch00_0 hors ligne,\nnœud 0x1A2B3C4D \
         ou 00000000DEADBEEF, voir http://exemple.fr/a et 10.0.0.7:554. Mot MotDePasse!42 (admin).",
    );
    for leak in [
        "rtsp",
        "192.168",
        "10.0.0.7",
        "MotDePasse",
        "admin",
        "DEADBEEF",
        "1A2B3C4D",
        "exemple.fr",
        "\n",
    ] {
        assert!(!cleaned.contains(leak), "{leak} dans « {cleaned} »");
    }
    assert!(cleaned.contains("<adresse>"));
    assert!(cleaned.contains("<appareil>"));
    // Les mots ordinaires restent (« x » est trop court pour être masqué).
    assert!(cleaned.starts_with("Caméra "));
    assert!(
        s.clean("La porte est ouverte à 14:05, 2 fois.") == "La porte est ouverte à 14:05, 2 fois."
    );
    // Coupé.
    let long = "a".repeat(500);
    let p = content::payload(&|t| s.clean(t), &long, &long, "/app/".into(), None);
    assert_eq!(p.title.chars().count(), content::TITLE_MAX);
    assert_eq!(p.body.chars().count(), content::BODY_MAX);
    assert!(p.body.ends_with('…'));
    let empty = content::payload(&|t| s.clean(t), "", "", "/app/".into(), None);
    assert_eq!(empty.title, "Ostal");
    // Le nom d'un appareil qui n'est qu'un identifiant ne s'affiche pas.
    let b = content::battery(&|t| t.to_string(), Some("00000000DEADBEEF"), None);
    assert_eq!(b.body, "Un appareil : pile faible. Pensez à la remplacer.");
    // Sans tenir compte de la casse, et des mots coupés aussi par `=` et l'espace insécable.
    let other = s.clean("ADMIN Motdepasse!42 hote=10.0.0.9\u{a0}0x1F2E url=rtsp://x/y");
    for leak in ["ADMIN", "Motdepasse", "10.0.0.9", "0x1F2E", "rtsp"] {
        assert!(!other.contains(leak), "{leak} dans « {other} »");
    }
    assert!(other.contains("hote=<adresse>"));
    // L'adresse d'un événement ne garde que des caractères sûrs.
    assert_eq!(content::event_url("17-ab\"<x>"), "/app/#evenement=17-abx");
}

// ---------------------------------------------------------------------------
// Visages : « Ne pas me prévenir pour les gens de la maison »
// ---------------------------------------------------------------------------

fn passage_with(id: &str, faces: &[Option<&str>]) -> DetectionEventView {
    let mut e = event(id, None);
    e.faces = faces
        .iter()
        .map(|p| protocol::wire::FaceMatch {
            person: p.map(str::to_string),
            score: 0.6,
            outside: false,
        })
        .collect();
    e
}

/// Envoie le message d'un passage dont les visages sont déjà connus, dans ce mode.
fn closed_in(push: &Arc<Push>, event: &DetectionEventView, mode: HomeMode) {
    let names = |id: &str| match id {
        "anna" => "Anna".to_string(),
        "hamdi" => "Hamdi".to_string(),
        _ => "Quelqu'un".to_string(),
    };
    push.detection_closed_with(
        event,
        || None,
        || false,
        || false,
        &|s| s.to_string(),
        &DetectionCtx {
            mode,
            name_of: &names,
            is_account: &|_| false,
        },
    );
    push.run_pending();
}

#[test]
fn a_recognised_person_does_not_notify_at_home_but_does_when_away_with_the_name() {
    let (push, fake, _dir) = rig("house");
    push.subscribe(request(APPLE), "").unwrap();
    let anna = passage_with("1800000001-1", &[Some("anna")]);
    // Présent et Nuit : tous reconnus, l'appareil a gardé la case par défaut : rien.
    closed_in(&push, &anna, HomeMode::Present);
    closed_in(
        &push,
        &passage_with("1800000002-1", &[Some("anna")]),
        HomeMode::Nuit,
    );
    assert_eq!(
        fake.count(),
        0,
        "reconnue en Présent et Nuit : pas de notification"
    );
    // Absent et Vacances : elle part toujours, avec le nom dans le titre.
    closed_in(
        &push,
        &passage_with("1800000003-1", &[Some("anna")]),
        HomeMode::Absent,
    );
    assert_eq!(fake.count(), 1);
    assert_eq!(fake.last().title, "Personne · Anna · Entrée");
    closed_in(
        &push,
        &passage_with("1800000004-1", &[Some("hamdi"), Some("anna")]),
        HomeMode::Vacances,
    );
    assert_eq!(fake.count(), 2);
    assert_eq!(fake.last().title, "Personnes · Hamdi, Anna · Entrée");
    // « Si je suis avec un invité, je suis avec un invité » : quelqu'un de la maison reconnu suffit à se
    // taire en Présent et Nuit, même avec un inconnu (le passage compte toujours l'inconnu).
    for (id, mode) in [
        ("1800000005-1", HomeMode::Present),
        ("1800000007-1", HomeMode::Nuit),
    ] {
        closed_in(&push, &passage_with(id, &[Some("anna"), None]), mode);
        assert_eq!(fake.count(), 2, "{mode:?}");
    }
    // En Absent, l'alerte part toujours, avec l'inconnu dans le titre.
    closed_in(
        &push,
        &passage_with("1800000008-1", &[Some("anna"), None]),
        HomeMode::Absent,
    );
    assert_eq!(fake.count(), 3);
    assert_eq!(fake.last().title, "Personnes · Anna, Inconnu · Entrée");
    // Que des inconnus : alerte, en Présent aussi.
    closed_in(
        &push,
        &passage_with("1800000009-1", &[None, None]),
        HomeMode::Present,
    );
    assert_eq!(fake.count(), 4);
    // Un contact à la case décochée (ou un visage « de trop ») ne suffit pas : il faut quelqu'un de la maison.
    let mut outsider = passage_with("1800000010-1", &[Some("anna")]);
    outsider.faces[0].outside = true;
    closed_in(&push, &outsider, HomeMode::Present);
    assert_eq!(fake.count(), 5);
    // …mais avec lui, quelqu'un de la maison reconnu fait taire l'alerte.
    let mut both = passage_with("1800000011-9", &[Some("hamdi"), Some("anna")]);
    both.faces[1].outside = true;
    closed_in(&push, &both, HomeMode::Present);
    assert_eq!(fake.count(), 5);
    // Aucun visage exploitable : comme aujourd'hui (titre des classes).
    closed_in(&push, &passage_with("1800000013-1", &[]), HomeMode::Present);
    assert_eq!(fake.count(), 6);
    assert_eq!(fake.last().title, "Personne · Entrée");
}

#[test]
fn the_choice_is_per_subscription_and_can_be_unchecked() {
    let (push, fake, _dir) = rig("house-choice");
    let mine = push.subscribe(request(APPLE), "").unwrap();
    assert!(mine.categories.skip_house, "coché par défaut");
    closed_in(
        &push,
        &passage_with("1800000011-1", &[Some("anna")]),
        HomeMode::Present,
    );
    assert_eq!(fake.count(), 0);
    // Décoché : l'appareil reçoit aussi les gens de la maison.
    push.update(
        &mine.id,
        PushUpdateRequest {
            label: None,
            categories: Some(PushCategories {
                skip_house: false,
                ..PushCategories::default()
            }),
        },
    )
    .unwrap();
    closed_in(
        &push,
        &passage_with("1800000012-1", &[Some("anna")]),
        HomeMode::Present,
    );
    assert_eq!(fake.count(), 1);
    // Un ancien fichier d'abonnement (sans le champ) : coché.
    let old: PushCategories =
        serde_json::from_str(r#"{"rules": true, "detections": true}"#).unwrap();
    assert!(old.skip_house);
}

#[test]
fn a_passage_waits_for_its_faces_and_for_its_description_before_leaving() {
    let (push, fake, _dir) = rig("house-wait");
    push.subscribe(request(APPLE), "").unwrap();
    let names = |_: &str| "Anna".to_string();
    let ctx = DetectionCtx {
        mode: HomeMode::Absent,
        name_of: &names,
        is_account: &|_| false,
    };
    let id = |s: &str| s.to_string();
    let bare = passage_with("1800000021-1", &[]);
    // Les visages sont attendus : rien ne part à la fin du passage.
    push.detection_closed_with(&bare, || None, || false, || true, &id, &ctx);
    push.run_pending();
    assert_eq!(fake.count(), 0);
    // Ils arrivent : un message, avec le nom ; une seconde résolution ne renvoie rien.
    let done = passage_with("1800000021-1", &[Some("anna")]);
    push.detection_faces_ready(&done, &id, &ctx);
    push.detection_faces_ready(&done, &id, &ctx);
    push.run_pending();
    assert_eq!(fake.count(), 1);
    assert_eq!(fake.last().title, "Personne · Anna · Entrée");
    // Description et visages attendus : le message attend les deux, dans n'importe quel ordre.
    let both = passage_with("1800000022-1", &[]);
    push.detection_closed_with(&both, || None, || true, || true, &id, &ctx);
    let mut with_faces = passage_with("1800000022-1", &[Some("anna")]);
    with_faces.description = Some("Une personne sonne.".into());
    with_faces.niveau = Some(0);
    push.detection_described_with(&with_faces, &id, &ctx);
    push.run_pending();
    assert_eq!(fake.count(), 1, "les visages manquent encore");
    push.detection_faces_ready(&with_faces, &id, &ctx);
    push.run_pending();
    assert_eq!(fake.count(), 2);
    assert_eq!(fake.last().body, "Une personne sonne.");
    // La fiche relue sous le verrou l'emporte : si les visages sont arrivés entre-temps, ils y sont.
    let stale = passage_with("1800000023-1", &[]);
    let fresh = passage_with("1800000023-1", &[Some("anna")]);
    push.detection_closed_with(
        &stale,
        || Some(fresh.clone()),
        || false,
        || false,
        &id,
        &ctx,
    );
    push.run_pending();
    assert_eq!(fake.last().title, "Personne · Anna · Entrée");
}

// ---------------------------------------------------------------------------
// « Est-ce bien vous ? » : la question envoyée à la personne reconnue (Absent et Vacances)
// ---------------------------------------------------------------------------

/// Anna et Hamdi ont un compte (un téléphone chacun) ; « c-0123456789abcdef » est un contact sans
/// compte.
fn is_account(id: &str) -> bool {
    matches!(id, "anna" | "hamdi")
}

fn ask_in(push: &Arc<Push>, event: &DetectionEventView, mode: HomeMode) {
    let names = |id: &str| match id {
        "anna" => "Anna".to_string(),
        "hamdi" => "Hamdi".to_string(),
        "c-0123456789abcdef" => "Marie".to_string(),
        _ => "Quelqu'un".to_string(),
    };
    push.detection_closed_with(
        event,
        || None,
        || false,
        || false,
        &|s| s.to_string(),
        &DetectionCtx {
            mode,
            name_of: &names,
            is_account: &is_account,
        },
    );
    push.run_pending();
}

/// Deux téléphones : celui d'Anna (Apple) et celui d'Hamdi (Google).
fn two_phones(tag: &str) -> (Arc<Push>, Arc<Fake>, PathBuf) {
    let (push, fake, dir) = rig(tag);
    push.subscribe_for("anna", request(APPLE), "").unwrap();
    push.subscribe_for("hamdi", request(GOOGLE), "").unwrap();
    (push, fake, dir)
}

#[test]
fn a_recognised_person_gets_the_question_alone_and_the_others_get_the_ordinary_alert() {
    let (push, fake, _dir) = two_phones("ask");
    ask_in(
        &push,
        &passage_with("1800000101-1", &[Some("anna")]),
        HomeMode::Absent,
    );
    let anna = fake.to(APPLE);
    assert_eq!(anna.len(), 1, "Anna ne reçoit que la question");
    assert_eq!(anna[0].title, "Est-ce bien vous ? · Entrée");
    assert_eq!(anna[0].url, "/app/#question=1800000101-1");
    assert_eq!(anna[0].tag.as_deref(), Some("question-1800000101-1"));
    let hamdi = fake.to(GOOGLE);
    assert_eq!(hamdi.len(), 1, "Hamdi garde l'alerte ordinaire");
    assert_eq!(hamdi[0].title, "Personne · Anna · Entrée");
    assert_eq!(hamdi[0].url, "/app/#evenement=1800000101-1");
    // Rien d'autre que l'identifiant de l'événement dans l'adresse : aucun jeton, aucune action.
    assert!(!anna[0].url.contains("token") && !anna[0].url.contains("mode"));
    // Le texte de l'écran verrouillé ne dit pas le mode de la maison.
    let text = format!("{} {}", anna[0].title, anna[0].body).to_lowercase();
    for word in ["absent", "vacances", "présent", "mode"] {
        assert!(!text.contains(word), "{word}");
    }
}

#[test]
fn the_question_says_clearly_when_an_unknown_person_was_there_too() {
    let (push, fake, _dir) = two_phones("ask-unknown");
    ask_in(
        &push,
        &passage_with("1800000111-1", &[Some("anna"), None]),
        HomeMode::Vacances,
    );
    let question = &fake.to(APPLE)[0];
    assert!(
        question
            .body
            .contains("Une personne inconnue était aussi là."),
        "{}",
        question.body
    );
    // Sans inconnu : pas de mention.
    ask_in(
        &push,
        &passage_with("1800000112-1", &[Some("hamdi")]),
        HomeMode::Vacances,
    );
    let question = &fake.to(GOOGLE).last().unwrap().clone();
    assert!(!question.body.contains("inconnue"), "{}", question.body);
}

#[test]
fn there_is_no_question_at_home_nor_without_an_account_nor_without_a_subscription() {
    let (push, fake, _dir) = two_phones("ask-none");
    // Présent et Nuit : la question n'existe pas (et la règle « gens de la maison » se tait).
    for (n, mode) in [(121, HomeMode::Present), (122, HomeMode::Nuit)] {
        ask_in(
            &push,
            &passage_with(&format!("18000001{n}-1"), &[Some("anna")]),
            mode,
        );
    }
    assert_eq!(fake.count(), 0);
    // Un contact sans compte : jamais de question, l'alerte ordinaire part à tous.
    ask_in(
        &push,
        &passage_with("1800000123-1", &[Some("c-0123456789abcdef")]),
        HomeMode::Absent,
    );
    assert_eq!(fake.to(APPLE).len(), 1);
    assert_eq!(fake.to(GOOGLE).len(), 1);
    assert_eq!(fake.to(APPLE)[0].title, "Personne · Marie · Entrée");
    // Une personne reconnue sans appareil abonné : rien de plus, les autres gardent l'alerte.
    let (push, fake, _dir) = rig("ask-no-device");
    push.subscribe_for("hamdi", request(GOOGLE), "").unwrap();
    ask_in(
        &push,
        &passage_with("1800000124-1", &[Some("anna")]),
        HomeMode::Absent,
    );
    assert_eq!(fake.count(), 1);
    assert_eq!(fake.to(GOOGLE)[0].title, "Personne · Anna · Entrée");
    // Elle a un appareil, mais sans « détections » : pas de question non plus (et pas de fenêtre
    // de 10 minutes consommée).
    let anna = push.subscribe_for("anna", request(APPLE), "").unwrap();
    push.update_for(
        "anna",
        &anna.id,
        PushUpdateRequest {
            label: None,
            categories: Some(PushCategories {
                detections: false,
                ..PushCategories::default()
            }),
        },
    )
    .unwrap();
    ask_in(
        &push,
        &passage_with("1800000125-1", &[Some("anna")]),
        HomeMode::Absent,
    );
    assert!(fake.to(APPLE).is_empty());
}

#[test]
fn a_person_is_asked_at_most_once_every_ten_minutes() {
    let (push, fake, _dir) = two_phones("ask-gap");
    push.set_question_gap(Duration::from_millis(250));
    ask_in(
        &push,
        &passage_with("1800000131-1", &[Some("anna")]),
        HomeMode::Absent,
    );
    // Le passage suivant, dans le délai : l'alerte ordinaire (avec le nom), pas une seconde question.
    ask_in(
        &push,
        &passage_with("1800000132-1", &[Some("anna")]),
        HomeMode::Absent,
    );
    let anna = fake.to(APPLE);
    assert_eq!(anna.len(), 2);
    assert_eq!(anna[0].title, "Est-ce bien vous ? · Entrée");
    assert_eq!(anna[1].title, "Personne · Anna · Entrée");
    // Hamdi n'a jamais de question : il n'était pas reconnu.
    assert!(fake
        .to(GOOGLE)
        .iter()
        .all(|m| m.title == "Personne · Anna · Entrée"));
    // Le délai passé : la question revient.
    std::thread::sleep(Duration::from_millis(300));
    ask_in(
        &push,
        &passage_with("1800000133-1", &[Some("anna")]),
        HomeMode::Absent,
    );
    assert_eq!(
        fake.to(APPLE).last().unwrap().title,
        "Est-ce bien vous ? · Entrée"
    );
}

#[test]
fn the_ten_minute_window_is_kept_per_person() {
    let (push, _fake, _dir) = rig("ask-window");
    let t0 = Instant::now();
    let gap = QUESTION_GAP;
    assert_eq!(gap, Duration::from_secs(600));
    assert!(push.take_question("anna", t0, gap));
    assert!(!push.take_question("anna", t0 + Duration::from_secs(599), gap));
    assert!(push.take_question("hamdi", t0 + Duration::from_secs(5), gap));
    assert!(push.take_question("anna", t0 + Duration::from_secs(600), gap));
}

#[test]
fn both_people_recognised_each_get_their_own_question() {
    let (push, fake, _dir) = two_phones("ask-both");
    ask_in(
        &push,
        &passage_with("1800000141-1", &[Some("anna"), Some("hamdi")]),
        HomeMode::Absent,
    );
    assert_eq!(fake.count(), 2);
    assert_eq!(fake.to(APPLE)[0].title, "Est-ce bien vous ? · Entrée");
    assert_eq!(fake.to(GOOGLE)[0].title, "Est-ce bien vous ? · Entrée");
}

#[test]
fn a_contact_who_does_not_count_as_house_still_notifies_at_home() {
    let (push, fake, _dir) = two_phones("outside");
    let mut event = passage_with("1800000151-1", &[Some("c-0123456789abcdef")]);
    // Case cochée : reconnue comme les gens de la maison, silence en Présent.
    ask_in(&push, &event, HomeMode::Present);
    assert_eq!(fake.count(), 0);
    // Case décochée : l'alerte part en Présent.
    event.id = "1800000152-1".into();
    event.faces[0].outside = true;
    ask_in(&push, &event, HomeMode::Present);
    assert_eq!(fake.count(), 2);
    assert_eq!(fake.to(APPLE)[0].title, "Personne · Marie · Entrée");
}

// ---------------------------------------------------------------------------
// Un seul message par événement et par caméra
// ---------------------------------------------------------------------------

const ENTRY: u64 = 0xFFFF_FFFE_0000_0001;
const BEDROOM: u64 = 0xFFFF_FFFE_0000_0002;

/// Un passage de 20 s devant `camera`, `at` secondes après le début de l'essai.
fn passage_at(camera: u64, at: f64) -> DetectionEventView {
    let mut e = event("1800000000-0", None);
    e.id = format!("{}-{camera}", 1_800_000_000 + at as u64);
    e.camera_id = camera;
    e.start = 1_800_000_000.0 + at;
    e.end = e.start + 20.0;
    e
}

fn rule_in(push: &Arc<Push>, event: &DetectionEventView, mode: HomeMode) {
    push.notify_rule(rule_message(), Some(event), mode);
    push.run_pending();
}

#[test]
fn passages_that_follow_each_other_on_a_camera_make_one_message() {
    let (push, fake, _dir) = rig("episode");
    push.subscribe(request(APPLE), "").unwrap();
    // Ce qui est arrivé le 13/12 : la règle à chaque début, la détection à chaque fin.
    for n in 0..14 {
        let e = passage_at(BEDROOM, n as f64 * 55.0);
        rule_in(&push, &e, HomeMode::Absent);
        closed_in(&push, &e, HomeMode::Absent);
    }
    assert_eq!(fake.count(), 1);
    // Une autre caméra prévient tout de suite, une fois.
    let other = passage_at(ENTRY, 14.0 * 55.0);
    closed_in(&push, &other, HomeMode::Absent);
    assert_eq!(fake.count(), 2);
    rule_in(&push, &passage_at(ENTRY, 900.0), HomeMode::Absent);
    assert_eq!(fake.count(), 2);
    // Le calme se compte depuis la fin du dernier passage (13 x 55 + 20 s), pas du message.
    closed_in(&push, &passage_at(BEDROOM, 735.0 + 599.0), HomeMode::Absent);
    assert_eq!(fake.count(), 2);
    let end = 735.0 + 599.0 + 20.0;
    closed_in(&push, &passage_at(BEDROOM, end + 600.0), HomeMode::Absent);
    assert_eq!(fake.count(), 3);
}

#[test]
fn something_worse_or_another_mode_is_announced_during_the_same_event() {
    let (push, fake, _dir) = rig("episode-worse");
    push.subscribe(request(APPLE), "").unwrap();
    let mut n = 0.0;
    let mut next = || {
        n += 30.0;
        passage_at(ENTRY, n)
    };
    // Un chat, puis une personne.
    let mut cat = next();
    cat.classes = vec![DetectedClass::Chat];
    closed_in(&push, &cat, HomeMode::Absent);
    assert_eq!(fake.count(), 1);
    closed_in(&push, &next(), HomeMode::Absent);
    assert_eq!(fake.count(), 2);
    // Le niveau de menace monte : une fois par niveau.
    for (niveau, sent) in [(0, 2), (1, 3), (1, 3), (2, 4), (1, 4)] {
        let mut e = next();
        e.niveau = Some(niveau);
        closed_in(&push, &e, HomeMode::Absent);
        assert_eq!(fake.count(), sent, "niveau {niveau}");
    }
    // Le mode change : ce qui a été dit avant ne couvre plus rien.
    closed_in(&push, &next(), HomeMode::Nuit);
    assert_eq!(fake.count(), 5);
}

#[test]
fn an_unknown_face_is_announced_after_a_known_one() {
    let (push, fake, _dir) = rig("episode-faces");
    push.subscribe(request(APPLE), "").unwrap();
    let with = |at: f64, faces: &[Option<&str>]| DetectionEventView {
        faces: passage_with("1800000000-0", faces).faces,
        ..passage_at(ENTRY, at)
    };
    closed_in(&push, &with(0.0, &[Some("anna")]), HomeMode::Absent);
    closed_in(&push, &with(30.0, &[Some("anna")]), HomeMode::Absent);
    closed_in(&push, &with(60.0, &[]), HomeMode::Absent);
    assert_eq!(fake.count(), 1);
    closed_in(&push, &with(90.0, &[None]), HomeMode::Absent);
    assert_eq!(fake.count(), 2);
    closed_in(&push, &with(120.0, &[None]), HomeMode::Absent);
    assert_eq!(fake.count(), 2);
}

#[test]
fn each_device_has_its_own_events_and_a_failed_message_does_not_count() {
    let (push, fake, _dir) = two_phones("episode-devices");
    // Anna reçoit la question, Hamdi l'alerte ; la suite du même événement ne dit plus rien.
    let mut first = passage_at(ENTRY, 0.0);
    first.faces = passage_with("1800000000-0", &[Some("anna")]).faces;
    ask_in(&push, &first, HomeMode::Absent);
    ask_in(&push, &passage_at(ENTRY, 60.0), HomeMode::Absent);
    assert_eq!((fake.to(APPLE).len(), fake.to(GOOGLE).len()), (1, 1));

    let (push, fake, _dir) = rig("episode-failed");
    push.subscribe(request(APPLE), "").unwrap();
    fake.replies.lock().unwrap().push_back(Err(false));
    closed_in(&push, &passage_at(ENTRY, 0.0), HomeMode::Absent);
    let tried = fake.count();
    closed_in(&push, &passage_at(ENTRY, 60.0), HomeMode::Absent);
    assert_eq!(fake.count(), tried + 1, "le passage suivant prévient");
    // Une règle sans passage (porte, pile…) part toujours.
    push.notify_rule(rule_message(), None, HomeMode::Absent);
    push.notify_rule(rule_message(), None, HomeMode::Absent);
    push.run_pending();
    assert_eq!(fake.count(), tried + 3);
}
