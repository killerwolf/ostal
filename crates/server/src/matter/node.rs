//! Supervision d'un nœud : connexion CASE, lecture de sa description,
//! souscription (ou interrogation) aux mesures, et reconnexion automatique.
//!
//! Chaque nœud a sa propre tâche ; toutes les attentes réseau sont bornées par
//! un délai pour qu'un appareil endormi ou disparu ne bloque jamais rien.
//!
//! Un nœud « pont » (type Aggregator, ex. Somfy TaHoma) expose plusieurs appareils,
//! un par endpoint portant Bridged Device Basic Information. Chacun a son propre
//! identifiant ; une seule session et une seule souscription servent pour tous.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use matc::controller::Connection;
use matc::messages::{Message, ProtocolMessageHeader as Ph};
use tokio::sync::Notify;
use tokio::time::timeout;

use super::convert::{
    battery_low_from_tlv, battery_percent_from_tlv, cover_motion_from_tlv,
    cover_open_percent_from_tlv, energy_kwh_from_tlv, humidity_from_tlv, open_from_tlv,
    power_w_from_tlv, temperature_from_tlv,
};
use super::tlv::{decode, parse_report_data, parse_subscribe_response_max_interval, Value};
use super::{Ctx, Interview};
use crate::events::{now_unix, Event, MeasureKind, NodeStatus, ReportingMode, StateKind};
use crate::persistence::{StoredBridgedDevice, StoredNode, TrackedEndpoints, INTERVIEW_VERSION};

const CLUSTER_ON_OFF: u32 = 0x0006;
const CLUSTER_DESCRIPTOR: u32 = 0x001D;
const CLUSTER_BASIC_INFORMATION: u32 = 0x0028;
const CLUSTER_POWER_SOURCE: u32 = 0x002F;
const CLUSTER_OPERATIONAL_CREDENTIALS: u32 = 0x003E;
const CLUSTER_BRIDGED_BASIC: u32 = 0x0039;
const CLUSTER_BOOLEAN_STATE: u32 = 0x0045;
const CLUSTER_ELECTRICAL_POWER: u32 = 0x0090;
const CLUSTER_ELECTRICAL_ENERGY: u32 = 0x0091;
pub(crate) const CLUSTER_WINDOW_COVERING: u32 = 0x0102;
const CLUSTER_ILLUMINANCE: u32 = 0x0400;
const CLUSTER_TEMPERATURE: u32 = 0x0402;
const CLUSTER_PRESSURE: u32 = 0x0403;
const CLUSTER_HUMIDITY: u32 = 0x0405;

const ATTR_MEASURED_VALUE: u32 = 0x0000;
const ATTR_ON_OFF: u32 = 0x0000;
const ATTR_STATE_VALUE: u32 = 0x0000;
const ATTR_BAT_PERCENT_REMAINING: u32 = 0x000C;
const ATTR_BAT_CHARGE_LEVEL: u32 = 0x000E;
const ATTR_ACTIVE_POWER: u32 = 0x0008;
const ATTR_CUMULATIVE_ENERGY_IMPORTED: u32 = 0x0001;
/// Bridged Device Basic Information / Reachable.
const ATTR_REACHABLE: u32 = 0x0011;
/// Window Covering / OperationalStatus et CurrentPositionLiftPercent100ths.
const ATTR_COVER_OPERATIONAL_STATUS: u32 = 0x000A;
const ATTR_COVER_CURRENT_LIFT: u32 = 0x000E;
const ATTR_FEATURE_MAP: u32 = 0xFFFC;
/// Operational Credentials / Fabrics.
const ATTR_FABRICS: u32 = 0x0001;
/// Power Source : bit « BAT » de la FeatureMap (alimentation par pile).
const POWER_SOURCE_FEATURE_BATTERY: u64 = 0x2;
/// Window Covering : bit « PA_LF » (Position Aware Lift) de la FeatureMap.
const COVER_FEATURE_POSITION_AWARE_LIFT: u64 = 0x4;
/// Type d'appareil « Aggregator » : le nœud est un pont.
const DEVICE_TYPE_AGGREGATOR: u64 = 0x000E;

/// Bornes demandées pour la souscription (MinInterval plancher, MaxInterval plafond) :
/// - plafond : 900 s (un rapport de vie toutes les 15 min) pour un nœud sur pile,
///   300 s (5 min) sur secteur ou si l'alimentation est inconnue ;
/// - plancher : 60 s si tous les attributs suivis sont des mesures lentes
///   (`SLOW_CLUSTERS`), 10 s dès qu'un attribut est réactif ou non classé.
///
/// L'appareil peut négocier un MaxInterval plus long ; `listen` suit la valeur renvoyée.
const SUB_MIN_FLOOR_FAST_S: u16 = 10;
const SUB_MIN_FLOOR_SLOW_S: u16 = 60;
const SUB_MAX_CEILING_MAINS_S: u16 = 300;
const SUB_MAX_CEILING_BATTERY_S: u16 = 900;

/// Clusters de mesures lentes (liste blanche) : température, humidité relative,
/// pression, éclairement, Power Source (niveau de pile). Tout le reste est réactif.
const SLOW_CLUSTERS: [u32; 5] = [
    CLUSTER_TEMPERATURE,
    CLUSTER_HUMIDITY,
    CLUSTER_PRESSURE,
    CLUSTER_ILLUMINANCE,
    CLUSTER_POWER_SOURCE,
];

/// (plancher, plafond) en secondes pour la souscription d'un nœud.
fn subscription_bounds(on_battery: bool, paths: &[(u16, u32, u32)]) -> (u16, u16) {
    let slow = !paths.is_empty() && paths.iter().all(|(_, c, _)| SLOW_CLUSTERS.contains(c));
    let floor = if slow {
        SUB_MIN_FLOOR_SLOW_S
    } else {
        SUB_MIN_FLOOR_FAST_S
    };
    let ceiling = if on_battery {
        SUB_MAX_CEILING_BATTERY_S
    } else {
        SUB_MAX_CEILING_MAINS_S
    };
    (floor, ceiling)
}

/// Délai d'une requête simple. Un appareil « sleepy » répond en quelques
/// secondes à quelques dizaines ; matc (copie locale) retransmet pendant 45 s.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(150);
const POLL_EVERY: Duration = Duration::from_secs(30);
const LIVENESS_EVERY: Duration = Duration::from_secs(60);
/// Nom du contrôleur écrit comme étiquette de fabric sur chaque appareil : l'écran « Services
/// connectés » d'Apple Maison l'affiche à côté du numéro de fabricant brut. Limite Matter :
/// 32 caractères.
pub(crate) const ETIQUETTE_FABRIC_SERVEUR: &str = "Ostal Server";
const _: () = assert!(ETIQUETTE_FABRIC_SERVEUR.len() <= 32);
/// Attente avant de toucher à l'étiquette, une fois la souscription établie : la session
/// s'installe d'abord.
const FABRIC_LABEL_DELAY: Duration = Duration::from_secs(10);
/// Nombre maximal d'essais (lecture puis écriture) par appareil et par processus. Sont retentés :
/// entrée introuvable, lecture en échec, réponse illisible, échec de transport ou de délai.
const FABRIC_LABEL_MAX_ATTEMPTS: u32 = 3;
/// Délai total (lecture puis écriture) de l'étiquette ; au-delà, on y renonce jusqu'à la
/// prochaine connexion.
const FABRIC_LABEL_TIMEOUT: Duration = Duration::from_secs(90);
const RETRY_MIN: u64 = 5;
const RETRY_MAX: u64 = 120;

pub(crate) async fn supervise(
    ctx: Arc<Ctx>,
    node_id: u64,
    wake: Arc<Notify>,
    initial: Option<Connection>,
) {
    let mut pending = initial;
    let mut retry = RETRY_MIN;
    let mut failed = false;
    loop {
        let conn = match pending.take() {
            Some(c) => c,
            None => {
                status(&ctx, node_id, NodeStatus::Connecting);
                match timeout(CONNECT_TIMEOUT, connect(&ctx, node_id)).await {
                    Ok(Ok(c)) => c,
                    Ok(Err(e)) => {
                        failed = true;
                        wait_retry(&ctx, node_id, &wake, format!("{e:#}"), &mut retry).await;
                        continue;
                    }
                    Err(_) => {
                        failed = true;
                        wait_retry(
                            &ctx,
                            node_id,
                            &wake,
                            "délai de connexion dépassé".into(),
                            &mut retry,
                        )
                        .await;
                        continue;
                    }
                }
            }
        };
        // Tant que l'appareil n'est pas décrit, une session ouverte ne suffit pas : l'attente entre deux
        // descriptions ratées s'allonge, pour ne pas vider la pile d'un capteur.
        if ctx.node(node_id).is_some_and(|n| n.interviewed) {
            retry = RETRY_MIN;
        }
        if std::mem::take(&mut failed) {
            ctx.reconnected.notify_waiters();
        }
        status(&ctx, node_id, NodeStatus::Online);
        seen(&ctx, node_id);

        // Connexion partagée avec les automatisations (commandes envoyées pendant l'écoute).
        let conn = Arc::new(conn);
        ctx.set_connection(node_id, Some(conn.clone()));
        let err = match run_session(&ctx, node_id, &conn).await {
            Ok(()) => anyhow!("session terminée"),
            Err(e) => e,
        };
        ctx.set_connection(node_id, None);
        log::info!("nœud {node_id:016X} : {err:#}");
        wait_retry(&ctx, node_id, &wake, format!("{err:#}"), &mut retry).await;
    }
}

async fn wait_retry(ctx: &Ctx, node_id: u64, wake: &Notify, error: String, retry: &mut u64) {
    status(
        ctx,
        node_id,
        NodeStatus::Unreachable {
            error,
            retry_in_s: *retry,
        },
    );
    tokio::select! {
        _ = tokio::time::sleep(Duration::from_secs(*retry)) => {}
        _ = wake.notified() => {}
        _ = ctx.reconnected.notified() => {}
    }
    *retry = (*retry * 2).min(RETRY_MAX);
}

/// Statut du nœud, répercuté sur les appareils qu'il expose. Un appareil que le pont
/// lui-même déclare injoignable ne repasse pas « en ligne » avec le pont.
fn status(ctx: &Ctx, node_id: u64, status: NodeStatus) {
    let online = status == NodeStatus::Online;
    for id in ctx.device_ids(node_id) {
        if online && id != node_id && ctx.is_bridge_unreachable(id) {
            continue;
        }
        ctx.events.send(Event::Status {
            node_id: id,
            status: status.clone(),
        });
    }
}

fn seen(ctx: &Ctx, node_id: u64) {
    let at = now_unix();
    for id in ctx.device_ids(node_id) {
        ctx.events.send(Event::Seen { node_id: id, at });
    }
}

fn mode(ctx: &Ctx, node_id: u64, mode: ReportingMode) {
    for id in ctx.device_ids(node_id) {
        ctx.events.send(Event::Mode {
            node_id: id,
            mode: mode.clone(),
        });
    }
}

/// Délai avant de lancer la redécouverte mDNS pendant que l'adresse mémorisée est
/// encore à l'essai (une session saine s'ouvre bien plus vite).
const DISCOVERY_GRACE: Duration = Duration::from_secs(3);
const DISCOVERY_TIMEOUT: Duration = Duration::from_secs(15);
/// Décalage entre les départs des adresses fraîches : une adresse morte coûte jusqu'à
/// 45 s de retransmissions, les suivantes ne doivent pas les attendre.
const FRESH_STAGGER: Duration = Duration::from_secs(3);

/// Ouvre une session CASE : adresse connue d'abord, redécouverte mDNS en parallèle.
async fn connect(ctx: &Ctx, node_id: u64) -> Result<Connection> {
    let stored = ctx.node(node_id).context("nœud inconnu")?;
    let instance = ctx.instance_name(node_id);
    let (conn, address) = connect_or_renew(
        &stored.address,
        DISCOVERY_GRACE,
        FRESH_STAGGER,
        |address| async move {
            case(ctx, node_id, &address).await.inspect_err(|e| {
                log::debug!("CASE {node_id:016X} @ {address} : {e:#}");
            })
        },
        || async {
            ctx.discovery
                .find_operational(&instance, DISCOVERY_TIMEOUT)
                .await
                .map(|found| found.addresses)
        },
        || ctx.discovery.renew(),
    )
    .await?;
    if address != stored.address {
        ctx.update_node(node_id, |n| n.address = address.clone());
    }
    Ok(conn)
}

/// Adresses annoncées en mDNS à essayer en plus de l'adresse mémorisée.
fn fresh_addresses(stored: &str, found: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for a in found {
        if a != stored && !out.contains(a) {
            out.push(a.clone());
        }
    }
    out
}

/// [`connect_race`], puis, si toutes les adresses connues échouent, un second essai avec
/// celles que le réseau annonce après `renew` (cache mDNS oublié). Sans nouvelle adresse,
/// rend l'erreur du premier essai.
async fn connect_or_renew<C, A, AF, D, DF, R, RF>(
    stored: &str,
    grace: Duration,
    stagger: Duration,
    attempt: A,
    discover: D,
    renew: R,
) -> Result<(C, String)>
where
    A: Fn(String) -> AF,
    AF: std::future::Future<Output = Result<C>>,
    D: Fn() -> DF,
    DF: std::future::Future<Output = Result<Vec<String>>>,
    R: FnOnce() -> RF,
    RF: std::future::Future<Output = ()>,
{
    let first = match connect_race(stored, grace, stagger, &attempt, &discover).await {
        Ok(found) => return Ok(found),
        Err(e) => e,
    };
    renew().await;
    let fresh = match discover().await {
        Ok(found) => fresh_addresses(stored, &found),
        Err(_) => return Err(first),
    };
    if fresh.is_empty() {
        return Err(first);
    }
    connect_race("", grace, stagger, &attempt, || async { Ok(fresh) })
        .await
        .map_err(|second| anyhow!("{first:#} ; nouvelle adresse : {second:#}"))
}

/// Met en course l'adresse mémorisée et les adresses annoncées en mDNS. L'adresse
/// mémorisée part tout de suite et n'est jamais abandonnée : un appareil à sommeil peut
/// mettre plus de 3 s à répondre, et mDNS peut annoncer des adresses mortes (cache,
/// réponse partielle). La découverte démarre après `grace`, ou dès que l'essai mémorisé
/// échoue ; les adresses fraîches partent ensuite avec `stagger` d'écart. Le premier
/// succès gagne ; les autres essais sont lâchés (leur connexion est libérée à la chute
/// de la future : aucune seconde session n'est conservée). Renvoie la connexion et
/// l'adresse qui a servi ; l'appelant ne réécrit l'adresse qu'après ce succès.
async fn connect_race<C, A, AF, D, DF>(
    stored: &str,
    grace: Duration,
    stagger: Duration,
    attempt: A,
    discover: D,
) -> Result<(C, String)>
where
    A: Fn(String) -> AF,
    AF: std::future::Future<Output = Result<C>>,
    D: FnOnce() -> DF,
    DF: std::future::Future<Output = Result<Vec<String>>>,
{
    use futures_util::stream::{FuturesUnordered, StreamExt};

    let mut errors: Vec<String> = Vec::new();
    let failed = Notify::new();
    let mut attempts = FuturesUnordered::new();
    if stored.is_empty() {
        failed.notify_one();
    } else {
        attempts.push(timed_attempt(
            &attempt,
            true,
            stored.to_string(),
            Duration::ZERO,
        ));
    }
    let mut disc_fut = std::pin::pin!(async {
        tokio::select! {
            _ = tokio::time::sleep(grace) => {}
            _ = failed.notified() => {}
        }
        discover().await
    });
    let mut disc_active = true;
    while disc_active || !attempts.is_empty() {
        tokio::select! {
            Some((is_stored, address, r)) = attempts.next(), if !attempts.is_empty() => {
                match r {
                    Ok(c) => return Ok((c, address)),
                    Err(e) => errors.push(format!("{e:#}")),
                }
                if is_stored {
                    failed.notify_one();
                }
            }
            r = &mut disc_fut, if disc_active => {
                disc_active = false;
                let found = match r {
                    Ok(addresses) => addresses,
                    Err(e) => {
                        errors.push(format!("{e:#}"));
                        Vec::new()
                    }
                };
                for (i, address) in fresh_addresses(stored, &found).into_iter().enumerate() {
                    attempts.push(timed_attempt(&attempt, false, address, stagger * i as u32));
                }
            }
        }
    }
    if errors.is_empty() {
        bail!("aucune adresse joignable");
    }
    Err(anyhow!(errors.join(" ; ")))
}

/// Un essai de connexion après `delay`, étiqueté pour la course de `connect_race`.
async fn timed_attempt<C, A, AF>(
    attempt: &A,
    is_stored: bool,
    address: String,
    delay: Duration,
) -> (bool, String, Result<C>)
where
    A: Fn(String) -> AF,
    AF: std::future::Future<Output = Result<C>>,
{
    if !delay.is_zero() {
        tokio::time::sleep(delay).await;
    }
    let r = attempt(address.clone()).await;
    (is_stored, address, r)
}

async fn case(ctx: &Ctx, node_id: u64, address: &str) -> Result<Connection> {
    let conn = ctx.transport.create_connection(address).await;
    for attempt in 0..3 {
        match timeout(
            REQUEST_TIMEOUT,
            ctx.controller
                .auth_sigma(&conn, node_id, ctx.controller_node_id),
        )
        .await
        {
            Ok(Ok(c)) => return Ok(c),
            Ok(Err(e)) => {
                if let Some(busy) = e.downcast_ref::<matc::controller::SigmaBusy>() {
                    if attempt < 2 {
                        let ms = busy.wait_ms.unwrap_or(3000).min(30_000);
                        tokio::time::sleep(Duration::from_millis(ms.into())).await;
                        continue;
                    }
                }
                return Err(e.context("ouverture de session CASE"));
            }
            Err(_) => bail!("pas de réponse à l'ouverture de session (CASE) sur {address}"),
        }
    }
    bail!("appareil occupé (BUSY)")
}

/// Attributs suivis pour un appareil : (endpoint, cluster, attribut).
fn paths_of(e: &TrackedEndpoints) -> Vec<(u16, u32, u32)> {
    let mut paths = Vec::new();
    let mut add = |ep: Option<u16>, cluster: u32, attrs: &[u32]| {
        if let Some(ep) = ep {
            paths.extend(attrs.iter().map(|a| (ep, cluster, *a)));
        }
    };
    add(
        e.temperature_endpoint,
        CLUSTER_TEMPERATURE,
        &[ATTR_MEASURED_VALUE],
    );
    add(
        e.humidity_endpoint,
        CLUSTER_HUMIDITY,
        &[ATTR_MEASURED_VALUE],
    );
    add(
        e.contact_endpoint,
        CLUSTER_BOOLEAN_STATE,
        &[ATTR_STATE_VALUE],
    );
    add(
        e.battery_endpoint,
        CLUSTER_POWER_SOURCE,
        &[ATTR_BAT_PERCENT_REMAINING, ATTR_BAT_CHARGE_LEVEL],
    );
    add(
        e.power_endpoint,
        CLUSTER_ELECTRICAL_POWER,
        &[ATTR_ACTIVE_POWER],
    );
    add(
        e.energy_endpoint,
        CLUSTER_ELECTRICAL_ENERGY,
        &[ATTR_CUMULATIVE_ENERGY_IMPORTED],
    );
    add(e.on_off_endpoint, CLUSTER_ON_OFF, &[ATTR_ON_OFF]);
    // La position n'existe que sur un volet qui la connaît : la demander ailleurs
    // ferait refuser la souscription par certains appareils.
    if e.cover_position {
        add(
            e.cover_endpoint,
            CLUSTER_WINDOW_COVERING,
            &[ATTR_COVER_OPERATIONAL_STATUS, ATTR_COVER_CURRENT_LIFT],
        );
    } else {
        add(
            e.cover_endpoint,
            CLUSTER_WINDOW_COVERING,
            &[ATTR_COVER_OPERATIONAL_STATUS],
        );
    }
    paths
}

/// Attributs suivis pour le nœud et tous les appareils qu'il expose.
fn tracked_paths(n: &StoredNode) -> Vec<(u16, u32, u32)> {
    let mut paths = paths_of(&n.endpoints);
    for b in &n.bridged {
        paths.extend(paths_of(&b.endpoints));
        paths.push((b.endpoint, CLUSTER_BRIDGED_BASIC, ATTR_REACHABLE));
    }
    paths
}

/// Quel appareil (identifiant) reçoit les rapports de chaque endpoint du nœud.
struct Routes {
    node_id: u64,
    by_endpoint: HashMap<u16, u64>,
}

impl Routes {
    fn of(n: &StoredNode) -> Self {
        let mut by_endpoint = HashMap::new();
        for b in &n.bridged {
            by_endpoint.insert(b.endpoint, b.device_id);
            for (ep, _, _) in paths_of(&b.endpoints) {
                by_endpoint.insert(ep, b.device_id);
            }
        }
        Self {
            node_id: n.node_id,
            by_endpoint,
        }
    }

    fn device(&self, endpoint: u16) -> u64 {
        self.by_endpoint
            .get(&endpoint)
            .copied()
            .unwrap_or(self.node_id)
    }
}

async fn run_session(ctx: &Ctx, node_id: u64, conn: &Connection) -> Result<()> {
    let node = ctx.node(node_id).context("nœud inconnu")?;
    let started = Notify::new();
    if !node.interviewed {
        // Rien à suivre sans description.
        interview(ctx, node_id, conn).await?;
        seen(ctx, node_id);
    } else {
        // Le reste (nouveaux appareils d'un pont, description d'une version plus ancienne) se cherche
        // une fois par session, pendant qu'on écoute déjà avec ce qu'on connaît.
        let search = async {
            if node.interview_version >= INTERVIEW_VERSION {
                return complete_description(ctx, node_id, conn).await;
            }
            match interview(ctx, node_id, conn).await {
                Ok(()) => true,
                Err(e) => {
                    log::warn!("nœud {node_id:016X} : description non relue : {e:#}");
                    false
                }
            }
        };
        let follow = follow(ctx, node_id, conn, &started);
        if let Some(result) = search_alongside(follow, &started, search).await {
            return result;
        }
        // Il y a autre chose à suivre : une nouvelle souscription, sur la même session, le comprend, et
        // son premier rapport redonne toutes les valeurs.
    }
    follow(ctx, node_id, conn, &started).await
}

/// Suit le nœud jusqu'à la fin de la session, et lance `search` une fois le suivi commencé
/// (`started`) : la recherche, qui peut attendre un appareil muet, ne retarde aucun rapport. `None` : la
/// recherche a changé ce qu'il faut suivre, le suivi est à recommencer.
async fn search_alongside<T>(
    follow: impl std::future::Future<Output = T>,
    started: &Notify,
    search: impl std::future::Future<Output = bool>,
) -> Option<T> {
    tokio::pin!(follow);
    tokio::select! {
        out = &mut follow => return Some(out),
        changed = async {
            started.notified().await;
            search.await
        } => if changed {
            return None;
        },
    }
    Some(follow.await)
}

/// Souscription (ou, à défaut, interrogation) aux mesures du nœud, jusqu'à la fin de la session.
async fn follow(ctx: &Ctx, node_id: u64, conn: &Connection, started: &Notify) -> Result<()> {
    let node = ctx.node(node_id).context("nœud inconnu")?;
    let routes = Routes::of(&node);
    let paths = tracked_paths(&node);
    if paths.is_empty() {
        // Aucune souscription ici (rien à suivre) : pas d'étiquette de fabric.
        started.notify_one();
        return liveness_loop(ctx, node_id, conn).await;
    }
    let bounds = subscription_bounds(node.endpoints.battery_endpoint.is_some(), &paths);
    let subscribed = subscribe(ctx, &routes, conn, &paths, bounds).await;
    started.notify_one();
    match subscribed {
        Ok(max_interval) => {
            mode(
                ctx,
                node_id,
                ReportingMode::Subscription {
                    max_interval_s: max_interval,
                },
            );
            // L'étiquette de fabric ne démarre qu'une fois la souscription obtenue.
            alongside_fabric_label(ctx, node_id, conn, listen(ctx, &routes, conn, max_interval))
                .await
        }
        Err(e) => {
            log::warn!(
                "souscription impossible sur {node_id:016X} : {e:#} ; interrogation périodique"
            );
            ctx.events.send(Event::Info(format!(
                "Souscription impossible pour le nœud {node_id:016X} ({e:#}) : interrogation toutes les {} s.",
                POLL_EVERY.as_secs()
            )));
            mode(
                ctx,
                node_id,
                ReportingMode::Polling {
                    every_s: POLL_EVERY.as_secs(),
                },
            );
            // Souscription impossible : pas d'étiquette de fabric non plus.
            poll_loop(ctx, &routes, conn, &paths).await
        }
    }
}

/// Lecture d'un attribut, avec décodage TLV maison.
async fn read_attr(conn: &Connection, endpoint: u16, cluster: u32, attr: u32) -> Result<Value> {
    let msg = timeout(REQUEST_TIMEOUT, conn.read_request(endpoint, cluster, attr))
        .await
        .map_err(|_| anyhow!("pas de réponse (lecture {endpoint}/{cluster:#06x}/{attr:#06x})"))??;
    if let Some(sr) = &msg.status_report_info {
        bail!("statut {sr:?}");
    }
    if msg.protocol_header.opcode != Ph::INTERACTION_OPCODE_REPORT_DATA {
        bail!(
            "réponse inattendue (opcode {:#x})",
            msg.protocol_header.opcode
        );
    }
    let reports = parse_report_data(&msg.payload)?;
    let report = reports
        .into_iter()
        .find(|r| r.endpoint == endpoint && r.cluster == cluster && r.attribute == attr)
        .ok_or(NoValue::Missing)?;
    report.data.map_err(|s| NoValue::Status(s).into())
}

/// L'appareil a répondu, mais sans la valeur.
#[derive(Debug, Clone, Copy, PartialEq)]
enum NoValue {
    Missing,
    /// Statut du modèle d'interaction (attribut non pris en charge, accès refusé, occupé…).
    Status(u64),
}

impl std::fmt::Display for NoValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NoValue::Missing => f.write_str("attribut absent de la réponse"),
            NoValue::Status(s) => write!(f, "statut IM {s:#04x}"),
        }
    }
}

impl std::error::Error for NoValue {}

impl NoValue {
    /// L'appareil n'a pas cet attribut, et le dira encore demain. FAILURE, RESOURCE_EXHAUSTED, TIMEOUT
    /// et BUSY sont passagers.
    fn is_final(self) -> bool {
        !matches!(self, NoValue::Status(0x01 | 0x89 | 0x94 | 0x9C))
    }
}

/// D'où viennent les attributs lus pour décrire un appareil : sa session, ou un faux (essais).
trait Attributes: Sync {
    fn read(
        &self,
        endpoint: u16,
        cluster: u32,
        attr: u32,
    ) -> impl std::future::Future<Output = Result<Value>> + Send;
}

impl Attributes for Connection {
    async fn read(&self, endpoint: u16, cluster: u32, attr: u32) -> Result<Value> {
        read_attr(self, endpoint, cluster, attr).await
    }
}

/// Lit un attribut de la description. `None` : l'appareil a répondu qu'il ne l'a pas. Pas de réponse
/// n'est pas une réponse : un second essai, puis l'erreur remonte, et rien de faux n'est enregistré.
async fn known(
    src: &impl Attributes,
    endpoint: u16,
    cluster: u32,
    attr: u32,
) -> Result<Option<Value>> {
    let mut retried = false;
    loop {
        let e = match src.read(endpoint, cluster, attr).await {
            Ok(v) => return Ok(Some(v)),
            Err(e) => e,
        };
        if e.downcast_ref::<NoValue>().is_some_and(|n| n.is_final()) {
            return Ok(None);
        }
        if retried {
            return Err(e.context(format!(
                "description incomplète (lecture {endpoint}/{cluster:#06x}/{attr:#06x})"
            )));
        }
        retried = true;
    }
}

/// Un attribut que tout appareil doit avoir : sans lui, la description est à refaire.
async fn required(src: &impl Attributes, endpoint: u16, cluster: u32, attr: u32) -> Result<Value> {
    known(src, endpoint, cluster, attr).await?.with_context(|| {
        format!("attribut obligatoire absent ({endpoint}/{cluster:#06x}/{attr:#06x})")
    })
}

/// Chaîne non vide d'un attribut texte. Un nom n'est qu'un ornement : s'il ne vient pas, tant pis, la
/// description n'attend pas après lui (`missing_names` le redemande à une autre session).
async fn text(src: &impl Attributes, endpoint: u16, cluster: u32, attr: u32) -> Option<String> {
    let v = src.read(endpoint, cluster, attr).await.ok()?;
    v.as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

/// Les noms d'un appareil : choisi (NodeLabel), produit, fabricant. Mêmes numéros d'attribut dans Basic
/// Information et Bridged Device Basic Information.
#[derive(Default)]
struct Names {
    label: Option<String>,
    product: Option<String>,
    vendor: Option<String>,
}

async fn names(src: &impl Attributes, endpoint: u16, cluster: u32) -> Names {
    Names {
        label: text(src, endpoint, cluster, 0x0005).await,
        product: text(src, endpoint, cluster, 0x0003).await,
        vendor: text(src, endpoint, cluster, 0x0001).await,
    }
}

fn u64_list(v: &Value) -> Vec<u64> {
    v.items().iter().filter_map(|(_, v)| v.as_u64()).collect()
}

/// Description d'un endpoint : types d'appareil, clusters serveurs, sous-endpoints.
struct EndpointDesc {
    ep: u16,
    device_types: Vec<u64>,
    servers: Vec<u64>,
}

/// Sous-endpoints annoncés par un endpoint (PartsList).
async fn parts_of(src: &impl Attributes, ep: u16) -> Result<Vec<u16>> {
    let parts = required(src, ep, CLUSTER_DESCRIPTOR, 0x0003).await?;
    Ok(u64_list(&parts).into_iter().map(|e| e as u16).collect())
}

/// Tous les endpoints du nœud. L'endpoint 0 (nœud racine) n'est pas dans PartsList mais porte souvent
/// Power Source.
async fn all_endpoints(src: &impl Attributes) -> Result<Vec<u16>> {
    let parts = required(src, 0, CLUSTER_DESCRIPTOR, 0x0003).await?;
    let mut endpoints: Vec<u16> = vec![0];
    for ep in u64_list(&parts) {
        let ep = ep as u16;
        if !endpoints.contains(&ep) {
            endpoints.push(ep);
        }
    }
    Ok(endpoints)
}

impl EndpointDesc {
    fn is_bridged(&self) -> bool {
        self.servers.contains(&(CLUSTER_BRIDGED_BASIC as u64))
    }
}

async fn describe_endpoint(src: &impl Attributes, ep: u16) -> Result<EndpointDesc> {
    let device_types = if ep == 0 {
        Vec::new()
    } else {
        required(src, ep, CLUSTER_DESCRIPTOR, 0x0000)
            .await?
            .items()
            .iter()
            .filter_map(|(_, entry)| entry.field(0).and_then(Value::as_u64))
            .collect()
    };
    let servers = u64_list(&required(src, ep, CLUSTER_DESCRIPTOR, 0x0001).await?);
    Ok(EndpointDesc {
        ep,
        device_types,
        servers,
    })
}

/// Après une lecture ratée : est-ce un endpoint qui se tait, ou tout l'appareil ? Une erreur ici arrête
/// tout ; sinon les autres endpoints peuvent encore être décrits.
async fn still_there(src: &impl Attributes) -> Result<()> {
    known(src, 0, CLUSTER_DESCRIPTOR, 0x0003).await.map(|_| ())
}

/// Décrit ces endpoints un par un ; ceux qui se taisent sont rendus à part.
async fn describe_endpoints(
    src: &impl Attributes,
    endpoints: Vec<u16>,
) -> Result<(Vec<EndpointDesc>, HashSet<u16>)> {
    let mut out = Vec::new();
    let mut silent = HashSet::new();
    for ep in endpoints {
        match describe_endpoint(src, ep).await {
            Ok(d) => out.push(d),
            Err(e) => {
                still_there(src).await?;
                log::warn!("endpoint {ep} non décrit : {e:#}");
                silent.insert(ep);
            }
        }
    }
    Ok((out, silent))
}

/// Repère, parmi ces endpoints, ceux qui portent les clusters suivis.
async fn scan(src: &impl Attributes, descs: &[&EndpointDesc]) -> Result<TrackedEndpoints> {
    let mut found = TrackedEndpoints::default();
    for d in descs {
        let ep = d.ep;
        let has = |c: u32| d.servers.contains(&(c as u64));
        let pick = |slot: &mut Option<u16>, cluster: u32| {
            if slot.is_none() && has(cluster) {
                *slot = Some(ep);
            }
        };
        pick(&mut found.temperature_endpoint, CLUSTER_TEMPERATURE);
        pick(&mut found.humidity_endpoint, CLUSTER_HUMIDITY);
        pick(&mut found.contact_endpoint, CLUSTER_BOOLEAN_STATE);
        pick(&mut found.power_endpoint, CLUSTER_ELECTRICAL_POWER);
        pick(&mut found.energy_endpoint, CLUSTER_ELECTRICAL_ENERGY);
        pick(&mut found.on_off_endpoint, CLUSTER_ON_OFF);
        // Power Source existe aussi sur les appareils secteur : on ne garde que les piles.
        if found.battery_endpoint.is_none() && has(CLUSTER_POWER_SOURCE) {
            let features = known(src, ep, CLUSTER_POWER_SOURCE, ATTR_FEATURE_MAP)
                .await?
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
            if features & POWER_SOURCE_FEATURE_BATTERY != 0 {
                found.battery_endpoint = Some(ep);
            }
        }
        if found.cover_endpoint.is_none() && has(CLUSTER_WINDOW_COVERING) {
            found.cover_endpoint = Some(ep);
            let features = known(src, ep, CLUSTER_WINDOW_COVERING, ATTR_FEATURE_MAP)
                .await?
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
            found.cover_position = features & COVER_FEATURE_POSITION_AWARE_LIFT != 0;
        }
    }
    Ok(found)
}

/// Noms des types d'appareil de ces endpoints, sans doublon.
fn type_names(descs: &[&EndpointDesc]) -> Vec<String> {
    let mut names = Vec::new();
    for d in descs {
        for dt in &d.device_types {
            if let Some(name) = device_type_name(*dt as u32) {
                if !names.contains(&name) {
                    names.push(name);
                }
            }
        }
    }
    names
}

/// Le nom d'un appareil ponté qui n'en donne pas.
pub(super) fn unnamed(ep: u16) -> String {
    format!("Appareil {ep}")
}

/// Décrit un appareil ponté, et rend aussi les endpoints qu'il occupe.
async fn describe_bridged_device(
    src: &impl Attributes,
    ep: u16,
    descs: &[EndpointDesc],
    silent: &HashSet<u16>,
) -> Result<(StoredBridgedDevice, Vec<u16>)> {
    // Un appareil ponté peut être composé : ses sous-endpoints sont dans sa PartsList.
    let children = parts_of(src, ep).await?;
    if let Some(child) = children.iter().find(|c| silent.contains(c)) {
        bail!("son endpoint {child} n'a pas répondu");
    }
    let members: Vec<&EndpointDesc> = descs
        .iter()
        .filter(|d| d.ep == ep || children.contains(&d.ep))
        .collect();
    let endpoints = scan(src, &members).await?;
    let names = names(src, ep, CLUSTER_BRIDGED_BASIC).await;
    let device = StoredBridgedDevice {
        device_id: 0, // attribué (ou conservé) par `set_interview` ou `add_bridged`
        endpoint: ep,
        name: names
            .label
            .or_else(|| names.product.clone())
            .unwrap_or_else(|| unnamed(ep)),
        vendor: names.vendor,
        product: names.product,
        device_types: type_names(&members),
        endpoints,
        custom_name: None,
        icon: None,
    };
    Ok((device, members.iter().map(|d| d.ep).collect()))
}

/// Ce que `describe_bridged` a trouvé.
#[derive(Default)]
struct BridgedDevices {
    found: Vec<StoredBridgedDevice>,
    /// Les endpoints qu'ils occupent.
    claimed: HashSet<u16>,
}

/// Décrit les appareils pontés parmi `descs` (Bridged Device Basic Information). Celui qui se tait est
/// ajouté à `silent`, sans empêcher les autres : la prochaine session le retrouvera (`new_bridged`).
async fn describe_bridged(
    src: &impl Attributes,
    descs: &[EndpointDesc],
    silent: &mut HashSet<u16>,
) -> Result<BridgedDevices> {
    let mut out = BridgedDevices::default();
    for ep in descs.iter().filter(|d| d.is_bridged()).map(|d| d.ep) {
        match describe_bridged_device(src, ep, descs, silent).await {
            Ok((device, endpoints)) => {
                out.claimed.extend(endpoints);
                out.found.push(device);
            }
            Err(e) => {
                still_there(src).await?;
                log::warn!(
                    "appareil ponté {ep} non décrit, nouvel essai à la prochaine session : {e:#}"
                );
                silent.insert(ep);
            }
        }
    }
    Ok(out)
}

/// Lit le nom, le type et les endpoints de l'appareil, et repère les clusters suivis.
/// Pour un pont, décrit aussi chaque appareil exposé. Une lecture de structure sans réponse fait tout
/// échouer, sauf si elle ne touche qu'un appareil derrière le pont.
async fn describe(src: &impl Attributes) -> Result<Interview> {
    let (descs, mut silent) = describe_endpoints(src, all_endpoints(src).await?).await?;
    let aggregators: Vec<u16> = descs
        .iter()
        .filter(|d| d.device_types.contains(&DEVICE_TYPE_AGGREGATOR))
        .map(|d| d.ep)
        .collect();
    // Sans pont reconnu, l'endpoint muet est peut-être justement le pont.
    if aggregators.is_empty() && !silent.is_empty() || silent.contains(&0) {
        bail!("description incomplète : endpoint(s) sans réponse {silent:?}");
    }
    // Ce qui est derrière le pont : ses appareils, et les morceaux des appareils composés (la liste d'un
    // appareil muet manque : il est mis de côté juste après).
    let mut others: HashSet<u16> = HashSet::new();
    for ep in &aggregators {
        others.extend(parts_of(src, *ep).await?);
        for d in descs.iter().filter(|d| d.is_bridged()) {
            others.extend(parts_of(src, d.ep).await.unwrap_or_default());
        }
    }
    // Un endpoint muet du pont lui-même ne serait jamais redemandé : la description est à refaire.
    if let Some(ep) = silent.iter().find(|ep| !others.contains(ep)) {
        bail!("description incomplète : endpoint {ep} sans réponse");
    }
    let bridged = if aggregators.is_empty() {
        BridgedDevices::default()
    } else {
        describe_bridged(src, &descs, &mut silent).await?
    };
    if silent.is_empty() {
        others.clear();
    }
    others.extend(bridged.claimed);
    let own: Vec<&EndpointDesc> = descs.iter().filter(|d| !others.contains(&d.ep)).collect();
    let endpoints = scan(src, &own).await?;
    let names = names(src, 0, CLUSTER_BASIC_INFORMATION).await;
    Ok(Interview {
        name: names.label.or_else(|| names.product.clone()),
        vendor: names.vendor,
        product: names.product,
        device_types: type_names(&own),
        endpoints,
        bridged: bridged.found,
        silent,
    })
}

/// Décrit l'appareil et enregistre le résultat.
async fn interview(ctx: &Ctx, node_id: u64, conn: &Connection) -> Result<()> {
    let found = describe(conn).await?;
    let known = ctx.node(node_id).context("nœud inconnu")?;
    if found.bridged.is_empty() && !known.bridged.is_empty() {
        // Un pont qui vient de redémarrer peut n'avoir encore rien à montrer.
        bail!("le pont n'annonce plus aucun appareil : description précédente gardée");
    }
    ctx.set_interview(node_id, found);
    announce_described(ctx, node_id);
    Ok(())
}

fn announce_described(ctx: &Ctx, node_id: u64) {
    if let Some(n) = ctx.node(node_id) {
        super::announce(ctx, &n);
        if !n.bridged.is_empty() {
            ctx.events.send(Event::Info(format!(
                "Pont « {} » : {} appareil(s) exposé(s).",
                n.custom_name.as_deref().unwrap_or(&n.name),
                n.bridged.len()
            )));
        }
    }
}

/// Les appareils qu'un pont déjà décrit expose en plus de ceux qu'on connaît. Ne dit jamais qu'un
/// appareil a disparu : une liste courte peut venir d'un pont qui démarre.
async fn new_bridged(src: &impl Attributes, node: &StoredNode) -> Result<Vec<StoredBridgedDevice>> {
    let mut seen: HashSet<u16> = HashSet::from([0]);
    for b in &node.bridged {
        seen.insert(b.endpoint);
        seen.extend(paths_of(&b.endpoints).into_iter().map(|(ep, _, _)| ep));
    }
    let mut unknown = all_endpoints(src).await?;
    unknown.retain(|ep| !seen.contains(ep));
    if unknown.is_empty() {
        return Ok(Vec::new());
    }
    let (descs, mut silent) = describe_endpoints(src, unknown).await?;
    Ok(describe_bridged(src, &descs, &mut silent).await?.found)
}

/// Les appareils pontés restés sans nom, faute de réponse, et le nom qu'ils donnent maintenant.
async fn missing_names(src: &impl Attributes, node: &StoredNode) -> Vec<(u16, Names)> {
    let mut out = Vec::new();
    for b in &node.bridged {
        if b.name == unnamed(b.endpoint) {
            let n = names(src, b.endpoint, CLUSTER_BRIDGED_BASIC).await;
            if n.label.is_some() || n.product.is_some() {
                out.push((b.endpoint, n));
            }
        }
    }
    out
}

/// Complète un nœud avec les noms qu'il donne enfin ; rien de connu n'est effacé.
fn fill_names(n: &mut StoredNode, names: Names) {
    // Le nom connu est peut-être celui que l'appareil a choisi (NodeLabel), muet cette fois : le produit ne
    // remplace qu'un nom inventé par Ostal.
    let nameless = n.name.is_empty() || n.name == super::unnamed_node(n.node_id);
    if let Some(name) = names.label.or(names.product.clone().filter(|_| nameless)) {
        n.name = name;
    }
    n.product = names.product.or(n.product.take());
    n.vendor = names.vendor.or(n.vendor.take());
}

/// Une fois par session avec un nœud déjà décrit : redemande les noms qui manquent et, pour un pont,
/// ajoute les appareils qu'il expose en plus. Un échec ne change rien. `true` : il y a de nouveaux appareils à suivre.
async fn complete_description(ctx: &Ctx, node_id: u64, conn: &Connection) -> bool {
    let Some(node) = ctx.node(node_id) else {
        return false;
    };
    // Fabricant et produit sont obligatoires : s'il en manque un, c'est qu'il n'a pas répondu.
    if node.vendor.is_none() || node.product.is_none() {
        let names = names(conn, 0, CLUSTER_BASIC_INFORMATION).await;
        if names.vendor.is_some() || names.product.is_some() {
            ctx.update_node(node_id, |n| fill_names(n, names));
            announce_described(ctx, node_id);
        }
    }
    if !is_bridge(&node) {
        return false;
    }
    let found = new_bridged(conn, &node).await.unwrap_or_else(|e| {
        log::warn!("pont {node_id:016X} : nouveaux appareils non cherchés : {e:#}");
        Vec::new()
    });
    if !found.is_empty() {
        log::info!("pont {node_id:016X} : appareils ajoutés : {}", found.len());
        ctx.add_bridged(node_id, found);
        announce_described(ctx, node_id);
        status(ctx, node_id, NodeStatus::Online);
        return true;
    }
    let named = missing_names(conn, &node).await;
    if !named.is_empty() {
        ctx.update_node(node_id, |n| {
            for (ep, names) in named {
                if let Some(b) = n.bridged.iter_mut().find(|b| b.endpoint == ep) {
                    b.name = names
                        .label
                        .or_else(|| names.product.clone())
                        .unwrap_or_else(|| unnamed(ep));
                    b.product = names.product;
                    b.vendor = names.vendor.or(b.vendor.take());
                }
            }
        });
        announce_described(ctx, node_id);
    }
    false
}

/// Un pont, même s'il n'expose encore rien.
fn is_bridge(n: &StoredNode) -> bool {
    let bridge = device_type_name(DEVICE_TYPE_AGGREGATOR as u32);
    !n.bridged.is_empty() || n.device_types.iter().any(|t| Some(t) == bridge.as_ref())
}

/// Noms des types d'appareil (types « utilitaires » ignorés : nœud racine, alimentation…).
fn device_type_name(id: u32) -> Option<String> {
    let name = match id {
        0x0016 | 0x0011 | 0x0012 | 0x0014 | 0x0013 => return None,
        0x0302 => "Capteur de température",
        0x0307 => "Capteur d'humidité",
        0x0100 => "Lampe on/off",
        0x0101 => "Lampe à variateur",
        0x010C => "Lampe à température de couleur",
        0x010D => "Lampe couleur",
        0x010A => "Prise",
        0x0015 => "Capteur d'ouverture",
        0x0107 => "Capteur de présence",
        0x0106 => "Capteur de luminosité",
        0x002C => "Capteur de qualité de l'air",
        0x000F => "Interrupteur",
        0x0202 => "Volet / store",
        0x000E => "Passerelle",
        _ => {
            return Some(
                matc::clusters::dt_names::get_device_type_name(id)
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("Type {id:#06x}")),
            )
        }
    };
    Some(name.to_owned())
}

/// Transforme la valeur d'un attribut suivi en événement pour l'interface.
fn publish(
    ctx: &Ctx,
    routes: &Routes,
    endpoint: u16,
    cluster: u32,
    attribute: u32,
    value: &Value,
    at: f64,
) {
    let node_id = routes.device(endpoint);
    // Chaque mesure part vers l'interface et vers l'historique sur disque.
    let emit = |event: Event| {
        ctx.history.record(&event);
        ctx.events.send(event);
    };
    let measure = |kind, v: Option<f64>| {
        if let Some(value) = v {
            emit(Event::Measurement {
                node_id,
                kind,
                value,
                at,
            });
        }
    };
    let state = |kind, v: Option<bool>| {
        if let Some(value) = v {
            emit(Event::State {
                node_id,
                kind,
                value,
                at,
            });
        }
    };
    match (cluster, attribute) {
        (CLUSTER_TEMPERATURE, ATTR_MEASURED_VALUE) => {
            measure(MeasureKind::Temperature, temperature_from_tlv(value))
        }
        (CLUSTER_HUMIDITY, ATTR_MEASURED_VALUE) => {
            measure(MeasureKind::Humidity, humidity_from_tlv(value))
        }
        (CLUSTER_POWER_SOURCE, ATTR_BAT_PERCENT_REMAINING) => {
            measure(MeasureKind::Battery, battery_percent_from_tlv(value))
        }
        (CLUSTER_ELECTRICAL_POWER, ATTR_ACTIVE_POWER) => {
            measure(MeasureKind::Power, power_w_from_tlv(value))
        }
        (CLUSTER_ELECTRICAL_ENERGY, ATTR_CUMULATIVE_ENERGY_IMPORTED) => {
            measure(MeasureKind::Energy, energy_kwh_from_tlv(value))
        }
        (CLUSTER_WINDOW_COVERING, ATTR_COVER_CURRENT_LIFT) => {
            measure(MeasureKind::Position, cover_open_percent_from_tlv(value))
        }
        (CLUSTER_WINDOW_COVERING, ATTR_COVER_OPERATIONAL_STATUS) => {
            if let Some(motion) = cover_motion_from_tlv(value) {
                ctx.events.send(Event::CoverMotion { node_id, motion });
            }
        }
        (CLUSTER_BOOLEAN_STATE, ATTR_STATE_VALUE) => state(StateKind::Open, open_from_tlv(value)),
        (CLUSTER_POWER_SOURCE, ATTR_BAT_CHARGE_LEVEL) => {
            state(StateKind::BatteryLow, battery_low_from_tlv(value))
        }
        (CLUSTER_ON_OFF, ATTR_ON_OFF) => state(
            StateKind::OnOff,
            matches!(value, Value::Bool(_)).then(|| *value == Value::Bool(true)),
        ),
        (CLUSTER_BRIDGED_BASIC, ATTR_REACHABLE) => {
            if let Value::Bool(reachable) = value {
                ctx.set_bridge_reachable(node_id, *reachable);
                ctx.events.send(Event::Status {
                    node_id,
                    status: if *reachable {
                        NodeStatus::Online
                    } else {
                        NodeStatus::Unreachable {
                            error: "déclaré injoignable par le pont".into(),
                            retry_in_s: 0,
                        }
                    },
                });
            }
        }
        _ => {}
    }
}

fn handle_reports(ctx: &Ctx, routes: &Routes, msg: &Message) {
    let Ok(reports) = parse_report_data(&msg.payload) else {
        return;
    };
    let at = now_unix();
    for r in reports {
        if let Ok(value) = &r.data {
            publish(ctx, routes, r.endpoint, r.cluster, r.attribute, value, at);
        }
    }
}

/// Accusé de réception applicatif (StatusResponse) d'un ReportData.
async fn ack_report(conn: &Connection, msg: &Message) -> Result<()> {
    let flags = if msg.protocol_header.exchange_flags & Ph::FLAG_INITIATOR == 0 {
        Ph::FLAG_INITIATOR | Ph::FLAG_ACK
    } else {
        Ph::FLAG_ACK
    };
    timeout(
        REQUEST_TIMEOUT,
        conn.im_status_response(
            msg.protocol_header.exchange_id,
            flags,
            msg.message_header.message_counter,
        ),
    )
    .await
    .map_err(|_| anyhow!("délai dépassé à l'accusé de réception"))?
}

/// Une seule souscription pour tous les attributs suivis ; retourne le MaxInterval négocié (s).
async fn subscribe(
    ctx: &Ctx,
    routes: &Routes,
    conn: &Connection,
    paths: &[(u16, u32, u32)],
    (floor_s, ceiling_s): (u16, u16),
) -> Result<u64> {
    let node_id = routes.node_id;
    // Les rapports d'une souscription qu'on remplace passent d'abord : lus après, ils remettraient
    // d'anciennes valeurs.
    while let Some(ev) = conn.try_recv_event() {
        if ev.protocol_header.opcode == Ph::INTERACTION_OPCODE_REPORT_DATA {
            handle_reports(ctx, routes, &ev);
            ack_report(conn, &ev).await?;
        }
    }
    let priming = timeout(
        REQUEST_TIMEOUT,
        conn.im_subscribe_request_paths(paths, false, floor_s, ceiling_s),
    )
    .await
    .map_err(|_| anyhow!("pas de réponse à la souscription"))??;
    if priming.protocol_header.opcode != Ph::INTERACTION_OPCODE_REPORT_DATA {
        bail!(
            "souscription refusée (opcode {:#x})",
            priming.protocol_header.opcode
        );
    }
    handle_reports(ctx, routes, &priming);
    seen(ctx, node_id);
    ack_report(conn, &priming).await?;

    // Le rapport initial peut être découpé ; le SubscribeResponse (avec le MaxInterval) suit.
    let mut max_interval = ceiling_s as u64;
    let deadline = tokio::time::Instant::now() + REQUEST_TIMEOUT;
    loop {
        let ev = match tokio::time::timeout_at(deadline, conn.recv_event()).await {
            Ok(Some(ev)) => ev,
            Ok(None) => bail!("connexion fermée pendant la souscription"),
            Err(_) => {
                log::warn!("SubscribeResponse non reçu, MaxInterval supposé {max_interval} s");
                break;
            }
        };
        match ev.protocol_header.opcode {
            Ph::INTERACTION_OPCODE_SUBSCRIBE_RESP => {
                if let Some(mi) = parse_subscribe_response_max_interval(&ev.payload) {
                    max_interval = mi.max(1);
                }
                break;
            }
            Ph::INTERACTION_OPCODE_REPORT_DATA => {
                handle_reports(ctx, routes, &ev);
                ack_report(conn, &ev).await?;
            }
            _ => {}
        }
    }
    Ok(max_interval)
}

/// Écoute les rapports. Sans nouvelles au-delà de MaxInterval + marge, la
/// session est considérée perdue et le superviseur se reconnecte.
async fn listen(ctx: &Ctx, routes: &Routes, conn: &Connection, max_interval: u64) -> Result<()> {
    let node_id = routes.node_id;
    let silence = Duration::from_secs(max_interval + 30);
    loop {
        let ev = match timeout(silence, conn.recv_event()).await {
            Ok(Some(ev)) => ev,
            Ok(None) => bail!("connexion fermée"),
            Err(_) => bail!("aucun rapport depuis {} s", silence.as_secs()),
        };
        match ev.protocol_header.opcode {
            Ph::INTERACTION_OPCODE_REPORT_DATA => {
                handle_reports(ctx, routes, &ev);
                seen(ctx, node_id);
                status(ctx, node_id, NodeStatus::Online);
                ack_report(conn, &ev).await?;
            }
            Ph::INTERACTION_OPCODE_SUBSCRIBE_RESP => {}
            other => log::debug!("nœud {node_id:016X} : opcode {other:#x} ignoré"),
        }
    }
}

async fn poll_loop(
    ctx: &Ctx,
    routes: &Routes,
    conn: &Connection,
    paths: &[(u16, u32, u32)],
) -> Result<()> {
    let node_id = routes.node_id;
    let mut failures = 0;
    loop {
        let mut ok = false;
        let mut last_err = None;
        for (ep, cluster, attr) in paths {
            match read_attr(conn, *ep, *cluster, *attr).await {
                Ok(v) => {
                    ok = true;
                    publish(ctx, routes, *ep, *cluster, *attr, &v, now_unix());
                }
                Err(e) => last_err = Some(e),
            }
        }
        if ok {
            failures = 0;
            seen(ctx, node_id);
            status(ctx, node_id, NodeStatus::Online);
        } else {
            failures += 1;
            if failures >= 2 {
                return Err(last_err.unwrap_or_else(|| anyhow!("lecture impossible")));
            }
        }
        tokio::time::sleep(POLL_EVERY).await;
    }
}

/// Appareils sans attribut suivi : simple lecture périodique pour suivre l'état.
async fn liveness_loop(ctx: &Ctx, node_id: u64, conn: &Connection) -> Result<()> {
    let mut failures = 0;
    loop {
        tokio::time::sleep(LIVENESS_EVERY).await;
        // Basic Information / DataModelRevision : petit attribut toujours présent.
        match read_attr(conn, 0, CLUSTER_BASIC_INFORMATION, 0x0000).await {
            Ok(_) => {
                failures = 0;
                seen(ctx, node_id);
            }
            Err(e) => {
                failures += 1;
                if failures >= 2 {
                    return Err(e);
                }
            }
        }
    }
}

/// État de l'étiquette de fabric, pour la durée du processus : appareils réglés (étiquette posée,
/// constatée ou refusée de façon définitive) et nombre d'essais déjà faits pour les autres. Une
/// fois réglé, ou le plafond d'essais atteint, on n'y touche plus, pour ne pas réveiller les
/// appareils sur pile.
#[derive(Default)]
pub(crate) struct FabricLabels(std::sync::Mutex<FabricLabelState>);

#[derive(Default)]
struct FabricLabelState {
    done: HashSet<u64>,
    attempts: HashMap<u64, u32>,
}

impl FabricLabels {
    fn state(&self) -> std::sync::MutexGuard<'_, FabricLabelState> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    #[cfg(test)]
    fn is_done(&self, node_id: u64) -> bool {
        self.state().done.contains(&node_id)
    }

    fn mark_done(&self, node_id: u64) {
        self.state().done.insert(node_id);
    }

    /// Faut-il encore essayer ? (ni réglé, ni plafond atteint)
    fn may_try(&self, node_id: u64) -> bool {
        let state = self.state();
        !state.done.contains(&node_id)
            && state.attempts.get(&node_id).copied().unwrap_or(0) < FABRIC_LABEL_MAX_ATTEMPTS
    }

    /// Compte un essai ; `false` si on n'a plus le droit d'essayer.
    fn begin_attempt(&self, node_id: u64) -> bool {
        let mut state = self.state();
        if state.done.contains(&node_id) {
            return false;
        }
        let n = state.attempts.entry(node_id).or_insert(0);
        if *n >= FABRIC_LABEL_MAX_ATTEMPTS {
            return false;
        }
        *n += 1;
        true
    }
}

/// Étiquette de notre entrée dans l'attribut Fabrics (le fabric dont le NodeID est `node_id`).
/// `None` si l'entrée est introuvable ; chaîne vide si elle n'a pas d'étiquette.
fn our_fabric_label(fabrics: &Value, node_id: u64) -> Option<String> {
    fabrics
        .items()
        .iter()
        .map(|(_, entry)| entry)
        .find(|entry| entry.field(4).and_then(Value::as_u64) == Some(node_id))
        .map(|entry| {
            entry
                .field(5)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        })
}

/// Réponse de l'appareil à UpdateFabricLabel.
#[derive(Debug, PartialEq)]
enum LabelReply {
    /// Étiquette acceptée.
    Accepted,
    /// Refus définitif : statut du NOCResponse (ex. LabelConflict) ou statut IM
    /// (ex. UNSUPPORTED_COMMAND, UNSUPPORTED_ACCESS, BUSY). Tout statut IM est traité comme définitif
    /// pour ce processus, volontairement, pour pécher par moins de trafic vers l'appareil.
    Refused(String),
}

const NOC_STATUS_LABEL_CONFLICT: u64 = 0x0A;

/// Décode la réponse à UpdateFabricLabel (opcode et payload bruts du message).
///
/// La commande répond par un NOCResponse, donc un `CommandDataIB` (tag 0 de l'InvokeResponseIB)
/// dont les champs (tag 1) portent : 0 = StatusCode, 1 = FabricIndex, 2 = DebugText. Un refus
/// au niveau de l'Interaction Model arrive à la place en `CommandStatusIB` (tag 1) avec un
/// StatusIB (tag 1, champ 0), ou en StatusResponse (opcode 0x01, champ 0). On ne passe pas par
/// `invoke_request2` de matc, qui ne lit que le CommandStatusIB.
fn parse_update_label_reply(opcode: u8, payload: &[u8]) -> Result<LabelReply> {
    let root = decode(payload).context("réponse illisible")?;
    if opcode == Ph::INTERACTION_OPCODE_STATUS_RESP {
        let status = root
            .field(0)
            .and_then(Value::as_u64)
            .context("StatusResponse sans statut")?;
        return Ok(match status {
            0 => LabelReply::Accepted,
            s => LabelReply::Refused(format!("statut IM {s:#04x}")),
        });
    }
    if opcode != Ph::INTERACTION_OPCODE_INVOKE_RESP {
        bail!("réponse inattendue (opcode {opcode:#x})");
    }
    let response = root
        .field(1)
        .and_then(|list| list.items().first().map(|(_, v)| v))
        .context("InvokeResponse vide")?;
    if let Some(command_data) = response.field(0) {
        let status = command_data
            .path(&[1, 0])
            .and_then(Value::as_u64)
            .context("NOCResponse sans StatusCode")?;
        return Ok(match status {
            0 => LabelReply::Accepted,
            NOC_STATUS_LABEL_CONFLICT => {
                LabelReply::Refused("NOCResponse : LabelConflict (étiquette déjà prise)".into())
            }
            s => LabelReply::Refused(format!("NOCResponse : statut {s}")),
        });
    }
    if let Some(command_status) = response.field(1) {
        let status = command_status
            .path(&[1, 0])
            .and_then(Value::as_u64)
            .context("CommandStatusIB sans statut")?;
        return Ok(match status {
            0 => LabelReply::Accepted,
            s => LabelReply::Refused(format!("statut IM {s:#04x}")),
        });
    }
    bail!("InvokeResponseIB ni CommandDataIB ni CommandStatusIB")
}

/// Pose l'étiquette de fabric sur l'appareil. Strictement cosmétique : aucune erreur n'en sort,
/// tout échec est seulement journalisé.
///
/// - `read` donne l'étiquette actuelle de notre fabric. Si la lecture échoue ou ne trouve pas
///   notre entrée, on n'écrit pas : on s'arrête pour cette session (l'essai est compté).
/// - `write` l'écrit : `Ok` pour une réponse (acceptée ou refusée), `Err` pour un échec de
///   transport ou de délai.
/// - Sont définitifs pour ce processus : étiquette posée ou déjà bonne, refus de l'appareil
///   (NOCResponse ou tout statut IM, BUSY compris, par choix : moins de trafic). Sont retentés :
///   entrée introuvable, lecture en échec, réponse illisible, échec de transport ou de délai ;
///   3 essais au total par appareil et par processus.
async fn ensure_fabric_label<R, RF, W, WF>(
    done: &FabricLabels,
    node_id: u64,
    delay: Duration,
    limit: Duration,
    read: R,
    write: W,
) where
    R: FnOnce() -> RF,
    RF: std::future::Future<Output = Result<Option<String>>>,
    W: FnOnce() -> WF,
    WF: std::future::Future<Output = Result<LabelReply>>,
{
    if !done.may_try(node_id) {
        return;
    }
    tokio::time::sleep(delay).await;
    if !done.begin_attempt(node_id) {
        return;
    }
    let attempt = timeout(limit, async {
        match read().await {
            Ok(Some(current)) if current == ETIQUETTE_FABRIC_SERVEUR => return Ok(None),
            Ok(Some(_)) => {}
            Ok(None) => bail!("notre entrée est introuvable dans les fabrics de l'appareil"),
            Err(e) => bail!("étiquette de fabric illisible : {e:#}"),
        }
        write().await.map(Some)
    })
    .await;
    match attempt {
        Ok(Ok(Some(LabelReply::Accepted))) => {
            log::info!("nœud {node_id:016X} : étiquette de fabric « {ETIQUETTE_FABRIC_SERVEUR} » écrite");
            done.mark_done(node_id);
        }
        Ok(Ok(None)) => done.mark_done(node_id),
        Ok(Ok(Some(LabelReply::Refused(why)))) => {
            log::info!(
                "nœud {node_id:016X} : étiquette de fabric refusée par l'appareil ({why}) ; plus d'essai jusqu'au redémarrage du serveur"
            );
            done.mark_done(node_id);
        }
        Ok(Err(e)) => log::info!(
            "nœud {node_id:016X} : étiquette de fabric non écrite ({e:#}) ; nouvel essai à une prochaine connexion (3 au plus)"
        ),
        Err(_) => log::info!(
            "nœud {node_id:016X} : étiquette de fabric non écrite (délai dépassé) ; nouvel essai à une prochaine connexion (3 au plus)"
        ),
    }
}

/// Étiquette de fabric d'un appareil, par lecture puis UpdateFabricLabel sur la session.
async fn fabric_label(ctx: &Ctx, node_id: u64, conn: &Connection) {
    ensure_fabric_label(
        &ctx.fabric_labels,
        node_id,
        FABRIC_LABEL_DELAY,
        FABRIC_LABEL_TIMEOUT,
        || async {
            let fabrics = read_attr(conn, 0, CLUSTER_OPERATIONAL_CREDENTIALS, ATTR_FABRICS).await?;
            Ok(our_fabric_label(&fabrics, node_id))
        },
        || async {
            use matc::clusters::codec::operational_credential_cluster::encode_update_fabric_label;
            use matc::clusters::defs::{
                CLUSTER_ID_OPERATIONAL_CREDENTIALS,
                CLUSTER_OPERATIONAL_CREDENTIALS_CMD_ID_UPDATEFABRICLABEL as CMD_UPDATE_FABRIC_LABEL,
            };
            let payload = encode_update_fabric_label(ETIQUETTE_FABRIC_SERVEUR.to_string())?;
            let msg = conn
                .invoke_request(
                    0,
                    CLUSTER_ID_OPERATIONAL_CREDENTIALS,
                    CMD_UPDATE_FABRIC_LABEL,
                    &payload,
                )
                .await?;
            if let Some(sr) = &msg.status_report_info {
                bail!("rapport de statut {sr:?}");
            }
            parse_update_label_reply(msg.protocol_header.opcode, &msg.payload)
        },
    )
    .await;
}

/// Exécute `main` en lui adjoignant `side` (travail annexe) dans la même tâche : si la tâche est
/// abandonnée (oubli de l'appareil), `side` est abandonné avec elle, sans rien laisser tourner
/// derrière. Quand `side` se termine, il se range (`pending`) et `main` continue seul ; s'il
/// panique, la panique est journalisée et il se range de même : elle ne touche pas `main`.
async fn run_alongside<T>(
    main: impl std::future::Future<Output = T>,
    side: impl std::future::Future<Output = ()>,
) -> T {
    use futures_util::FutureExt;
    tokio::select! {
        out = main => out,
        () = async {
            if std::panic::AssertUnwindSafe(side).catch_unwind().await.is_err() {
                log::error!("travail annexe en panique : abandonné, la session continue");
            }
            std::future::pending::<()>().await;
        } => unreachable!("pending ne se termine pas"),
    }
}

/// Étiquette de fabric pendant `main` (l'écoute de la souscription), dans la même tâche que la
/// session : appelée seulement une fois la souscription établie, et arrêtée avec elle.
async fn alongside_fabric_label<T>(
    ctx: &Ctx,
    node_id: u64,
    conn: &Connection,
    main: impl std::future::Future<Output = T>,
) -> T {
    run_alongside(main, fabric_label(ctx, node_id, conn)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un appareil d'essai : ses attributs, et ceux qui ne répondent pas (combien de fois).
    #[derive(Default)]
    struct FakeNode {
        attrs: HashMap<(u16, u32, u32), Value>,
        silent: std::sync::Mutex<HashMap<(u16, u32, u32), u32>>,
        /// Ceux qui répondent FAILURE.
        failing: HashSet<(u16, u32, u32)>,
    }

    impl FakeNode {
        fn set(&mut self, ep: u16, cluster: u32, attr: u32, v: Value) -> &mut Self {
            self.attrs.insert((ep, cluster, attr), v);
            self
        }

        fn endpoint(&mut self, ep: u16, types: &[u64], servers: &[u32], parts: &[u16]) {
            let types = types
                .iter()
                .map(|t| (None, Value::Container(vec![(Some(0), Value::Unsigned(*t))])))
                .collect();
            let list = |l: Vec<u64>| {
                Value::Container(l.into_iter().map(|v| (None, Value::Unsigned(v))).collect())
            };
            self.set(ep, CLUSTER_DESCRIPTOR, 0, Value::Container(types));
            let servers = servers.iter().map(|c| u64::from(*c)).collect();
            self.set(ep, CLUSTER_DESCRIPTOR, 1, list(servers));
            let parts = parts.iter().map(|p| u64::from(*p)).collect();
            self.set(ep, CLUSTER_DESCRIPTOR, 3, list(parts));
        }

        fn silent(&self, ep: u16, cluster: u32, attr: u32, times: u32) {
            self.silent
                .lock()
                .unwrap()
                .insert((ep, cluster, attr), times);
        }

        /// Un pont (endpoint 1) qui expose un volet (3) et une prise (4).
        fn bridge() -> Self {
            let mut n = Self::default();
            n.endpoint(0, &[0x16], &[CLUSTER_POWER_SOURCE], &[1, 3, 4]);
            n.set(
                0,
                CLUSTER_POWER_SOURCE,
                ATTR_FEATURE_MAP,
                Value::Unsigned(2),
            );
            n.endpoint(1, &[DEVICE_TYPE_AGGREGATOR], &[], &[3, 4]);
            n.endpoint(
                3,
                &[0x0202],
                &[CLUSTER_BRIDGED_BASIC, CLUSTER_WINDOW_COVERING],
                &[],
            );
            n.set(
                3,
                CLUSTER_WINDOW_COVERING,
                ATTR_FEATURE_MAP,
                Value::Unsigned(5),
            );
            n.endpoint(4, &[0x010A], &[CLUSTER_BRIDGED_BASIC, CLUSTER_ON_OFF], &[]);
            n
        }
    }

    impl Attributes for FakeNode {
        async fn read(&self, ep: u16, cluster: u32, attr: u32) -> Result<Value> {
            let key = (ep, cluster, attr);
            if let Some(left) = self.silent.lock().unwrap().get_mut(&key) {
                if *left > 0 {
                    *left -= 1;
                    bail!("pas de réponse");
                }
            }
            if self.failing.contains(&key) {
                return Err(NoValue::Status(0x01).into());
            }
            // Attribut non pris en charge : une vraie réponse.
            let value = self.attrs.get(&key).cloned();
            value.ok_or_else(|| NoValue::Status(0x86).into())
        }
    }

    #[tokio::test]
    async fn a_description_without_an_answer_fails_instead_of_being_kept_as_true() {
        let node = FakeNode::bridge();
        let whole = describe(&node).await.unwrap();
        assert_eq!(whole.bridged.len(), 2);
        assert_eq!(whole.endpoints.battery_endpoint, Some(0));
        assert!(whole.bridged[0].endpoints.cover_position);
        let structural = [
            (1, CLUSTER_DESCRIPTOR, 0), // un pont pris pour un appareil simple
            (0, CLUSTER_DESCRIPTOR, 3),
            (0, CLUSTER_DESCRIPTOR, 1),
            (0, CLUSTER_POWER_SOURCE, ATTR_FEATURE_MAP), // une pile jamais suivie
        ];
        for (ep, cluster, attr) in structural {
            // Un échec isolé : un second essai suffit.
            node.silent(ep, cluster, attr, 1);
            let again = describe(&node).await.unwrap();
            assert_eq!(again.bridged, whole.bridged);
            assert_eq!(again.endpoints, whole.endpoints);
            // Toujours muet : rien à enregistrer.
            node.silent(ep, cluster, attr, 2);
            assert!(
                describe(&node).await.is_err(),
                "{ep}/{cluster:#x}/{attr:#x}"
            );
            node.silent(ep, cluster, attr, 0);
        }
    }

    #[tokio::test]
    async fn a_silent_name_never_blocks_a_description() {
        let node = FakeNode::bridge();
        for attr in [1, 3, 5] {
            node.silent(0, CLUSTER_BASIC_INFORMATION, attr, u32::MAX);
            node.silent(3, CLUSTER_BRIDGED_BASIC, attr, u32::MAX);
        }
        let found = describe(&node).await.unwrap();
        assert_eq!(found.bridged.len(), 2);
        assert_eq!(found.bridged[0].name, "Appareil 3");
        // Le nom vient plus tard.
        let mut node = FakeNode::bridge();
        let label = Value::Str("Volet salon".into());
        node.set(3, CLUSTER_BRIDGED_BASIC, 5, label);
        let stored = StoredNode {
            bridged: found.bridged,
            ..Default::default()
        };
        let named = missing_names(&node, &stored).await;
        assert_eq!(named.len(), 1);
        assert_eq!(named[0].0, 3);
        assert_eq!(named[0].1.label.as_deref(), Some("Volet salon"));
        // Pour le nœud lui-même aussi, sans effacer ce qu'on savait.
        let mut stored = StoredNode {
            node_id: 0x10,
            name: super::super::unnamed_node(0x10),
            vendor: Some("Marque".into()),
            ..Default::default()
        };
        let late = || Names {
            product: Some("Capteur".into()),
            ..Default::default()
        };
        // Un nom annoncé reste, même si le produit arrive après lui.
        let mut labelled = StoredNode {
            name: "Sonde du salon".into(),
            ..stored.clone()
        };
        fill_names(&mut labelled, late());
        assert_eq!(labelled.name, "Sonde du salon");
        assert_eq!(labelled.product.as_deref(), Some("Capteur"));
        fill_names(&mut stored, late());
        assert_eq!(stored.name, "Capteur");
        assert_eq!(stored.product.as_deref(), Some("Capteur"));
        assert_eq!(stored.vendor.as_deref(), Some("Marque"));
    }

    #[tokio::test]
    async fn a_silent_endpoint_of_the_bridge_itself_is_never_forgotten() {
        // La sonde du pont (2) n'est pas dans sa liste d'appareils exposés.
        let mut node = FakeNode::bridge();
        node.endpoint(0, &[0x16], &[CLUSTER_POWER_SOURCE], &[1, 2, 3, 4, 7, 8]);
        node.endpoint(2, &[0x0302], &[CLUSTER_TEMPERATURE], &[]);
        // Un volet composé, dont le moteur (8) n'est que dans sa propre liste.
        node.endpoint(1, &[DEVICE_TYPE_AGGREGATOR], &[], &[3, 4, 7]);
        node.endpoint(7, &[0x0202], &[CLUSTER_BRIDGED_BASIC], &[8]);
        node.endpoint(8, &[], &[CLUSTER_WINDOW_COVERING], &[]);
        let whole = describe(&node).await.unwrap();
        assert_eq!(whole.endpoints.temperature_endpoint, Some(2));
        assert_eq!(whole.bridged.len(), 3);
        node.silent(2, CLUSTER_DESCRIPTOR, 1, u32::MAX);
        assert!(describe(&node).await.is_err());
        node.silent(2, CLUSTER_DESCRIPTOR, 1, 0);
        node.silent(8, CLUSTER_DESCRIPTOR, 1, u32::MAX);
        let found = describe(&node).await.unwrap();
        assert_eq!(found.bridged.len(), 2);
        assert_eq!(found.endpoints, whole.endpoints);
    }

    #[tokio::test]
    async fn one_silent_device_does_not_block_its_bridge() {
        for (cluster, attr) in [
            (CLUSTER_DESCRIPTOR, 0),
            (CLUSTER_DESCRIPTOR, 1),
            (CLUSTER_DESCRIPTOR, 3),
            (CLUSTER_WINDOW_COVERING, ATTR_FEATURE_MAP),
        ] {
            let node = FakeNode::bridge();
            node.silent(3, cluster, attr, u32::MAX);
            let found = describe(&node).await.unwrap();
            let endpoints: Vec<u16> = found.bridged.iter().map(|b| b.endpoint).collect();
            assert_eq!(endpoints, [4], "{cluster:#x}/{attr:#x}");
            // Le pont ne prend pas les morceaux du muet pour les siens.
            assert_eq!(found.endpoints.cover_endpoint, None);
            assert!(found.silent.contains(&3));
            // Il répond de nouveau : trouvé à la session suivante.
            node.silent(3, cluster, attr, 0);
            let stored = StoredNode {
                bridged: found.bridged,
                ..Default::default()
            };
            let added = new_bridged(&node, &stored).await.unwrap();
            assert_eq!(added.len(), 1);
            assert!(added[0].endpoints.cover_position);
        }
    }

    #[tokio::test]
    async fn a_bridge_without_its_types_is_not_kept_as_a_simple_device() {
        // Attribut absent (0x86), puis FAILURE (0x01).
        let mut node = FakeNode::bridge();
        node.attrs.remove(&(1, CLUSTER_DESCRIPTOR, 0));
        assert!(describe(&node).await.is_err());
        node.failing.insert((1, CLUSTER_DESCRIPTOR, 0));
        assert!(describe(&node).await.is_err());
        node.failing.clear();
        node.failing
            .insert((0, CLUSTER_POWER_SOURCE, ATTR_FEATURE_MAP));
        assert!(describe(&node).await.is_err());
    }

    #[tokio::test]
    async fn the_search_starts_after_the_subscription_and_never_holds_it() {
        use std::sync::atomic::{AtomicU32, Ordering};
        let (started, reports) = (Notify::new(), AtomicU32::new(0));
        let follow = |started| {
            let reports = &reports;
            async move {
                let started: &Notify = started;
                started.notify_one();
                for _ in 0..3 {
                    tokio::task::yield_now().await;
                    reports.fetch_add(1, Ordering::SeqCst);
                }
                "fin de session"
            }
        };
        // Un appareil qui ne répond jamais : les rapports arrivent quand même.
        let stuck = std::future::pending::<bool>();
        let end = timeout(
            Duration::from_secs(5),
            search_alongside(follow(&started), &started, stuck),
        );
        assert_eq!(end.await.unwrap(), Some("fin de session"));
        assert_eq!(reports.load(Ordering::SeqCst), 3);
        // Rien de neuf : le suivi continue. Du neuf : il est à recommencer.
        let end = search_alongside(follow(&started), &started, async { false }).await;
        assert_eq!(end, Some("fin de session"));
        let end = search_alongside(
            async {
                started.notify_one();
                std::future::pending::<()>().await
            },
            &started,
            async { true },
        );
        assert_eq!(end.await, None);
        // Pas encore souscrit : la recherche attend.
        let silent = Notify::new();
        let searched = AtomicU32::new(0);
        let end = search_alongside(
            async {
                tokio::task::yield_now().await;
                "échec"
            },
            &silent,
            async {
                searched.fetch_add(1, Ordering::SeqCst);
                true
            },
        );
        assert_eq!(end.await, Some("échec"));
        assert_eq!(searched.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn a_busy_device_has_not_answered() {
        assert!(NoValue::Status(0x86).is_final());
        assert!(NoValue::Missing.is_final());
        assert!(!NoValue::Status(0x9C).is_final());
    }

    #[tokio::test]
    async fn a_device_added_to_a_bridge_is_found_and_none_is_ever_removed() {
        let mut node = FakeNode::bridge();
        let stored = StoredNode {
            bridged: describe(&node).await.unwrap().bridged,
            ..Default::default()
        };
        assert!(is_bridge(&stored));
        assert!(new_bridged(&node, &stored).await.unwrap().is_empty());
        // Un volet composé de plus : son moteur est sur un sous-endpoint.
        node.endpoint(0, &[0x16], &[CLUSTER_POWER_SOURCE], &[1, 3, 4, 7, 8]);
        node.endpoint(7, &[0x0202], &[CLUSTER_BRIDGED_BASIC], &[8]);
        node.endpoint(8, &[], &[CLUSTER_WINDOW_COVERING], &[]);
        node.set(
            7,
            CLUSTER_BRIDGED_BASIC,
            5,
            Value::Str("Volet bureau".into()),
        );
        let found = new_bridged(&node, &stored).await.unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(
            (found[0].endpoint, found[0].name.as_str()),
            (7, "Volet bureau")
        );
        assert_eq!(found[0].endpoints.cover_endpoint, Some(8));
        // Le moteur se tait : le volet n'est pas ajouté à moitié, et n'empêche pas une prise de l'être.
        node.endpoint(0, &[0x16], &[CLUSTER_POWER_SOURCE], &[1, 3, 4, 7, 8, 9]);
        node.endpoint(9, &[0x010A], &[CLUSTER_BRIDGED_BASIC, CLUSTER_ON_OFF], &[]);
        node.silent(8, CLUSTER_DESCRIPTOR, 1, 2);
        let found = new_bridged(&node, &stored).await.unwrap();
        assert_eq!(found.iter().map(|b| b.endpoint).collect::<Vec<_>>(), [9]);
        // À la session suivante, il répond.
        assert_eq!(new_bridged(&node, &stored).await.unwrap().len(), 2);
        // Un pont qui démarre n'annonce rien : rien n'est retiré, il n'y a que des ajouts.
        node.endpoint(0, &[0x16], &[], &[]);
        assert!(new_bridged(&node, &stored).await.unwrap().is_empty());
    }

    #[test]
    fn subscription_bounds_follow_power_and_reactivity() {
        let temp = [(1, CLUSTER_TEMPERATURE, ATTR_MEASURED_VALUE)];
        let temp_bat = [
            (1, CLUSTER_TEMPERATURE, ATTR_MEASURED_VALUE),
            (1, CLUSTER_HUMIDITY, ATTR_MEASURED_VALUE),
            (0, CLUSTER_POWER_SOURCE, ATTR_BAT_PERCENT_REMAINING),
        ];
        let contact = [
            (1, CLUSTER_BOOLEAN_STATE, ATTR_STATE_VALUE),
            (0, CLUSTER_POWER_SOURCE, ATTR_BAT_PERCENT_REMAINING),
        ];
        let plug = [(1, CLUSTER_ON_OFF, ATTR_ON_OFF)];
        let mixed = [
            (1, CLUSTER_TEMPERATURE, ATTR_MEASURED_VALUE),
            (2, CLUSTER_BOOLEAN_STATE, ATTR_STATE_VALUE),
        ];
        assert_eq!(subscription_bounds(true, &temp), (60, 900));
        assert_eq!(subscription_bounds(true, &temp_bat), (60, 900));
        assert_eq!(subscription_bounds(true, &contact), (10, 900));
        assert_eq!(subscription_bounds(false, &plug), (10, 300));
        assert_eq!(subscription_bounds(true, &mixed), (10, 900));
        // Cluster non classé : réactif par prudence.
        assert_eq!(subscription_bounds(false, &[(1, 0x9999, 0)]), (10, 300));
        // Lent mais sur secteur : plafond court.
        assert_eq!(subscription_bounds(false, &temp), (60, 300));
    }

    fn node_with_bridge() -> StoredNode {
        StoredNode {
            node_id: 0x10,
            endpoints: TrackedEndpoints {
                battery_endpoint: Some(0),
                ..Default::default()
            },
            bridged: vec![
                StoredBridgedDevice {
                    device_id: 0xFFFF_FFF0_0000_0001,
                    endpoint: 3,
                    endpoints: TrackedEndpoints {
                        cover_endpoint: Some(3),
                        cover_position: true,
                        ..Default::default()
                    },
                    ..Default::default()
                },
                StoredBridgedDevice {
                    device_id: 0xFFFF_FFF0_0000_0002,
                    endpoint: 4,
                    endpoints: TrackedEndpoints {
                        cover_endpoint: Some(5), // volet composé : moteur sur un sous-endpoint
                        cover_position: false,
                        ..Default::default()
                    },
                    ..Default::default()
                },
            ],
            ..Default::default()
        }
    }

    #[test]
    fn bridged_paths_and_routes() {
        let n = node_with_bridge();
        let paths = tracked_paths(&n);
        assert!(paths.contains(&(0, CLUSTER_POWER_SOURCE, ATTR_BAT_PERCENT_REMAINING)));
        assert!(paths.contains(&(3, CLUSTER_WINDOW_COVERING, ATTR_COVER_CURRENT_LIFT)));
        assert!(paths.contains(&(3, CLUSTER_WINDOW_COVERING, ATTR_COVER_OPERATIONAL_STATUS)));
        assert!(paths.contains(&(3, CLUSTER_BRIDGED_BASIC, ATTR_REACHABLE)));
        // Sans position connue : pas de souscription à la position.
        assert!(!paths.contains(&(5, CLUSTER_WINDOW_COVERING, ATTR_COVER_CURRENT_LIFT)));
        assert!(paths.contains(&(5, CLUSTER_WINDOW_COVERING, ATTR_COVER_OPERATIONAL_STATUS)));
        assert!(paths.contains(&(4, CLUSTER_BRIDGED_BASIC, ATTR_REACHABLE)));

        let routes = Routes::of(&n);
        assert_eq!(routes.device(0), 0x10);
        assert_eq!(routes.device(3), 0xFFFF_FFF0_0000_0001);
        assert_eq!(routes.device(4), 0xFFFF_FFF0_0000_0002);
        assert_eq!(routes.device(5), 0xFFFF_FFF0_0000_0002);
        assert_eq!(routes.device(9), 0x10);
    }

    #[test]
    fn device_type_names_for_covers_and_bridges() {
        assert_eq!(device_type_name(0x0202).as_deref(), Some("Volet / store"));
        assert_eq!(device_type_name(0x000E).as_deref(), Some("Passerelle"));
        assert_eq!(device_type_name(0x0013), None, "Bridged Node : utilitaire");
    }

    #[test]
    fn fresh_addresses_skip_the_stored_one() {
        let found = vec!["[fdb2::1]:5540".to_string(), "[2001::1]:5540".to_string()];
        assert_eq!(
            fresh_addresses("[2001::1]:5540", &found),
            vec!["[fdb2::1]:5540"]
        );
        assert_eq!(fresh_addresses("", &found).len(), 2);
        let twice = vec!["[fdb2::1]:5540".to_string(), "[fdb2::1]:5540".to_string()];
        assert_eq!(fresh_addresses("", &twice).len(), 1, "doublons écartés");
    }

    /// Faux transport : `plan` donne, par adresse, le délai puis le résultat.
    struct Fake {
        plan: Vec<(&'static str, u64, bool)>,
        started: std::sync::Mutex<Vec<String>>,
        dropped: std::sync::atomic::AtomicUsize,
    }
    struct DropGuard<'a>(&'a Fake);
    impl Drop for DropGuard<'_> {
        fn drop(&mut self) {
            self.0
                .dropped
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
    }
    impl Fake {
        fn new(plan: Vec<(&'static str, u64, bool)>) -> Self {
            Self {
                plan,
                started: Default::default(),
                dropped: Default::default(),
            }
        }
        async fn attempt(&self, address: String) -> Result<u32> {
            self.started.lock().unwrap().push(address.clone());
            let guard = DropGuard(self);
            let (_, ms, ok) = *self.plan.iter().find(|p| p.0 == address).unwrap();
            tokio::time::sleep(Duration::from_millis(ms)).await;
            std::mem::forget(guard);
            if ok {
                Ok(1)
            } else {
                bail!("échec {address}")
            }
        }
        fn started(&self) -> Vec<String> {
            self.started.lock().unwrap().clone()
        }
        fn dropped(&self) -> usize {
            self.dropped.load(std::sync::atomic::Ordering::SeqCst)
        }
    }

    const DEAD: &str = "[2001::1]:5540";
    const ULA: &str = "[fdb2::1]:5540";

    #[tokio::test]
    async fn healthy_stored_address_never_starts_discovery() {
        let fake = Fake::new(vec![(DEAD, 5, true)]);
        let called = std::sync::atomic::AtomicBool::new(false);
        let (_, addr) = connect_race(
            DEAD,
            Duration::from_secs(10),
            Duration::from_millis(50),
            |a| fake.attempt(a),
            || async {
                called.store(true, std::sync::atomic::Ordering::SeqCst);
                Ok(vec![ULA.to_string()])
            },
        )
        .await
        .unwrap();
        assert_eq!(addr, DEAD);
        assert!(!called.load(std::sync::atomic::Ordering::SeqCst));
    }

    #[tokio::test]
    async fn dead_stored_address_is_cancelled_when_mdns_differs() {
        // L'adresse mémorisée ne répond jamais (10 s) ; mDNS annonce l'ULA.
        let fake = Fake::new(vec![(DEAD, 10_000, false), (ULA, 5, true)]);
        let t = std::time::Instant::now();
        let (_, addr) = connect_race(
            DEAD,
            Duration::from_millis(30),
            Duration::from_millis(50),
            |a| fake.attempt(a),
            || async { Ok(vec![ULA.to_string()]) },
        )
        .await
        .unwrap();
        assert_eq!(addr, ULA);
        assert!(t.elapsed() < Duration::from_secs(2));
        assert_eq!(fake.started(), vec![DEAD, ULA]);
        assert_eq!(
            fake.dropped(),
            1,
            "l'essai mémorisé est annulé, pas orphelin"
        );
    }

    #[tokio::test]
    async fn failing_stored_address_starts_discovery_without_grace() {
        let fake = Fake::new(vec![(DEAD, 5, false), (ULA, 5, true)]);
        let t = std::time::Instant::now();
        let (_, addr) = connect_race(
            DEAD,
            Duration::from_secs(30),
            Duration::from_millis(50),
            |a| fake.attempt(a),
            || async { Ok(vec![ULA.to_string()]) },
        )
        .await
        .unwrap();
        assert_eq!(addr, ULA);
        assert!(t.elapsed() < Duration::from_secs(2));
    }

    #[tokio::test]
    async fn slow_but_announced_stored_address_still_wins() {
        // mDNS confirme l'adresse mémorisée : l'appareil à sommeil a le temps de répondre.
        let fake = Fake::new(vec![(DEAD, 200, true), (ULA, 10_000, false)]);
        let (_, addr) = connect_race(
            DEAD,
            Duration::from_millis(20),
            Duration::from_millis(50),
            |a| fake.attempt(a),
            || async { Ok(vec![DEAD.to_string(), ULA.to_string()]) },
        )
        .await
        .unwrap();
        assert_eq!(addr, DEAD);
        assert_eq!(fake.started(), vec![DEAD, ULA]);
        assert_eq!(
            fake.dropped(),
            1,
            "la fraîche lâchée, sans session conservée"
        );
    }

    #[tokio::test]
    async fn announced_stored_address_failing_falls_back_to_the_others() {
        let fake = Fake::new(vec![(DEAD, 80, false), (ULA, 5, true)]);
        let (_, addr) = connect_race(
            DEAD,
            Duration::from_millis(10),
            Duration::from_millis(50),
            |a| fake.attempt(a),
            || async { Ok(vec![DEAD.to_string(), ULA.to_string()]) },
        )
        .await
        .unwrap();
        assert_eq!(addr, ULA);
        assert_eq!(fake.started(), vec![DEAD, ULA]);
    }

    #[tokio::test]
    async fn slow_stored_address_survives_dead_mdns_addresses() {
        // Appareil à sommeil : la mémorisée répond en 400 ms, bien après la découverte ;
        // mDNS ne connaît que des adresses mortes (cache, réponse partielle).
        let dead2 = "[fdb2::2]:5540";
        let fake = Fake::new(vec![
            (DEAD, 400, true),
            (ULA, 10_000, false),
            (dead2, 10_000, false),
        ]);
        let t = std::time::Instant::now();
        let (_, addr) = connect_race(
            DEAD,
            Duration::from_millis(20),
            Duration::from_millis(50),
            |a| fake.attempt(a),
            || async { Ok(vec![ULA.to_string(), dead2.to_string()]) },
        )
        .await
        .unwrap();
        assert_eq!(addr, DEAD);
        assert!(t.elapsed() < Duration::from_secs(2));
        assert_eq!(fake.dropped(), 2, "les fraîches mortes sont lâchées");
    }

    #[tokio::test]
    async fn dead_first_fresh_address_does_not_block_the_second() {
        // Mémorisée en échec rapide, première fraîche muette (10 s), seconde bonne.
        let good = "[fdb2::2]:5540";
        let fake = Fake::new(vec![
            (DEAD, 5, false),
            (ULA, 10_000, false),
            (good, 5, true),
        ]);
        let t = std::time::Instant::now();
        let (_, addr) = connect_race(
            DEAD,
            Duration::from_secs(30),
            Duration::from_millis(50),
            |a| fake.attempt(a),
            || async { Ok(vec![ULA.to_string(), good.to_string()]) },
        )
        .await
        .unwrap();
        assert_eq!(addr, good);
        assert!(t.elapsed() < Duration::from_secs(2));
        assert_eq!(fake.started(), vec![DEAD, ULA, good]);
        assert_eq!(fake.dropped(), 1);
    }

    #[tokio::test]
    async fn no_stored_address_goes_straight_to_discovery() {
        let fake = Fake::new(vec![(ULA, 5, true)]);
        let (_, addr) = connect_race(
            "",
            Duration::from_secs(30),
            Duration::from_millis(50),
            |a| fake.attempt(a),
            || async { Ok(vec![ULA.to_string()]) },
        )
        .await
        .unwrap();
        assert_eq!(addr, ULA);
    }

    /// Coupure du 12/12/2026 : le cache mDNS rend l'ancienne adresse tant qu'il n'est pas
    /// renouvelé, alors que l'appareil en a changé.
    #[tokio::test]
    async fn address_changed_during_an_outage_is_found_after_renewal() {
        let fake = Fake::new(vec![(DEAD, 5, false), (ULA, 5, true)]);
        let cache = std::sync::Mutex::new(DEAD);
        let discover = || async { Ok(vec![cache.lock().unwrap().to_string()]) };
        let ms = Duration::from_millis;

        // Sans renouvellement, autant d'essais qu'on veut : toujours l'ancienne adresse.
        for _ in 0..3 {
            let r = connect_race(DEAD, ms(1), ms(1), |a| fake.attempt(a), discover).await;
            assert!(r.is_err());
        }
        assert_eq!(fake.started(), vec![DEAD; 3]);

        let (_, addr) = connect_or_renew(
            DEAD,
            ms(1),
            ms(1),
            |a| fake.attempt(a),
            discover,
            || async { *cache.lock().unwrap() = ULA },
        )
        .await
        .unwrap();
        assert_eq!(addr, ULA);
    }

    #[tokio::test]
    async fn renewal_is_skipped_on_success_and_useless_without_a_new_address() {
        let renewals = std::sync::atomic::AtomicUsize::new(0);
        let ms = Duration::from_millis;
        for (ok, expected) in [(true, 0), (false, 1)] {
            let fake = Fake::new(vec![(DEAD, 5, ok)]);
            let r = connect_or_renew(
                DEAD,
                ms(50),
                ms(1),
                |a| fake.attempt(a),
                || async { Ok(vec![DEAD.to_string()]) },
                || async {
                    renewals.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                },
            )
            .await;
            assert_eq!(r.is_ok(), ok);
            assert_eq!(fake.started(), vec![DEAD], "pas de second essai identique");
            assert_eq!(renewals.load(std::sync::atomic::Ordering::SeqCst), expected);
        }
    }

    #[tokio::test]
    async fn errors_are_combined_when_everything_fails() {
        let fake = Fake::new(vec![(DEAD, 5, false)]);
        let err = connect_race(
            DEAD,
            Duration::from_millis(5),
            Duration::from_millis(50),
            |a| fake.attempt(a),
            || async { bail!("introuvable en mDNS") },
        )
        .await
        .err()
        .unwrap();
        let msg = format!("{err:#}");
        assert!(
            msg.contains("échec") && msg.contains("introuvable en mDNS"),
            "{msg}"
        );
    }

    fn fabric_entry(node: u64, label: Option<&str>) -> (Option<u32>, Value) {
        let mut fields = vec![
            (Some(3), Value::Unsigned(1)),
            (Some(4), Value::Unsigned(node)),
        ];
        if let Some(l) = label {
            fields.push((Some(5), Value::Str(l.into())));
        }
        (None, Value::Container(fields))
    }

    #[test]
    fn our_fabric_label_picks_the_entry_of_our_node() {
        let list = Value::Container(vec![
            fabric_entry(7, Some("Autre contrôleur")),
            fabric_entry(42, Some("Ostal Server")),
        ]);
        assert_eq!(our_fabric_label(&list, 42).as_deref(), Some("Ostal Server"));
        assert_eq!(
            our_fabric_label(&list, 7).as_deref(),
            Some("Autre contrôleur")
        );
        assert_eq!(our_fabric_label(&list, 1), None);
        let empty = Value::Container(vec![fabric_entry(42, None)]);
        assert_eq!(our_fabric_label(&empty, 42).as_deref(), Some(""));
    }

    /// Faux appareil pour l'étiquette : compte les lectures et écritures.
    #[derive(Default)]
    struct FakeLabel {
        reads: std::sync::atomic::AtomicUsize,
        writes: std::sync::atomic::AtomicUsize,
    }
    impl FakeLabel {
        fn counts(&self) -> (usize, usize) {
            use std::sync::atomic::Ordering::SeqCst;
            (self.reads.load(SeqCst), self.writes.load(SeqCst))
        }
        async fn run(
            &self,
            done: &FabricLabels,
            current: Result<Option<String>, &'static str>,
            write: Result<LabelReply, &'static str>,
        ) {
            use std::sync::atomic::Ordering::SeqCst;
            ensure_fabric_label(
                done,
                1,
                Duration::ZERO,
                LIMIT,
                || async {
                    self.reads.fetch_add(1, SeqCst);
                    current.map_err(|e| anyhow!(e))
                },
                || async {
                    self.writes.fetch_add(1, SeqCst);
                    write.map_err(|e| anyhow!(e))
                },
            )
            .await;
        }
    }

    const LIMIT: Duration = Duration::from_secs(5);
    const ACCEPTED: Result<LabelReply, &str> = Ok(LabelReply::Accepted);

    fn refused() -> Result<LabelReply, &'static str> {
        Ok(LabelReply::Refused("LabelConflict".into()))
    }

    #[tokio::test]
    async fn fabric_label_is_written_once_per_device() {
        let done = FabricLabels::default();
        let fake = FakeLabel::default();
        fake.run(&done, Ok(Some("101".into())), ACCEPTED).await;
        assert_eq!(fake.counts(), (1, 1));
        // Deuxième connexion : plus aucun trafic.
        fake.run(&done, Ok(Some("101".into())), ACCEPTED).await;
        assert_eq!(fake.counts(), (1, 1));
        // Un autre appareil (autre identifiant) a son propre état dans le même FabricLabels.
        let (reads, writes) = (
            std::sync::atomic::AtomicUsize::new(0),
            std::sync::atomic::AtomicUsize::new(0),
        );
        ensure_fabric_label(
            &done,
            2,
            Duration::ZERO,
            LIMIT,
            || async {
                reads.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                Ok(Some(String::new()))
            },
            || async {
                writes.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                Ok(LabelReply::Accepted)
            },
        )
        .await;
        assert_eq!((reads.into_inner(), writes.into_inner()), (1, 1));
        assert!(done.is_done(1) && done.is_done(2));
    }

    #[tokio::test]
    async fn correct_label_is_not_rewritten() {
        let done = FabricLabels::default();
        let fake = FakeLabel::default();
        let current = Some(ETIQUETTE_FABRIC_SERVEUR.to_string());
        fake.run(&done, Ok(current), ACCEPTED).await;
        assert_eq!(fake.counts(), (1, 0), "lue, déjà bonne, pas d'écriture");
        assert!(done.is_done(1));
    }

    #[tokio::test]
    async fn failed_read_does_not_write() {
        let done = FabricLabels::default();
        let fake = FakeLabel::default();
        fake.run(&done, Err("pas de réponse"), ACCEPTED).await;
        assert_eq!(fake.counts(), (1, 0), "lecture en échec : aucune écriture");
        assert!(!done.is_done(1));
        // Notre entrée introuvable : pas d'écriture non plus.
        fake.run(&done, Ok(None), ACCEPTED).await;
        assert_eq!(fake.counts(), (2, 0));
        assert!(!done.is_done(1));
        // Reprise plus tard : la lecture réussit, l'écriture passe.
        fake.run(&done, Ok(Some(String::new())), ACCEPTED).await;
        assert_eq!(fake.counts(), (3, 1));
        assert!(done.is_done(1));
    }

    #[tokio::test]
    async fn refusal_is_final_for_this_process() {
        let done = FabricLabels::default();
        let fake = FakeLabel::default();
        fake.run(&done, Ok(Some(String::new())), refused()).await;
        assert_eq!(fake.counts(), (1, 1));
        assert!(done.is_done(1));
        // Plus aucun trafic aux connexions suivantes.
        fake.run(&done, Ok(Some(String::new())), ACCEPTED).await;
        assert_eq!(fake.counts(), (1, 1));
    }

    #[tokio::test]
    async fn transport_failures_are_capped_at_three_attempts() {
        let done = FabricLabels::default();
        let fake = FakeLabel::default();
        for _ in 0..FABRIC_LABEL_MAX_ATTEMPTS {
            fake.run(&done, Ok(Some(String::new())), Err("pas de réponse"))
                .await;
        }
        assert_eq!(fake.counts(), (3, 3));
        assert!(!done.is_done(1));
        // Quatrième connexion : plafond atteint, plus aucun trafic, même si l'appareil répondrait.
        fake.run(&done, Ok(Some(String::new())), ACCEPTED).await;
        assert_eq!(fake.counts(), (3, 3));
        // Les autres appareils ne sont pas touchés par ce plafond.
        assert!(done.may_try(2));
    }

    #[tokio::test]
    async fn stuck_label_gives_up_after_its_own_timeout() {
        let done = FabricLabels::default();
        let started = std::time::Instant::now();
        ensure_fabric_label(
            &done,
            1,
            Duration::ZERO,
            Duration::from_millis(30),
            || async { Ok(Some(String::new())) },
            || async {
                tokio::time::sleep(Duration::from_secs(30)).await;
                Ok(LabelReply::Accepted)
            },
        )
        .await;
        assert!(started.elapsed() < Duration::from_secs(5));
        assert!(!done.is_done(1));
        assert!(
            done.may_try(1),
            "un délai dépassé est retenté (2 essais restants)"
        );
    }

    /// Témoin : passe à `true` quand la future qui le porte est abandonnée.
    struct DropFlag(Arc<std::sync::atomic::AtomicBool>);
    impl Drop for DropFlag {
        fn drop(&mut self) {
            self.0.store(true, std::sync::atomic::Ordering::SeqCst);
        }
    }

    #[tokio::test]
    async fn label_work_stops_when_the_supervising_task_is_aborted() {
        let dropped = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = DropFlag(dropped.clone());
        let task = tokio::spawn(run_alongside(std::future::pending::<()>(), async move {
            let _flag = flag;
            std::future::pending::<()>().await;
        }));
        tokio::task::yield_now().await;
        assert!(!dropped.load(std::sync::atomic::Ordering::SeqCst));
        task.abort();
        let _ = task.await;
        assert!(
            dropped.load(std::sync::atomic::Ordering::SeqCst),
            "le travail annexe doit être abandonné avec la tâche"
        );
    }

    #[tokio::test]
    async fn side_finishing_first_does_not_affect_main() {
        let out = run_alongside(
            async {
                tokio::time::sleep(Duration::from_millis(50)).await;
                7
            },
            async {},
        )
        .await;
        assert_eq!(out, 7);
    }

    #[tokio::test]
    async fn panicking_side_does_not_stop_main() {
        let out = run_alongside(
            async {
                tokio::time::sleep(Duration::from_millis(50)).await;
                7
            },
            async {
                panic!("panique voulue du test");
            },
        )
        .await;
        assert_eq!(out, 7);
    }

    #[tokio::test]
    async fn main_result_is_returned_and_side_work_ends_with_it() {
        let dropped = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = DropFlag(dropped.clone());
        let out = run_alongside(async { 7 }, async move {
            let _flag = flag;
            std::future::pending::<()>().await;
        })
        .await;
        assert_eq!(out, 7);
        assert!(dropped.load(std::sync::atomic::Ordering::SeqCst));
    }

    /// Encode comme matc : InvokeResponseMessage { 1: [ InvokeResponseIB { ... } ], 0xFF: 10 }.
    /// `ib` écrit le contenu de l'InvokeResponseIB.
    fn invoke_response(ib: impl FnOnce(&mut matc::tlv::TlvBuffer)) -> Vec<u8> {
        let mut t = matc::tlv::TlvBuffer::new();
        t.write_anon_struct().unwrap();
        t.write_bool(0, false).unwrap(); // SuppressResponse
        t.write_array(1).unwrap();
        t.write_anon_struct().unwrap(); // InvokeResponseIB
        ib(&mut t);
        t.write_struct_end().unwrap();
        t.write_struct_end().unwrap(); // fin du tableau
        t.write_uint8(0xff, 10).unwrap();
        t.write_struct_end().unwrap();
        t.data
    }

    fn command_path(t: &mut matc::tlv::TlvBuffer, command: u32) {
        t.write_list(0).unwrap();
        t.write_uint16(0, 0).unwrap();
        t.write_uint32(1, 0x3E).unwrap();
        t.write_uint32(2, command).unwrap();
        t.write_struct_end().unwrap();
    }

    /// NOCResponse (commande 0x08) dans un CommandDataIB.
    fn noc_response(status: u8) -> Vec<u8> {
        invoke_response(|t| {
            t.write_struct(0).unwrap(); // CommandDataIB
            command_path(t, 0x08);
            t.write_struct(1).unwrap(); // champs
            t.write_uint8(0, status).unwrap(); // StatusCode
            t.write_uint8(1, 1).unwrap(); // FabricIndex
            t.write_struct_end().unwrap();
            t.write_struct_end().unwrap();
        })
    }

    /// Refus IM dans un CommandStatusIB.
    fn command_status(status: u8) -> Vec<u8> {
        invoke_response(|t| {
            t.write_struct(1).unwrap(); // CommandStatusIB
            command_path(t, 0x09);
            t.write_struct(1).unwrap(); // StatusIB
            t.write_uint8(0, status).unwrap();
            t.write_struct_end().unwrap();
            t.write_struct_end().unwrap();
        })
    }

    const INVOKE_RESP: u8 = Ph::INTERACTION_OPCODE_INVOKE_RESP;

    #[test]
    fn noc_response_ok_is_a_success() {
        let payload = noc_response(0);
        assert_eq!(
            parse_update_label_reply(INVOKE_RESP, &payload).unwrap(),
            LabelReply::Accepted
        );
        // Même chemin que celui de matc pour AddNOC ([1,0,0,1,0]) : on lit bien le StatusCode.
        let item = matc::tlv::decode_tlv(&payload).unwrap();
        assert_eq!(item.get_int(&[1, 0, 0, 1, 0]), Some(0));
        // L'ancien chemin (CommandStatusIB) n'y est pas : c'était la source du faux échec.
        assert!(item.get(&[1, 0, 1, 1]).is_none());
    }

    #[test]
    fn noc_response_label_conflict_is_a_final_refusal() {
        let reply = parse_update_label_reply(INVOKE_RESP, &noc_response(10)).unwrap();
        assert!(
            matches!(&reply, LabelReply::Refused(m) if m.contains("LabelConflict")),
            "{reply:?}"
        );
        let other = parse_update_label_reply(INVOKE_RESP, &noc_response(5)).unwrap();
        assert!(matches!(other, LabelReply::Refused(m) if m.contains("statut 5")));
    }

    #[test]
    fn im_status_errors_are_final_refusals() {
        // 0x81 UNSUPPORTED_COMMAND, 0x7E UNSUPPORTED_ACCESS.
        for status in [0x81u8, 0x7E] {
            let reply = parse_update_label_reply(INVOKE_RESP, &command_status(status)).unwrap();
            assert!(
                matches!(&reply, LabelReply::Refused(m) if m.contains(&format!("{status:#04x}"))),
                "{reply:?}"
            );
        }
        // Un succès IM nu reste un succès.
        assert_eq!(
            parse_update_label_reply(INVOKE_RESP, &command_status(0)).unwrap(),
            LabelReply::Accepted
        );
        // StatusResponse (message d'erreur de l'IM, sans InvokeResponse).
        let mut t = matc::tlv::TlvBuffer::new();
        t.write_anon_struct().unwrap();
        t.write_uint8(0, 0x85).unwrap();
        t.write_uint8(0xff, 10).unwrap();
        t.write_struct_end().unwrap();
        let reply = parse_update_label_reply(Ph::INTERACTION_OPCODE_STATUS_RESP, &t.data).unwrap();
        assert!(matches!(reply, LabelReply::Refused(m) if m.contains("0x85")));
    }

    #[test]
    fn malformed_replies_are_errors_not_refusals() {
        assert!(parse_update_label_reply(INVOKE_RESP, &[0x15, 0x18]).is_err());
        assert!(parse_update_label_reply(INVOKE_RESP, &[0x15]).is_err());
        assert!(
            parse_update_label_reply(Ph::INTERACTION_OPCODE_REPORT_DATA, &[0x15, 0x18]).is_err()
        );
        // NOCResponse sans StatusCode.
        let no_status = invoke_response(|t| {
            t.write_struct(0).unwrap();
            command_path(t, 0x08);
            t.write_struct(1).unwrap();
            t.write_struct_end().unwrap();
            t.write_struct_end().unwrap();
        });
        assert!(parse_update_label_reply(INVOKE_RESP, &no_status).is_err());
    }
}
