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
pub(crate) const UA_PUBLIC: &str =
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
    /// Les adresses que le réseau ne joint pas en ce moment, et le nombre d'essais perdus.
    cut: Mutex<Vec<String>>,
    lost: Mutex<usize>,
    /// Les adresses de tous les essais, dans l'ordre.
    order: Mutex<Vec<String>>,
    /// Le `Retry-After` des réponses.
    retry_after: Mutex<Option<Duration>>,
}

impl Fake {
    fn reply(&self, replies: &[Result<u16, bool>]) {
        self.replies.lock().unwrap().extend(replies.iter().copied());
    }
    fn count(&self) -> usize {
        self.sent.lock().unwrap().len()
    }
    /// Le réseau ne joint plus ces adresses (et joint toutes les autres).
    fn cut(&self, endpoints: &[&str]) {
        *self.cut.lock().unwrap() = endpoints.iter().map(|e| e.to_string()).collect();
    }
    /// Tous les essais, y compris ceux que le réseau a perdus.
    fn tries(&self) -> usize {
        self.count() + *self.lost.lock().unwrap()
    }
    fn delivered(&self) -> Vec<PushRequest> {
        self.sent.lock().unwrap().clone()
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
        self.order.lock().unwrap().push(request.endpoint.clone());
        if self.cut.lock().unwrap().contains(&request.endpoint) {
            *self.lost.lock().unwrap() += 1;
            return Err(SendError {
                retryable: true,
                why: "réseau".into(),
            });
        }
        self.sent.lock().unwrap().push(request.clone());
        match self.replies.lock().unwrap().pop_front().unwrap_or(Ok(201)) {
            Ok(status) => Ok(PushReply {
                status,
                retry_after: *self.retry_after.lock().unwrap(),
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
    // L'échéance passée, le service refuse le message : pas prévenu, donc toujours là, et le message
    // repart une heure plus tard.
    let (push, fake) = restart(now_unix() - 1.0);
    fake.reply(&[Ok(400)]);
    push.sweep_links();
    push.run_pending();
    push.sweep_links();
    push.run_pending();
    assert_eq!(fake.count(), 1, "pas un par minute");
    push.sweep_links_at(now_unix() + 30.0 * 86_400.0);
    assert_eq!(push.status().subscriptions.len(), 2, "jamais prévenu");
    push.run_pending();
    assert_eq!(fake.count(), 2, "nouvel essai");
    push.sweep_links();
    push.run_pending();
    assert_eq!((fake.count(), push.status().subscriptions.len()), (2, 2));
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
fn a_gone_subscription_is_forgotten_and_a_refusal_is_not_retried() {
    let (push, fake, _dir) = rig("gone");
    push.subscribe(request(APPLE), "").unwrap();
    // 400, 403, ou un échec qui ne vient pas du réseau : un seul essai, l'échec est noté.
    for (n, refused) in [Ok(400), Ok(403), Err(false)].into_iter().enumerate() {
        fake.reply(&[refused]);
        push.notify(Category::Rules, rule_message());
        push.run_pending();
        push.advance(minutes(5));
        assert_eq!(fake.count(), n + 1, "{refused:?}");
        assert!(push.status().subscriptions[0].last_error.is_some());
    }
    // 410 puis 404 : oublié, avec les messages qui attendaient.
    for (n, gone) in [410, 404].into_iter().enumerate() {
        push.subscribe(request(APPLE), "").unwrap();
        fake.reply(&[Ok(503), Ok(gone)]);
        push.notify(Category::Rules, rule_message());
        push.notify(Category::Battery, rule_message());
        push.run_pending();
        push.advance(minutes(5));
        assert_eq!(fake.count(), 3 + 2 * (n + 1));
        assert!(push.status().subscriptions.is_empty());
        assert_eq!(lock(&push.retries).len(), 0);
    }
}

// ---------------------------------------------------------------------------
// Internet coupé, service saturé : les messages attendent
// ---------------------------------------------------------------------------

fn minutes(n: u64) -> Duration {
    Duration::from_secs(n * 60)
}

/// Le passage n° `n` de la caméra, une minute après le précédent.
fn nth(camera: u64, n: u64) -> DetectionEventView {
    passage_at(camera, n as f64 * 60.0)
}

#[test]
fn a_message_lost_to_the_network_leaves_when_it_returns_and_says_when_it_happened() {
    let (push, fake, _dir) = rig("coupure");
    push.subscribe(request(APPLE), "").unwrap();
    fake.cut(&[APPLE]);
    push.notify(Category::Rules, rule_message());
    let at = push.now().unix;
    push.run_pending();
    assert_eq!(fake.tries(), 1);
    assert_eq!(
        push.status().subscriptions[0].last_error.as_deref(),
        Some("réseau")
    );
    // Des essais espacés : 2, 6, 14, 30, 62 s, puis toutes les 60 s.
    push.advance(Duration::from_secs(63));
    assert_eq!(fake.tries(), 6);
    push.advance(minutes(10));
    assert_eq!(fake.tries(), 16);
    fake.cut(&[]);
    push.advance(minutes(1));
    let got = fake.to(APPLE);
    assert_eq!(got.len(), 1);
    let expected = content::delayed(&rule_message(), at, push.now().unix).body;
    assert_eq!(got[0].body, expected);
    assert!(expected.ends_with(" : Ouverte"), "{expected}");
    // Le service ne le garde que le temps qui lui reste.
    let ttl = fake.sent.lock().unwrap().last().unwrap().ttl_s;
    assert!((3600 - 12 * 60 - 5..3600 - 10 * 60).contains(&ttl), "{ttl}");
    assert!(push.status().subscriptions[0].last_error.is_none());
    push.advance(minutes(120));
    assert_eq!(fake.to(APPLE).len(), 1, "une seule fois");
}

#[test]
fn a_short_cut_changes_nothing_to_the_text() {
    let (push, fake, _dir) = rig("coupure-courte");
    push.subscribe(request(APPLE), "").unwrap();
    fake.reply(&[Ok(503), Err(true), Ok(201)]);
    push.notify(Category::Rules, rule_message());
    push.advance(Duration::from_secs(10));
    assert_eq!(fake.count(), 3);
    assert_eq!(fake.last().body, "Ouverte");
}

#[test]
fn a_busy_service_decides_when_to_try_again() {
    let (push, fake, _dir) = rig("retry-after");
    push.subscribe(request(APPLE), "").unwrap();
    *fake.retry_after.lock().unwrap() = Some(Duration::from_secs(300));
    fake.reply(&[Ok(429)]);
    push.notify(Category::Rules, rule_message());
    push.advance(Duration::from_secs(290));
    // Un message neuf n'avance pas l'essai.
    push.notify(Category::Rules, rule_message());
    push.run_pending();
    assert_eq!(fake.count(), 1);
    push.advance(Duration::from_secs(11));
    assert_eq!(fake.count(), 3);
}

#[test]
fn a_service_asking_for_an_hour_does_not_make_an_alert_expire() {
    let (push, fake, _dir) = rig("retry-after-long");
    push.subscribe(request(APPLE), "").unwrap();
    *fake.retry_after.lock().unwrap() = Some(Duration::from_secs(3600));
    fake.reply(&[Ok(503)]);
    push.notify(Category::Rules, rule_message());
    push.advance(minutes(1));
    push.notify(Category::Rules, rule_message());
    push.advance(minutes(8));
    assert_eq!(fake.count(), 1, "l'attente demandée est respectée");
    push.advance(minutes(2));
    assert_eq!(fake.count(), 3, "les deux messages partent après 10 min");
}

#[test]
fn a_message_too_old_never_leaves() {
    let (push, fake, _dir) = rig("perime");
    push.subscribe_for("lea", request(APPLE), "").unwrap();
    fake.cut(&[APPLE]);
    push.notify(Category::Rules, rule_message());
    push.notify(Category::Battery, rule_message());
    let ask = content::agent_request(&|s| s.to_string(), "Agent");
    push.notify_user("lea", Category::AgentRequests, ask);
    push.run_pending();
    assert_eq!(lock(&push.retries).len(), 3);
    push.advance(minutes(6));
    assert_eq!(lock(&push.retries).len(), 2, "la demande d'agent a expiré");
    push.advance(minutes(55));
    assert_eq!(lock(&push.retries).len(), 1, "l'alerte aussi");
    fake.cut(&[]);
    push.advance(minutes(1));
    assert_eq!(fake.to(APPLE).len(), 1);
    assert_eq!(fake.sent.lock().unwrap().last().unwrap().urgency, "normal");
}

#[test]
fn an_agent_request_already_answered_does_not_leave() {
    let (push, fake, _dir) = rig("demande-traitee");
    push.subscribe_for("lea", request(APPLE), "").unwrap();
    let waiting = Arc::new(AtomicBool::new(true));
    let seen = waiting.clone();
    push.set_request_filter(Arc::new(move |_| seen.load(Ordering::SeqCst)));
    fake.cut(&[APPLE]);
    let ask = content::agent_request(&|s| s.to_string(), "Agent");
    push.notify_user("lea", Category::AgentRequests, ask);
    push.run_pending();
    assert_eq!(fake.tries(), 1);
    waiting.store(false, Ordering::SeqCst);
    fake.cut(&[]);
    push.advance(minutes(1));
    assert!(fake.to(APPLE).is_empty());
}

#[test]
fn a_device_back_online_is_not_announced_as_unreachable() {
    let (push, fake, _dir) = rig("panne-finie");
    push.subscribe(request(APPLE), "").unwrap();
    let status = |node_id, status| Event::Status { node_id, status };
    let down = || NodeStatus::Unreachable {
        error: "délai".into(),
        retry_in_s: 30,
    };
    push.observe(&status(8, down()), Some("Prise A"), true);
    push.observe(&status(9, down()), Some("Prise B"), true);
    fake.cut(&[APPLE]);
    push.check_outages(Instant::now() + minutes(11), UNREACHABLE_AFTER);
    push.run_pending();
    assert_eq!(
        lock(&push.retries).len(),
        1,
        "une panne commune : un message"
    );
    push.observe(&status(8, NodeStatus::Online), None, true);
    fake.cut(&[]);
    push.advance(Duration::from_secs(30));
    let got = fake.to(APPLE);
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].title, "Un appareil ne répond plus");
    assert_eq!(got[0].body, "Prise B ne répond plus depuis 11 minutes.");
}

#[test]
fn a_lost_low_battery_alert_comes_back_and_a_recovered_one_does_not_leave() {
    let (push, fake, dir) = rig("pile-perdue");
    push.subscribe(request(APPLE), "").unwrap();
    let battery = |value: f64| Event::Measurement {
        node_id: 7,
        kind: MeasureKind::Battery,
        value,
        at: crate::events::now_unix(),
    };
    let announced = || {
        Files::new(Some(&dir.join(crate::persistence::SERVER_DIR)))
            .load()
            .battery_alerted
            .contains(&7)
    };
    fake.cut(&[APPLE]);
    push.observe(&battery(12.0), Some("Capteur"), true);
    push.run_pending();
    // Elle attend : une autre mesure n'en ajoute pas, et rien n'est noté « annoncé ».
    push.observe(&battery(11.0), Some("Capteur"), true);
    push.run_pending();
    assert_eq!(lock(&push.retries).len(), 1);
    assert!(!announced());
    // Un jour sans Internet : elle est perdue, et revient à la mesure suivante.
    push.advance(minutes(24 * 60 + 1));
    assert_eq!(lock(&push.retries).len(), 0);
    push.observe(&battery(10.0), Some("Capteur"), true);
    push.run_pending();
    assert_eq!(lock(&push.retries).len(), 1);
    // Pile changée pendant la coupure : le message serait faux.
    push.observe(&battery(100.0), Some("Capteur"), true);
    fake.cut(&[]);
    push.advance(minutes(2));
    assert!(fake.to(APPLE).is_empty());
    // De nouveau faible : reçue, notée, et plus répétée.
    push.observe(&battery(9.0), Some("Capteur"), true);
    push.run_pending();
    assert!(announced());
    push.observe(&battery(8.0), Some("Capteur"), true);
    push.run_pending();
    assert_eq!(fake.to(APPLE).len(), 1);
}

#[test]
fn ten_passages_during_an_outage_make_one_message_and_the_event_goes_on() {
    let (push, fake, _dir) = rig("coupure-passages");
    push.subscribe(request(APPLE), "").unwrap();
    fake.cut(&[APPLE]);
    for n in 0..10 {
        rule_in(&push, &nth(BEDROOM, n), HomeMode::Absent);
        closed_in(&push, &nth(BEDROOM, n), HomeMode::Absent);
        push.advance(minutes(1));
        // Une règle et une détection, jamais plus : la seconde ne sert que si la première est décochée.
        assert_eq!(lock(&push.retries).len(), 2, "passage {n}");
    }
    // Une autre caméra a son propre message.
    closed_in(&push, &nth(ENTRY, 10), HomeMode::Absent);
    fake.cut(&[]);
    push.advance(minutes(1));
    let got = fake.to(APPLE);
    assert_eq!(got.len(), 2);
    assert_eq!(got[0].title, "Porte", "le premier message, pas le dernier");
    // Le calme se compte depuis le dernier passage de la panne, pas depuis le premier.
    closed_in(&push, &nth(BEDROOM, 18), HomeMode::Absent);
    assert_eq!(fake.to(APPLE).len(), 2);
    closed_in(&push, &nth(BEDROOM, 40), HomeMode::Absent);
    assert_eq!(fake.to(APPLE).len(), 3);
}

/// Un choix décoché pendant l'attente ne fait pas perdre l'alerte que l'appareil veut encore.
#[test]
fn unchecking_a_category_during_the_wait_leaves_the_other_message() {
    let no_rules = PushCategories {
        rules: false,
        ..PushCategories::default()
    };
    let no_detections = PushCategories {
        detections: false,
        ..PushCategories::default()
    };
    // (choix décoché, avant le passage suivant ou après, titre reçu)
    for (tag, change, before, title) in [
        ("temoin", None, true, "Porte"),
        ("regles-avant", Some(no_rules), true, "Personne · Entrée"),
        ("regles-apres", Some(no_rules), false, "Personne · Entrée"),
        ("detections", Some(no_detections), false, "Porte"),
    ] {
        let (push, fake, _dir) = rig(&format!("choix-{tag}"));
        let v = push.subscribe(request(APPLE), "").unwrap();
        let uncheck = || {
            let change = PushUpdateRequest {
                categories: change,
                label: None,
            };
            push.update(&v.id, change).unwrap();
        };
        fake.cut(&[APPLE]);
        rule_in(&push, &nth(ENTRY, 0), HomeMode::Absent);
        push.advance(minutes(1));
        if before {
            uncheck();
        }
        closed_in(&push, &nth(ENTRY, 1), HomeMode::Absent);
        if !before {
            uncheck();
        }
        fake.cut(&[]);
        push.advance(minutes(90));
        let titles: Vec<String> = fake.to(APPLE).into_iter().map(|m| m.title).collect();
        assert_eq!(titles, [title], "{tag}");
    }
}

/// Même chose pour « Ne pas me prévenir pour les gens de la maison », coché pendant l'attente.
#[test]
fn hiding_the_household_during_the_wait_leaves_the_stranger() {
    let (push, fake, _dir) = rig("choix-maison");
    let v = push.subscribe(request(APPLE), "").unwrap();
    let skip = |skip_house| {
        let change = PushUpdateRequest {
            categories: Some(PushCategories {
                skip_house,
                ..PushCategories::default()
            }),
            label: None,
        };
        push.update(&v.id, change).unwrap();
    };
    skip(false);
    fake.cut(&[APPLE]);
    // Anna et un inconnu (« gens de la maison »), puis un inconnu seul, que le premier couvre.
    let mut first = nth(ENTRY, 0);
    first.faces = passage_with("1800000000-0", &[Some("anna"), None]).faces;
    closed_in(&push, &first, HomeMode::Present);
    let mut second = nth(ENTRY, 1);
    second.faces = passage_with("1800000000-0", &[None]).faces;
    closed_in(&push, &second, HomeMode::Present);
    skip(true);
    fake.cut(&[]);
    push.advance(minutes(1));
    let got = fake.to(APPLE);
    assert_eq!(got.len(), 1);
    assert!(!got[0].title.contains("Anna"), "{}", got[0].title);
}

/// Une règle ne parle que d'un chat, la détection d'une personne : seule la seconde part.
#[test]
fn the_message_that_says_more_leaves_alone() {
    let (push, fake, _dir) = rig("coupure-plus");
    push.subscribe(request(APPLE), "").unwrap();
    fake.cut(&[APPLE]);
    let mut cat = nth(ENTRY, 0);
    cat.classes = vec![DetectedClass::Chat];
    rule_in(&push, &cat, HomeMode::Absent);
    closed_in(&push, &nth(ENTRY, 1), HomeMode::Absent);
    fake.cut(&[]);
    push.advance(minutes(1));
    let titles: Vec<String> = fake.to(APPLE).into_iter().map(|m| m.title).collect();
    assert_eq!(titles, ["Personne · Entrée"]);
}

#[test]
fn a_question_takes_the_place_of_an_older_waiting_alert() {
    let (push, fake, _dir) = two_phones("coupure-question-alerte");
    fake.cut(&[APPLE]);
    ask_in(&push, &nth(ENTRY, 0), HomeMode::Absent);
    let mut anna = nth(ENTRY, 1);
    anna.faces = passage_with("1800000000-0", &[Some("anna")]).faces;
    ask_in(&push, &anna, HomeMode::Absent);
    fake.cut(&[]);
    push.advance(minutes(1));
    let titles: Vec<String> = fake.to(APPLE).into_iter().map(|m| m.title).collect();
    assert_eq!(titles, ["Est-ce bien vous ? · Entrée"]);
}

/// L'événement a duré 50 min pendant la coupure : son message vaut encore 20 min après.
#[test]
fn an_event_that_goes_on_keeps_its_message_useful() {
    let (push, fake, _dir) = rig("coupure-longue");
    push.subscribe(request(APPLE), "").unwrap();
    fake.cut(&[APPLE]);
    for n in 0..=10 {
        closed_in(&push, &nth(ENTRY, n * 5), HomeMode::Absent);
        push.advance(minutes(5));
    }
    push.advance(minutes(15));
    fake.cut(&[]);
    push.advance(minutes(1));
    assert_eq!(fake.to(APPLE).len(), 1);
}

#[test]
fn another_camera_is_tried_at_once_during_an_outage() {
    let (push, fake, _dir) = rig("coupure-camera");
    push.subscribe(request(APPLE), "").unwrap();
    fake.cut(&[APPLE]);
    closed_in(&push, &nth(BEDROOM, 0), HomeMode::Absent);
    push.advance(minutes(5));
    // Internet revient : la seconde caméra prévient sans attendre la minute suivante.
    fake.cut(&[]);
    closed_in(&push, &nth(ENTRY, 5), HomeMode::Absent);
    assert_eq!(fake.to(APPLE).len(), 2);
}

#[test]
fn something_worse_during_an_outage_replaces_what_was_waiting() {
    let (push, fake, _dir) = rig("coupure-pire");
    push.subscribe(request(APPLE), "").unwrap();
    fake.cut(&[APPLE]);
    let mut cat = nth(ENTRY, 0);
    cat.classes = vec![DetectedClass::Chat];
    closed_in(&push, &cat, HomeMode::Absent);
    closed_in(&push, &nth(ENTRY, 1), HomeMode::Absent);
    // Moins grave que ce qui attend : rien de plus.
    cat.id = "1800000120-7".into();
    cat.start += 120.0;
    cat.end += 120.0;
    closed_in(&push, &cat, HomeMode::Absent);
    fake.cut(&[]);
    push.advance(minutes(1));
    let got = fake.to(APPLE);
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].title, "Personne · Entrée");
}

#[test]
fn a_waiting_question_is_not_replaced_by_an_alert() {
    let (push, fake, _dir) = two_phones("coupure-question");
    fake.cut(&[APPLE]);
    let mut first = nth(ENTRY, 0);
    first.faces = passage_with("1800000000-0", &[Some("anna")]).faces;
    ask_in(&push, &first, HomeMode::Absent);
    // La suite : la même personne (rien de plus), puis un inconnu (une alerte de plus).
    let mut again = nth(ENTRY, 1);
    again.faces = first.faces.clone();
    ask_in(&push, &again, HomeMode::Absent);
    let mut unknown = nth(ENTRY, 2);
    unknown.faces = passage_with("1800000000-0", &[None]).faces;
    ask_in(&push, &unknown, HomeMode::Absent);
    fake.cut(&[]);
    push.advance(minutes(1));
    let titles: Vec<String> = fake.to(APPLE).into_iter().map(|m| m.title).collect();
    assert_eq!(titles.len(), 2, "{titles:?}");
    assert_eq!(titles[0], "Est-ce bien vous ? · Entrée");
}

#[test]
fn one_device_out_of_reach_does_not_hold_the_others() {
    let (push, fake, _dir) = two_phones("coupure-un");
    fake.cut(&[APPLE]);
    for n in 0..40 {
        push.notify(Category::Rules, rule_message());
        push.run_pending();
        assert_eq!(fake.to(GOOGLE).len(), n + 1, "tout de suite, une fois");
    }
    // Borné : les plus anciens sont abandonnés.
    assert_eq!(lock(&push.retries).len(), retry::PER_DEVICE);
    fake.cut(&[]);
    push.advance(minutes(1));
    assert_eq!(fake.to(APPLE).len(), retry::PER_DEVICE);
    assert_eq!(fake.to(GOOGLE).len(), 40);
}

/// Un essai vers un service muet dure jusqu'à 15 s : une série d'alertes ne l'attend pas à chaque fois.
#[test]
fn fresh_messages_leave_before_any_retry() {
    let (push, fake, _dir) = two_phones("coupure-ordre");
    fake.cut(&[APPLE]);
    push.notify(Category::Rules, rule_message());
    push.run_pending();
    fake.order.lock().unwrap().clear();
    for _ in 0..3 {
        push.notify(Category::Rules, rule_message());
    }
    push.run_pending();
    let order = fake.order.lock().unwrap().clone();
    assert_eq!(order, [GOOGLE, GOOGLE, GOOGLE, APPLE]);
}

/// Le premier message d'une panne essaie chaque appareil à son tour ; ensuite, l'appareil joignable
/// passe avant tous les autres.
#[test]
fn only_the_first_message_of_an_outage_waits_for_the_silent_devices() {
    let (push, fake, _dir) = rig("coupure-premier");
    let dead: Vec<String> = (0..4).map(|i| format!("{APPLE}{i}")).collect();
    for d in &dead {
        push.subscribe(request(d), "").unwrap();
    }
    push.subscribe(request(GOOGLE), "").unwrap();
    fake.cut(&dead.iter().map(String::as_str).collect::<Vec<_>>());
    for expected in [4, 0] {
        fake.order.lock().unwrap().clear();
        push.notify(Category::Rules, rule_message());
        push.run_pending();
        let order = fake.order.lock().unwrap().clone();
        assert_eq!(order.iter().position(|e| e == GOOGLE), Some(expected));
    }
}

fn titles(fake: &Fake, to: &str) -> Vec<String> {
    fake.to(to).into_iter().map(|m| m.title).collect()
}

/// Une porte, puis 3 caméras avec un événement toutes les 11 min (règle et détection) : la file déborde
/// de messages en double, aucune alerte ne se perd.
#[test]
fn an_older_alarm_is_not_pushed_out_by_twin_messages() {
    let (push, fake, _dir) = rig("pleine-doubles");
    push.subscribe(request(APPLE), "").unwrap();
    fake.cut(&[APPLE]);
    let titled = |t: &str| content::payload(&|s| s.to_string(), t, "x", "/app/".into(), None);
    push.notify(Category::Rules, titled("Alarme"));
    push.advance(minutes(1));
    for n in 0..6 {
        for camera in [ENTRY, BEDROOM, BEDROOM + 1] {
            let e = passage_at(camera, n as f64 * 660.0);
            rule_in(&push, &e, HomeMode::Absent);
            closed_in(&push, &e, HomeMode::Absent);
        }
        push.advance(minutes(if n < 5 { 11 } else { 1 }));
    }
    assert_eq!(lock(&push.retries).len(), retry::PER_DEVICE);
    fake.cut(&[]);
    push.advance(minutes(1));
    let got = titles(&fake, APPLE);
    assert_eq!(got.len(), 19, "{got:?}");
    assert_eq!(got[0], "Alarme");
}

/// Remis en tête après un essai raté, le message le plus complet reste ; son jumeau s'en va.
#[test]
fn a_full_queue_keeps_the_message_that_says_more() {
    let (push, fake, _dir) = rig("pleine-complet");
    push.subscribe(request(APPLE), "").unwrap();
    fake.cut(&[APPLE]);
    let mut cat = nth(ENTRY, 0);
    cat.classes = vec![DetectedClass::Chat];
    rule_in(&push, &cat, HomeMode::Absent);
    closed_in(&push, &nth(ENTRY, 1), HomeMode::Absent);
    push.advance(minutes(2));
    let other = content::payload(&|s| s.to_string(), "Autre", "x", "/app/".into(), None);
    for _ in 0..31 {
        push.notify(Category::Rules, other.clone());
    }
    push.run_pending();
    fake.cut(&[]);
    push.advance(minutes(2));
    let mut got = titles(&fake, APPLE);
    assert_eq!(got.len(), 32);
    got.retain(|t| t != "Autre");
    assert_eq!(got, ["Personne · Entrée"]);
}

/// Un message décoché, encore en file, ne fait pas jeter son jumeau quand la file déborde.
#[test]
fn a_full_queue_never_keeps_an_unwanted_message_instead_of_a_wanted_one() {
    let (push, fake, _dir) = rig("pleine-choix");
    let v = push.subscribe(request(APPLE), "").unwrap();
    // Le service demande d'attendre : aucun essai ne fait le tri entre-temps.
    *fake.retry_after.lock().unwrap() = Some(Duration::from_secs(600));
    fake.reply(&[Ok(503)]);
    push.notify(Category::Battery, rule_message());
    push.run_pending();
    rule_in(&push, &nth(ENTRY, 0), HomeMode::Absent);
    let no_rules = PushUpdateRequest {
        categories: Some(PushCategories {
            rules: false,
            ..PushCategories::default()
        }),
        label: None,
    };
    push.update(&v.id, no_rules).unwrap();
    closed_in(&push, &nth(ENTRY, 0), HomeMode::Absent);
    for _ in 0..40 {
        push.notify(Category::Battery, rule_message());
    }
    push.run_pending();
    push.advance(minutes(11));
    assert!(titles(&fake, APPLE).contains(&"Personne · Entrée".to_string()));
}

/// Un passage sans visage attend, un inconnu s'y ajoute, puis Anna est reconnue : sa question ne doit
/// pas faire taire l'alerte.
#[test]
fn a_question_does_not_hide_a_stranger_seen_before() {
    for (tag, first) in [("sans-visage", true), ("inconnu-seul", false)] {
        let (push, fake, _dir) = two_phones(&format!("inconnu-{tag}"));
        fake.cut(&[APPLE]);
        if first {
            ask_in(&push, &nth(ENTRY, 0), HomeMode::Absent);
        }
        let mut unknown = nth(ENTRY, 1);
        unknown.faces = passage_with("1800000000-0", &[None]).faces;
        ask_in(&push, &unknown, HomeMode::Absent);
        let mut anna = nth(ENTRY, 2);
        anna.faces = passage_with("1800000000-0", &[Some("anna")]).faces;
        ask_in(&push, &anna, HomeMode::Absent);
        fake.cut(&[]);
        push.advance(minutes(2));
        let got = titles(&fake, APPLE);
        assert_eq!(got.len(), 2, "{tag} : {got:?}");
        assert!(got.contains(&"Est-ce bien vous ? · Entrée".to_string()));
    }
}

#[test]
fn an_alarm_is_not_pushed_out_by_less_urgent_messages() {
    let (push, fake, _dir) = rig("coupure-pleine");
    push.subscribe(request(APPLE), "").unwrap();
    fake.cut(&[APPLE]);
    push.notify(Category::Rules, rule_message());
    for _ in 0..50 {
        push.notify(Category::Unreachable, rule_message());
        push.run_pending();
    }
    fake.cut(&[]);
    push.advance(minutes(1));
    let urgent = |r: &&PushRequest| r.urgency == "high";
    assert_eq!(fake.delivered().iter().filter(urgent).count(), 1);
}

#[test]
fn a_choice_changed_during_the_wait_is_respected() {
    let (push, fake, _dir) = rig("coupure-choix");
    let v = push.subscribe(request(APPLE), "").unwrap();
    fake.cut(&[APPLE]);
    push.notify(Category::Rules, rule_message());
    push.notify(Category::Battery, rule_message());
    push.run_pending();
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
    fake.cut(&[]);
    push.advance(minutes(1));
    assert_eq!(fake.to(APPLE).len(), 1);
    // Notifications coupées pendant l'attente : rien ne part.
    fake.cut(&[APPLE]);
    push.notify(Category::Battery, rule_message());
    push.run_pending();
    push.set_enabled(false).unwrap();
    fake.cut(&[]);
    push.advance(minutes(1));
    assert_eq!(fake.to(APPLE).len(), 1);
}

fn from(connection_id: &str) -> links::Origin<'_> {
    links::Origin {
        connection_id,
        epoch: 0,
    }
}

/// Un message attend le réseau, et l'appareil cesse de recevoir entre-temps : rien ne part pour lui au
/// retour du réseau. L'autre appareil, lui, reçoit le sien.
#[test]
fn a_device_cut_during_the_wait_receives_nothing_afterwards() {
    type Cut = fn(&Push, &str, &std::path::Path);
    let ways: [(&str, Cut); 6] = [
        ("connexion", |p, _, _| {
            assert_eq!(p.drop_connection(Some("lea"), "tel-1", &[]), Ok(1));
        }),
        ("disque-plein", |p, _, dir| {
            use std::os::unix::fs::PermissionsExt;
            let server = dir.join(crate::persistence::SERVER_DIR);
            let mode = |m| {
                std::fs::set_permissions(&server, std::fs::Permissions::from_mode(m)).unwrap();
            };
            mode(0o500);
            let cut = p.drop_connection(Some("lea"), "tel-1", &[]);
            mode(0o700);
            assert_eq!(cut, Err(PushError::Storage));
            assert_eq!(p.status().subscriptions.len(), 2, "encore sur le disque");
        }),
        ("retrait", |p, id, _| p.remove(id).unwrap()),
        ("session-finie", |p, _, _| {
            p.set_link_filter(Arc::new(|user, _| match user {
                "lea" => Link::Dead,
                _ => Link::Alive,
            }));
        }),
        ("compte-desactive", |p, _, _| {
            p.set_link_filter(Arc::new(|user, _| match user {
                "lea" => Link::Paused,
                _ => Link::Alive,
            }));
        }),
        // Le même navigateur passe à une autre personne, sans que Léa se déconnecte.
        ("autre-personne", |p, id, _| {
            let v = p.subscribe_from("max", from("tel-1"), request(APPLE), "");
            assert_eq!(v.unwrap().id, id);
        }),
    ];
    for (tag, cut) in ways {
        let (push, fake, dir) = rig(&format!("coupe-{tag}"));
        push.set_link_filter(Arc::new(|_, _| Link::Alive));
        let phone = push
            .subscribe_from("lea", from("tel-1"), request(APPLE), "")
            .unwrap();
        push.subscribe_from("adam", from("tel-2"), request(GOOGLE), "")
            .unwrap();
        fake.cut(&[APPLE, GOOGLE]);
        push.notify(Category::Rules, rule_message());
        push.send_test(&phone.id).unwrap();
        push.run_pending();
        assert_eq!(lock(&push.retries).len(), 3, "{tag}");
        cut(&push, &phone.id, &dir);
        fake.cut(&[]);
        push.advance(minutes(2));
        assert!(fake.to(APPLE).is_empty(), "{tag}");
        assert_eq!(fake.to(GOOGLE).len(), 1, "{tag}");
        assert_eq!(lock(&push.retries).len(), 0, "{tag}");
        // La nouvelle personne reçoit la suite.
        push.notify(Category::Rules, rule_message());
        push.run_pending();
        let after = usize::from(tag == "autre-personne");
        assert_eq!(fake.to(APPLE).len(), after, "{tag}");
    }
}

/// « Ouvrez Ostal… » attend le réseau comme les autres : une seule fois, sans heure devant, et plus du
/// tout si l'app a été ouverte entre-temps.
#[test]
fn the_reminder_waits_for_the_network_once_and_is_dropped_when_the_app_is_opened() {
    let (push, fake, _dir) = rig("rappel-coupure");
    push.set_link_filter(Arc::new(|_, _| Link::Alive));
    push.subscribe_for("lea", request(APPLE), "").unwrap();
    push.subscribe_for("adam", request(GOOGLE), "").unwrap();
    lock(&push.stored).unlinked_until = Some(now_unix() - 1.0);
    fake.cut(&[APPLE, GOOGLE]);
    for _ in 0..4 {
        push.sweep_links();
        push.run_pending();
        push.advance(minutes(61));
    }
    assert_eq!(lock(&push.retries).len(), 2, "un par appareil");
    assert_eq!(push.status().subscriptions.len(), 2, "pas prévenus : là");
    // Adam ouvre l'app.
    push.subscribe_from("adam", from("ipad-1"), request(GOOGLE), "")
        .unwrap();
    fake.cut(&[]);
    push.advance(minutes(2));
    assert!(fake.to(GOOGLE).is_empty());
    let told = fake.to(APPLE);
    assert_eq!(told.len(), 1);
    assert_eq!(told[0].body, content::reopen_message().body);
    let sent = &fake.delivered()[0];
    assert_eq!(sent.urgency, "normal");
    assert!(sent.ttl_s > 4 * 86_400, "{}", sent.ttl_s);
    // Prévenu : compté à partir de la réception, et jamais deux fois.
    push.sweep_links();
    push.advance(minutes(61));
    push.sweep_links();
    push.run_pending();
    assert_eq!((fake.count(), push.status().subscriptions.len()), (1, 2));
}

/// Avec le vrai fil : il se réveille seul pour le nouvel essai, et l'arrêt n'attend pas.
#[test]
fn the_worker_retries_by_itself_and_stops_at_once() {
    let dir = temp("coupure-fil");
    let push = Arc::new(Push::new(&dir, false));
    let fake = Arc::new(Fake::default());
    push.set_transport(fake.clone());
    push.set_first_retry(Duration::from_millis(5));
    push.subscribe(request(APPLE), "").unwrap();
    let wait = |done: &dyn Fn() -> bool| {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !done() {
            assert!(Instant::now() < deadline, "le fil n'a rien fait");
            std::thread::sleep(Duration::from_millis(2));
        }
    };
    fake.reply(&[Err(true), Err(true)]);
    push.notify(Category::Rules, rule_message());
    wait(&|| fake.count() == 3);
    // Un message attend une minute : l'arrêt l'abandonne sans attendre.
    push.set_first_retry(minutes(1));
    fake.cut(&[APPLE]);
    push.notify(Category::Rules, rule_message());
    wait(&|| lock(&push.retries).len() == 1);
    let before = Instant::now();
    push.shutdown();
    assert!(before.elapsed() < Duration::from_secs(1));
    assert_eq!(lock(&push.retries).len(), 0);
    // Le fil est fini : il ne tient plus la file.
    wait(&|| Arc::strong_count(&push.shared) == 1);
}

#[test]
fn the_time_is_added_once_and_the_text_stays_short() {
    use chrono::TimeZone as _;
    let at = |d, h, m| {
        let t = chrono::Local.with_ymd_and_hms(2026, 6, d, h, m, 0).unwrap();
        t.timestamp() as f64
    };
    let message =
        |body: &str| content::payload(&|s| s.to_string(), "T", body, "/app/".into(), None);
    let late = |body: &str, now| content::delayed(&message(body), at(10, 14, 5), now).body;
    let now = at(10, 14, 40);
    assert_eq!(late("Un livreur.", now), "À 14:05 : Un livreur.");
    let said = "Passage détecté à 14:05.";
    assert_eq!(late(said, now), said);
    assert_eq!(late("Pile.", at(11, 9, 0)), "Le 10/06 à 14:05 : Pile.");
    let long = late(&"a".repeat(500), now);
    assert_eq!(long.chars().count(), content::BODY_MAX);
}

#[test]
fn network_failures_are_told_apart_from_the_others() {
    // Hôte introuvable, connexion refusée, délai dépassé, page de la box, connexion coupée.
    for code in [6, 7, 28, 60, 52, 56] {
        assert!(transport::is_network_failure(Some(code)), "{code}");
    }
    // Mauvaise option, configuration illisible, tué.
    for code in [Some(2), Some(26), None] {
        assert!(!transport::is_network_failure(code), "{code:?}");
    }
    // Disque plein, processus impossible à lancer : cela peut passer.
    let full = std::io::Error::from(std::io::ErrorKind::StorageFull);
    assert!(transport::mac_failure("fichier temporaire", &full).retryable);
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
    reloaded.run_pending();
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
    assert_eq!(p.title, "Un appareil ne répond plus");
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

/// `node` ne répond plus depuis `ago` secondes.
fn fell(push: &Arc<Push>, node: u64, name: &str, now: Instant, ago: u64) {
    push.observe(&node_down(node), Some(name), true);
    lock(&push.outages)
        .get_mut(&Faulty::Device(node))
        .unwrap()
        .since = now - Duration::from_secs(ago);
}

fn node_down(node_id: u64) -> Event {
    Event::Status {
        node_id,
        status: NodeStatus::Unreachable {
            error: "délai".into(),
            retry_in_s: 30,
        },
    }
}

fn node_back(node_id: u64) -> Event {
    Event::Status {
        node_id,
        status: NodeStatus::Online,
    }
}

/// Un instant assez loin du démarrage de la machine pour en retrancher des minutes.
fn later() -> Instant {
    Instant::now() + minutes(60)
}

/// Le routeur s'arrête : chaque appareil n'est vu injoignable qu'à la fin de son propre silence.
#[test]
fn a_common_outage_makes_one_message() {
    let (push, fake, _dir) = rig("panne-commune");
    push.subscribe(request(APPLE), "").unwrap();
    let now = later();
    for n in 0..6 {
        fell(&push, n, &format!("Prise {n}"), now, 570 - 60 * n);
    }
    let tick = |s| {
        push.check_outages(now + Duration::from_secs(s), UNREACHABLE_AFTER);
        push.run_pending();
        fake.count()
    };
    assert_eq!(tick(0), 0, "pas avant 10 minutes");
    assert_eq!(tick(30), 1);
    let got = fake.last();
    assert_eq!(got.title, "Des appareils ne répondent plus");
    assert_eq!(
        got.body,
        "6 appareils ne répondent plus : Prise 0, Prise 1, Prise 2, Prise 3 et 2 autres."
    );
    for s in (60..=600).step_by(30) {
        assert_eq!(tick(s), 1, "déjà dit");
    }
    // Un capteur à pile, vu bien plus tard : seul.
    fell(&push, 9, "Capteur", now, 0);
    assert_eq!(tick(600), 2);
    assert_eq!(
        fake.last().body,
        "Capteur ne répond plus depuis 10 minutes."
    );
}

#[test]
fn an_isolated_outage_is_not_held_and_a_returned_device_is_not_named() {
    let (push, fake, _dir) = rig("panne-isolee");
    push.subscribe(request(APPLE), "").unwrap();
    let now = later();
    // Une panne toute récente n'est pas du même message, et ne le retient pas.
    fell(&push, 1, "Four", now, 600);
    fell(&push, 2, "Lampe", now, 180);
    push.check_outages(now, UNREACHABLE_AFTER);
    push.run_pending();
    assert_eq!(fake.count(), 1);
    assert_eq!(fake.last().body, "Four ne répond plus depuis 10 minutes.");
    push.observe(&node_back(2), None, true);
    // Trois pannes en file ; une finit avant l'envoi.
    fell(&push, 3, "Volet", now, 600);
    fell(&push, 4, "Radiateur", now, 540);
    fell(&push, 5, "Prise", now, 300);
    push.check_outages(now, UNREACHABLE_AFTER);
    push.observe(&node_back(4), None, true);
    push.run_pending();
    assert_eq!(fake.count(), 2);
    assert_eq!(
        fake.last().body,
        "2 appareils ne répondent plus : Volet, Prise."
    );
    // Tous reviennent avant l'envoi : rien.
    fell(&push, 6, "Store", now, 600);
    fell(&push, 7, "Lampadaire", now, 400);
    push.check_outages(now, UNREACHABLE_AFTER);
    push.observe(&node_back(6), None, true);
    push.observe(&node_back(7), None, true);
    push.run_pending();
    assert_eq!(fake.count(), 2);
}

type Cameras = Arc<Mutex<Vec<CameraWatch>>>;

fn cameras(push: &Push) -> Cameras {
    let list = Cameras::default();
    let source = list.clone();
    push.set_camera_source(Arc::new(move || Some(lock(&source).clone())));
    list
}

fn camera(id: u64, name: &str, watched: bool, down_since: Option<u64>) -> CameraWatch {
    CameraWatch {
        id,
        name: name.into(),
        watched,
        status: match down_since {
            Some(since) => CameraStatus::Unreachable {
                problem: protocol::wire::CameraProblem::Unreachable,
                detail: None,
                since: Some(since),
            },
            None => CameraStatus::Online,
        },
    }
}

#[test]
fn a_camera_that_stops_watching_is_announced_once_until_it_really_returns() {
    let (push, fake, _dir) = rig("panne-camera");
    push.subscribe(request(APPLE), "").unwrap();
    let list = cameras(&push);
    let now = later();
    let tick = |m: u64| {
        push.check_outages(now + minutes(m), UNREACHABLE_AFTER);
        push.run_pending();
    };
    let set = |c: CameraWatch| *lock(&list) = vec![c];
    set(camera(7, "Entrée", true, Some(100)));
    tick(0);
    tick(9);
    assert_eq!(fake.count(), 0, "pas avant 10 minutes");
    tick(10);
    tick(20);
    assert_eq!(fake.count(), 1);
    let got = fake.last();
    assert_eq!(got.title, "Une caméra ne répond plus");
    assert_eq!(
        got.body,
        "La caméra Entrée ne répond plus depuis 10 minutes : elle ne surveille plus."
    );
    assert_eq!(fake.delivered()[0].ttl_s, 6 * 3600);
    // Le mode change deux fois, elle est toujours en panne : déjà dit.
    set(camera(7, "Entrée", false, Some(100)));
    tick(21);
    set(camera(7, "Entrée", true, Some(100)));
    tick(22);
    tick(40);
    assert_eq!(fake.count(), 1);
    // Revenue, puis de nouveau en panne.
    set(camera(7, "Entrée", true, None));
    tick(41);
    set(camera(7, "Entrée", true, Some(200)));
    tick(42);
    tick(52);
    assert_eq!(fake.count(), 2);
    // Même chose, trop vite pour qu'un tour la voie revenue.
    set(camera(7, "Entrée", true, Some(300)));
    tick(53);
    tick(62);
    assert_eq!(fake.count(), 2);
    tick(63);
    assert_eq!(fake.count(), 3);
}

#[test]
fn a_camera_that_does_not_have_to_watch_is_never_announced() {
    let (push, fake, _dir) = rig("camera-sans-alerte");
    push.subscribe(request(APPLE), "").unwrap();
    let list = cameras(&push);
    let now = later();
    let tick = |m: u64| {
        push.check_outages(now + minutes(m), UNREACHABLE_AFTER);
        push.run_pending();
    };
    let unknown = CameraWatch {
        status: CameraStatus::Unknown,
        ..camera(1, "Pas encore essayée", true, None)
    };
    *lock(&list) = vec![unknown, camera(2, "Éteinte", false, Some(100))];
    for m in [0, 11, 22] {
        tick(m);
    }
    assert_eq!(fake.count(), 0);
    // Les 10 minutes comptent à partir du moment où elle doit surveiller.
    *lock(&list) = vec![camera(2, "Jardin", true, Some(100))];
    tick(30);
    tick(39);
    // Éteinte juste avant.
    *lock(&list) = vec![camera(2, "Jardin", false, Some(100))];
    tick(40);
    *lock(&list) = vec![camera(2, "Jardin", true, Some(100))];
    tick(41);
    tick(50);
    assert_eq!(fake.count(), 0);
    // Le message attend le réseau quand la caméra est éteinte par le mode : il ne part pas, et
    // l'annonce reste à faire.
    fake.cut(&[APPLE]);
    tick(51);
    assert_eq!(lock(&push.retries).len(), 1);
    *lock(&list) = vec![camera(2, "Jardin", false, Some(100))];
    fake.cut(&[]);
    push.advance(minutes(2));
    assert_eq!(fake.count(), 0);
    *lock(&list) = vec![camera(2, "Jardin", true, Some(100))];
    tick(60);
    tick(70);
    assert_eq!(fake.count(), 1);
    // Supprimée : plus de panne.
    lock(&list).clear();
    tick(71);
    assert!(lock(&push.outages).is_empty());
}

#[test]
fn cameras_and_devices_share_one_message_that_says_who_no_longer_watches() {
    let (push, fake, _dir) = rig("panne-mixte");
    push.subscribe(request(APPLE), "").unwrap();
    let list = cameras(&push);
    let now = later();
    // Le même numéro qu'un appareil ponté : deux pannes distinctes.
    *lock(&list) = vec![camera(1, "Entrée", true, Some(100))];
    fell(&push, 1, "Prise", now, 0);
    push.check_outages(now, UNREACHABLE_AFTER);
    push.check_outages(now + minutes(10), UNREACHABLE_AFTER);
    fake.cut(&[APPLE]);
    push.run_pending();
    fake.cut(&[]);
    push.advance(Duration::from_secs(5));
    assert_eq!(fake.count(), 1);
    assert_eq!(
        fake.last().body,
        "2 appareils ne répondent plus : caméra Entrée, Prise. La caméra ne surveille plus."
    );
    // La caméra revient pendant l'attente, entre deux tours du fil.
    push.observe(&node_back(1), None, true);
    *lock(&list) = vec![camera(1, "Entrée", true, None)];
    push.check_outages(now + minutes(11), UNREACHABLE_AFTER);
    *lock(&list) = vec![camera(1, "Entrée", true, Some(200))];
    push.check_outages(now + minutes(20), UNREACHABLE_AFTER);
    push.check_outages(now + minutes(30), UNREACHABLE_AFTER);
    *lock(&list) = vec![camera(1, "Entrée", true, None)];
    push.run_pending();
    assert_eq!(fake.count(), 1);
}

/// Personne n'a pu recevoir l'annonce (7 h sans Internet, refus, catégorie décochée) : elle est refaite,
/// et une seule fois dès qu'un téléphone l'a reçue.
#[test]
fn an_outage_nobody_was_told_about_is_announced_again() {
    for (case, camera_down) in [
        ("temoin", true),
        ("7h", true),
        ("7h", false),
        ("403", true),
        ("403", false),
        ("decochee", true),
        ("decochee", false),
    ] {
        let (push, fake, _dir) = rig(&format!("jamais-dit-{case}-{camera_down}"));
        let v = push.subscribe(request(APPLE), "").unwrap();
        let wants = |unreachable| {
            let categories = PushCategories {
                unreachable,
                ..PushCategories::default()
            };
            let request = PushUpdateRequest {
                categories: Some(categories),
                label: None,
            };
            push.update(&v.id, request).unwrap();
        };
        let list = cameras(&push);
        if camera_down {
            *lock(&list) = vec![camera(7, "Entrée", true, Some(100))];
        } else {
            push.observe(&node_down(7), Some("Prise"), true);
        }
        let tick = || {
            push.check_outages(push.now().mono, UNREACHABLE_AFTER);
            push.run_pending();
        };
        tick();
        match case {
            "7h" => fake.cut(&[APPLE]),
            "403" => fake.reply(&[Ok(403)]),
            "decochee" => wants(false),
            _ => {}
        }
        push.advance(minutes(10));
        for _ in 0..14 {
            tick();
            push.advance(minutes(30));
        }
        tick();
        // Le refus compte comme un envoi pour le faux service.
        let before = fake.count();
        let expected = match case {
            "temoin" => 1,
            "403" => 2,
            _ => 0,
        };
        assert_eq!(before, expected, "{case} {camera_down}");
        fake.cut(&[]);
        wants(true);
        if case == "decochee" {
            tick();
            assert_eq!(fake.count(), 1, "dès que la catégorie est cochée");
        }
        for _ in 0..48 {
            push.advance(minutes(30));
            tick();
        }
        let total = if case == "403" { 2 } else { 1 };
        assert_eq!(fake.count(), total, "{case} {camera_down}");
    }
}

/// Un service qui refuse toujours : une annonce par heure au plus.
#[test]
fn an_outage_always_refused_is_not_announced_in_a_loop() {
    let (push, fake, _dir) = rig("toujours-403");
    push.subscribe(request(APPLE), "").unwrap();
    fake.reply(&[Ok(403); 100]);
    push.observe(&node_down(7), Some("Prise"), true);
    push.advance(minutes(10));
    for _ in 0..(5 * 60) {
        push.check_outages(push.now().mono, UNREACHABLE_AFTER);
        push.advance(minutes(1));
    }
    assert_eq!(fake.count(), 5);
    assert_eq!(fake.last().body, "Prise ne répond plus depuis 4 heures.");
}

/// Deux téléphones, dont un muet ; Absent, Présent, Absent : le premier n'est prévenu qu'une fois.
#[test]
fn a_phone_already_told_is_not_told_again_when_the_mode_changes() {
    for mute in [false, true] {
        let (push, fake, _dir) = two_phones(&format!("deja-dit-{mute}"));
        let list = cameras(&push);
        let now = later();
        let tick = |m: u64, watched| {
            *lock(&list) = vec![camera(7, "Entrée", watched, Some(100))];
            push.check_outages(now + minutes(m), UNREACHABLE_AFTER);
            push.run_pending();
        };
        if mute {
            fake.cut(&[GOOGLE]);
        }
        tick(0, true);
        tick(10, true);
        assert_eq!(fake.to(APPLE).len(), 1);
        tick(11, false);
        // Le message du muet n'est plus vrai : la caméra n'a plus à surveiller.
        assert_eq!(lock(&push.retries).len(), 0);
        for m in [12, 22, 90, 200] {
            tick(m, true);
        }
        assert_eq!(fake.to(APPLE).len(), 1, "muet={mute}");
    }
}

/// Une adresse modifiée remet la caméra à « pas encore essayée » : la panne d'avant ne s'annonce plus.
#[test]
fn an_edited_camera_starts_over() {
    let (push, fake, _dir) = rig("camera-modifiee");
    push.subscribe(request(APPLE), "").unwrap();
    let list = cameras(&push);
    let now = later();
    let tick = |m: u64, c: CameraWatch| {
        *lock(&list) = vec![c];
        push.check_outages(now + minutes(m), UNREACHABLE_AFTER);
        push.run_pending();
        fake.count()
    };
    let down = |since| camera(7, "Entrée", true, Some(since));
    let unknown = CameraWatch {
        status: CameraStatus::Unknown,
        ..down(0)
    };
    tick(0, down(100));
    assert_eq!(tick(10, unknown), 0);
    assert_eq!(tick(11, down(700)), 0);
    assert_eq!(tick(20, down(700)), 0);
    assert_eq!(tick(21, down(700)), 1);
}

/// Une caméra qui répond mais refuse ne « répond » pas moins : le texte dit ce qui est vrai.
#[test]
fn a_camera_that_refuses_is_not_said_silent() {
    use CameraProblem::*;
    let text = |problems: &[Option<CameraProblem>]| {
        let down: Vec<_> = problems
            .iter()
            .map(|camera| content::Unreachable {
                name: Some("Entrée"),
                camera: *camera,
                minutes: 10,
            })
            .collect();
        content::unreachable(&|s| s.to_string(), &down).body
    };
    for (problem, says) in [
        (Unreachable, "ne répond plus"),
        (Unauthorized, "refuse la connexion"),
        (NotFound, "refuse la connexion"),
        (Protocol, "ne donne plus d'image"),
        (Failed, "ne donne plus d'image"),
    ] {
        assert_eq!(
            text(&[Some(problem)]),
            format!("La caméra Entrée {says} depuis 10 minutes : elle ne surveille plus.")
        );
    }
    assert_eq!(
        text(&[None, Some(Unauthorized)]),
        "2 appareils ne sont plus accessibles : caméra Entrée, Entrée. La caméra ne surveille plus."
    );
    // La cause vient bien du suivi de la caméra ; le titre ne dit « ne répond plus » que si c'est vrai.
    let (push, fake, _dir) = rig("camera-refuse");
    push.subscribe(request(APPLE), "").unwrap();
    let list = cameras(&push);
    let mut refusing = camera(7, "Entrée", true, Some(100));
    refusing.status = CameraStatus::Unreachable {
        problem: Unauthorized,
        detail: Some("détail".into()),
        since: Some(100),
    };
    *lock(&list) = vec![refusing];
    let now = later();
    push.check_outages(now, UNREACHABLE_AFTER);
    push.check_outages(now + minutes(10), UNREACHABLE_AFTER);
    push.run_pending();
    assert!(fake.last().body.contains("refuse la connexion"));
    assert_eq!(fake.last().title, "Une caméra ne surveille plus");
}

#[test]
fn a_grouped_outage_text_always_fits() {
    let long = "Un nom de caméra vraiment très long, presque une phrase";
    let down = |camera: bool, name| content::Unreachable {
        name,
        camera: camera.then_some(CameraProblem::Unreachable),
        minutes: 10,
    };
    let text = |down: &[content::Unreachable<'_>]| content::unreachable(&|s| s.to_string(), down);
    let mut many: Vec<_> = (0..12).map(|_| down(true, Some(long))).collect();
    many.extend((0..90).map(|_| down(false, Some(long))));
    // La tournure la plus longue.
    many[0].camera = Some(CameraProblem::Failed);
    let late = content::delayed(&text(&many), 1_700_000_000.0, 1_800_000_000.0);
    assert!(
        late.body
            .ends_with(" et 98 autres. Les 12 caméras ne surveillent plus."),
        "{}",
        late.body
    );
    let cams = text(&[down(true, Some("Entrée")), down(true, Some("Jardin"))]);
    assert_eq!(cams.title, "Des caméras ne répondent plus");
    assert_eq!(
        cams.body,
        "2 caméras ne répondent plus : Entrée, Jardin. Elles ne surveillent plus."
    );
    let nameless = text(&[down(false, None), down(false, None)]);
    assert_eq!(nameless.body, "2 appareils ne répondent plus.");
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
