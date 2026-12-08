//! Extension « Météo extérieure » : la température, l'humidité et la pression dehors, relevées
//! toutes les 15 minutes auprès d'Open-Meteo (gratuit, sans clé).
//!
//! C'est la première sortie d'Ostal vers Internet : l'extension est **désactivée par défaut**, et
//! tant qu'elle l'est, aucun appel ne part. Une fois activée, deux appels seulement :
//! - le géocodage (`geocoding-api.open-meteo.com/v1/search`) quand on cherche le lieu : le texte
//!   saisi (ville ou code postal) part chez Open-Meteo ;
//! - le relevé (`api.open-meteo.com/v1/forecast`) : la latitude et la longitude du lieu choisi.
//!
//! Le HTTP passe par le `curl` du système, comme la box (`wifi/bbox.rs`) : environnement vide,
//! `--proto =https`, délai, taille bornée. Hors ligne ou en erreur, on **garde la dernière valeur**
//! avec son heure : jamais de panique, jamais de valeur inventée.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::{Changes, Descriptor, Extension, Settings};
use crate::descriptions::api::quoted;
use crate::security::write_secret;

pub const ID: &str = "weather";
pub const STATE_FILE: &str = "meteo.json";
/// Écart entre deux relevés réussis.
pub const POLL_EVERY_S: f64 = 15.0 * 60.0;
/// Après un échec, on réessaie plus tôt.
pub const RETRY_AFTER_S: f64 = 5.0 * 60.0;
const MAX_BYTES: usize = 256 * 1024;
const TIMEOUT: Duration = Duration::from_secs(10);

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "Météo extérieure",
    description: "Température, humidité et pression dehors, affichées sur le plan et l'accueil.",
    disclosure: "Une fois activée, Ostal interroge Open-Meteo (sur Internet) pour ce lieu : le \
texte cherché (ville ou code postal), puis la latitude et la longitude du lieu choisi, toutes \
les 15 minutes (au kilomètre près). Rien d'autre ne part. Désactivée, plus aucun appel.",
    secrets: &[],
    private_config: &[],
    normalize,
};

/// Un lieu choisi : de quoi interroger Open-Meteo.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Place {
    /// « Lyon, Rhône, France » : ce que l'interface affiche.
    pub name: String,
    pub latitude: f64,
    pub longitude: f64,
}

/// Un relevé. Une grandeur absente de la réponse reste `None`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Reading {
    /// °C.
    pub temperature: Option<f64>,
    /// % d'humidité relative.
    pub humidity: Option<f64>,
    /// hPa, au niveau de la station (`surface_pressure`).
    pub pressure: Option<f64>,
    /// Quand Ostal l'a relevé (secondes Unix).
    pub at: f64,
    /// La température des 7 derniers jours, une valeur par heure : paires `[t, °C]` (t en secondes
    /// Unix), triées, passées seulement. Venue du même appel que le relevé ; **jamais** sérialisée
    /// avec lui (`Weather` la garde à part, `GET /api/weather` la montre dans `hourly`).
    #[serde(skip)]
    pub hourly: Vec<(f64, f64)>,
}

/// Sept jours d'historique horaire, et un plafond de points : Open-Meteo en donne ~170.
const HOURLY_DAYS: f64 = 7.0;
const HOURLY_MAX: usize = 200;

/// Pourquoi un appel n'a rien donné.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WeatherError {
    /// Pas de réponse (hors ligne, délai, erreur HTTP).
    Unreachable,
    /// Réponse qui n'a pas la forme attendue.
    BadReply,
}

/// Qui parle à Open-Meteo : le vrai (`CurlWeather`), la démonstration ou un faux (essais).
pub trait WeatherApi: Send + Sync {
    /// Les lieux qui correspondent à ce texte (ville, code postal). Bloquant.
    fn search(&self, query: &str) -> Result<Vec<Place>, WeatherError>;
    /// Le relevé actuel à ce lieu. Bloquant.
    fn current(&self, latitude: f64, longitude: f64, now: f64) -> Result<Reading, WeatherError>;
}

/// Valide la configuration `{"place": {"name", "latitude", "longitude"} | null}` : rien d'autre
/// n'est gardé.
fn normalize(value: &Value) -> Result<Value, &'static str> {
    const BAD: &str = "Lieu invalide.";
    let obj = value.as_object().ok_or(BAD)?;
    if obj.keys().any(|k| k != "place") {
        return Err(BAD);
    }
    match obj.get("place") {
        None | Some(Value::Null) => Ok(json!({ "place": null })),
        Some(place) => {
            let latitude = place.get("latitude").and_then(Value::as_f64).ok_or(BAD)?;
            let longitude = place.get("longitude").and_then(Value::as_f64).ok_or(BAD)?;
            let name = place.get("name").and_then(Value::as_str).ok_or(BAD)?;
            let place = checked_place(name, latitude, longitude).ok_or(BAD)?;
            Ok(json!({ "place": place }))
        }
    }
}

fn checked_place(name: &str, latitude: f64, longitude: f64) -> Option<Place> {
    if !(latitude.is_finite() && longitude.is_finite())
        || !(-90.0..=90.0).contains(&latitude)
        || !(-180.0..=180.0).contains(&longitude)
    {
        return None;
    }
    let name = clean(name, 120);
    if name.is_empty() {
        return None;
    }
    Some(Place {
        name,
        // Deux décimales : environ un kilomètre, assez pour la météo, sans plus de précision
        // que nécessaire sur l'endroit où habite la maison.
        latitude: round2(latitude),
        longitude: round2(longitude),
    })
}

fn round2(x: f64) -> f64 {
    (x * 1e2).round() / 1e2
}

fn clean(text: &str, max: usize) -> String {
    text.chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .chars()
        .take(max)
        .collect()
}

/// Le lieu de la configuration, s'il y en a un.
pub fn place_of(config: &Value) -> Option<Place> {
    serde_json::from_value(config.get("place")?.clone()).ok()
}

// ---- analyse des réponses --------------------------------------------------------------------

/// Les lieux d'une réponse de géocodage. `results` absent : aucun lieu (liste vide). Un lieu sans
/// nom ou aux coordonnées impossibles est écarté.
pub fn parse_search(body: &[u8]) -> Option<Vec<Place>> {
    let value: Value = serde_json::from_slice(body).ok()?;
    if !value.is_object() {
        return None;
    }
    let Some(list) = value.get("results") else {
        return Some(Vec::new());
    };
    let mut places = Vec::new();
    for item in list.as_array()? {
        let text = |key: &str| {
            item.get(key)
                .and_then(Value::as_str)
                .map(|t| clean(t, 80))
                .filter(|t| !t.is_empty())
        };
        let (Some(name), Some(lat), Some(lon)) = (
            text("name"),
            item.get("latitude").and_then(Value::as_f64),
            item.get("longitude").and_then(Value::as_f64),
        ) else {
            continue;
        };
        let mut label = vec![name];
        for key in ["admin1", "country"] {
            if let Some(part) = text(key) {
                if !label.contains(&part) {
                    label.push(part);
                }
            }
        }
        if let Some(place) = checked_place(&label.join(", "), lat, lon) {
            places.push(place);
        }
    }
    Some(places)
}

/// Le relevé d'une réponse de prévision (`current`). `None` : pas la forme attendue, ou aucune
/// grandeur plausible.
pub fn parse_current(body: &[u8], now: f64) -> Option<Reading> {
    let value: Value = serde_json::from_slice(body).ok()?;
    let current = value.get("current")?.as_object()?;
    let pick = |key: &str, lo: f64, hi: f64| {
        current
            .get(key)
            .and_then(Value::as_f64)
            .filter(|v| v.is_finite() && (lo..=hi).contains(v))
    };
    let reading = Reading {
        temperature: pick("temperature_2m", -90.0, 65.0),
        humidity: pick("relative_humidity_2m", 0.0, 100.0),
        pressure: pick("surface_pressure", 300.0, 1100.0),
        at: now,
        hourly: Vec::new(),
    };
    (reading.temperature.is_some() || reading.humidity.is_some() || reading.pressure.is_some())
        .then_some(reading)
}

/// La série horaire d'une réponse de prévision (`hourly.time` en secondes Unix et
/// `hourly.temperature_2m`, d'où `timeformat=unixtime`). Écarte les valeurs nulles ou absurdes (mêmes
/// bornes que le relevé), le futur (`t > now`) et ce qui a plus de 7 jours ; trie par heure, arrondit
/// à 0,1 °C et garde au plus les 200 dernières heures. Pas la bonne forme : série vide, jamais d'erreur.
pub fn parse_hourly(body: &[u8], now: f64) -> Vec<(f64, f64)> {
    let Ok(value) = serde_json::from_slice::<Value>(body) else {
        return Vec::new();
    };
    let list = |key: &str| value.pointer(&format!("/hourly/{key}"))?.as_array();
    let (Some(times), Some(temps)) = (list("time"), list("temperature_2m")) else {
        return Vec::new();
    };
    let oldest = now - HOURLY_DAYS * 86400.0;
    let mut series: Vec<(f64, f64)> = times
        .iter()
        .zip(temps)
        .filter_map(|(t, c)| Some((t.as_f64()?, c.as_f64()?)))
        .filter(|(t, c)| {
            t.is_finite()
                && (oldest..=now).contains(t)
                && c.is_finite()
                && (-90.0..=65.0).contains(c)
        })
        .map(|(t, c)| (t, (c * 10.0).round() / 10.0))
        .collect();
    series.sort_by(|a, b| a.0.total_cmp(&b.0));
    series.drain(..series.len().saturating_sub(HOURLY_MAX));
    series
}

// ---- le vrai Open-Meteo, par curl ------------------------------------------------------------

#[derive(Default)]
pub struct CurlWeather;

impl CurlWeather {
    fn get(url: &str) -> Result<Vec<u8>, WeatherError> {
        let config = format!(
            "url = {}\nheader = \"Accept: application/json\"\nheader = \"Expect:\"\n",
            quoted(url).map_err(|_| WeatherError::Unreachable)?
        );
        let reply = crate::curl::run(&config, TIMEOUT, "=https", MAX_BYTES)
            .map_err(|_| WeatherError::Unreachable)?;
        if reply.status != 200 {
            return Err(WeatherError::Unreachable);
        }
        Ok(reply.body)
    }
}

impl WeatherApi for CurlWeather {
    fn search(&self, query: &str) -> Result<Vec<Place>, WeatherError> {
        let query = clean(query, 100);
        if query.chars().count() < 2 {
            return Ok(Vec::new());
        }
        let url = format!(
            "https://geocoding-api.open-meteo.com/v1/search?count=8&language=fr&format=json&name={}",
            utf8_percent_encode(&query, NON_ALPHANUMERIC)
        );
        parse_search(&Self::get(&url)?).ok_or(WeatherError::BadReply)
    }

    fn current(&self, latitude: f64, longitude: f64, now: f64) -> Result<Reading, WeatherError> {
        let url = format!(
            "https://api.open-meteo.com/v1/forecast?latitude={latitude:.2}&longitude={longitude:.2}\
&current=temperature_2m,relative_humidity_2m,surface_pressure\
&hourly=temperature_2m&past_days=7&forecast_days=1&timeformat=unixtime"
        );
        // Un seul appel : le relevé et la série horaire viennent de la même réponse.
        let body = Self::get(&url)?;
        let mut reading = parse_current(&body, now).ok_or(WeatherError::BadReply)?;
        reading.hourly = parse_hourly(&body, now);
        Ok(reading)
    }
}

/// Une série plausible et déterministe : une sinusoïde jour/nuit (maximum vers 15 h UTC, 8 à 16 °C)
/// sur les 7 derniers jours, une valeur par heure pleine passée.
fn demo_hourly(now: f64) -> Vec<(f64, f64)> {
    let last = (now / 3600.0).floor() * 3600.0;
    (0..HOURLY_DAYS as usize * 24)
        .rev()
        .map(|k| {
            let t = last - k as f64 * 3600.0;
            let day = (t / 86400.0).fract() - 0.375;
            (
                t,
                ((12.0 + 4.0 * (std::f64::consts::TAU * day).sin()) * 10.0).round() / 10.0,
            )
        })
        .collect()
}

/// La démonstration : jamais de réseau, des valeurs fixes.
pub struct DemoWeather;

impl WeatherApi for DemoWeather {
    fn search(&self, _query: &str) -> Result<Vec<Place>, WeatherError> {
        Ok(vec![Place {
            name: "Ville d'essai, France".into(),
            latitude: 45.0,
            longitude: 5.0,
        }])
    }

    fn current(&self, _lat: f64, _lon: f64, now: f64) -> Result<Reading, WeatherError> {
        Ok(Reading {
            temperature: Some(12.5),
            humidity: Some(70.0),
            pressure: Some(1015.0),
            at: now,
            hourly: demo_hourly(now),
        })
    }
}

// ---- l'état : dernier relevé, échec, prochain tour -------------------------------------------

#[derive(Default, Serialize, Deserialize)]
struct Saved {
    #[serde(default)]
    reading: Option<Reading>,
    /// Le lieu du relevé : un relevé d'un autre lieu ne se relit jamais.
    #[serde(default)]
    place: Option<Place>,
    /// La série horaire (champ ajouté après coup : un ancien fichier sans elle se relit).
    #[serde(default)]
    hourly: Vec<(f64, f64)>,
}

#[derive(Default)]
struct Inner {
    reading: Option<Reading>,
    /// Comme le relevé : gardée telle quelle quand un appel échoue, oubliée avec lui.
    hourly: Vec<(f64, f64)>,
    place: Option<Place>,
    /// Le dernier relevé a échoué : la valeur gardée est donc périmée.
    failing: bool,
    last_attempt: Option<f64>,
    /// Augmente à chaque changement de configuration : un relevé parti avant (lieu changé,
    /// extension éteinte pendant l'appel) est jeté à son retour.
    generation: u64,
}

impl Inner {
    fn due(&self, now: f64) -> bool {
        match self.last_attempt {
            None => true,
            Some(at) => {
                let gap = if self.failing {
                    RETRY_AFTER_S
                } else {
                    POLL_EVERY_S
                };
                // Une horloge qui recule ne bloque pas le relevé.
                now < at || now - at >= gap
            }
        }
    }
}

/// Ce que l'API montre de la météo.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Status {
    pub place: Option<String>,
    pub reading: Option<Reading>,
    /// Le dernier relevé a échoué : `reading` est la dernière valeur connue, à son heure.
    pub failing: bool,
    /// La série horaire des 7 derniers jours, pour `hourly` de `GET /api/weather`. Absente de
    /// `status` des extensions (`skip`) : elle pèse ~4 Ko.
    #[serde(skip)]
    pub hourly: Vec<(f64, f64)>,
}

pub struct Weather {
    dir: Option<PathBuf>,
    api: Arc<dyn WeatherApi>,
    inner: Mutex<Inner>,
    /// Un seul relevé à la fois.
    poll_lock: Mutex<()>,
}

impl Weather {
    pub fn new(dir: Option<&Path>, api: Arc<dyn WeatherApi>) -> Self {
        let saved: Saved = dir
            .and_then(|d| std::fs::read(d.join(STATE_FILE)).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        Self {
            dir: dir.map(Path::to_path_buf),
            api,
            inner: Mutex::new(Inner {
                reading: saved.reading,
                hourly: {
                    let mut hourly = saved.hourly;
                    hourly.retain(|(t, c)| t.is_finite() && c.is_finite());
                    hourly.drain(..hourly.len().saturating_sub(HOURLY_MAX));
                    hourly
                },
                place: saved.place,
                ..Inner::default()
            }),
            poll_lock: Mutex::new(()),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn api(&self) -> Arc<dyn WeatherApi> {
        self.api.clone()
    }

    /// Ce que l'API en montre : rien tant que l'extension est éteinte ou sans lieu.
    pub fn view(&self, enabled: bool, place: Option<&Place>) -> Status {
        let inner = self.lock();
        let Some(place) = place.filter(|_| enabled) else {
            return Status {
                place: None,
                reading: None,
                failing: false,
                hourly: Vec::new(),
            };
        };
        let same = inner.place.as_ref() == Some(place);
        Status {
            place: Some(place.name.clone()),
            reading: inner.reading.clone().filter(|_| same),
            failing: inner.failing && same,
            hourly: if same {
                inner.hourly.clone()
            } else {
                Vec::new()
            },
        }
    }

    /// La configuration a changé (activée, éteinte, autre lieu) : on oublie ce qui ne vaut plus, on
    /// invalide les relevés en vol et on relève au prochain tour.
    pub fn reset(&self, enabled: bool, place: Option<&Place>) {
        let mut inner = self.lock();
        if !enabled || inner.place.as_ref() != place {
            inner.reading = None;
            inner.hourly.clear();
        }
        inner.place = place.cloned();
        inner.failing = false;
        inner.last_attempt = None;
        inner.generation += 1;
        self.save(&inner);
    }

    /// Au démarrage : l'état gardé sur disque doit répondre à la configuration, sinon on repart de
    /// zéro (activée hors ligne, `meteo.json` absent ou d'un autre lieu, extension éteinte).
    pub fn reconcile(&self, enabled: bool, place: Option<&Place>) {
        let matches = {
            let inner = self.lock();
            enabled && inner.place.as_ref() == place
        };
        if !matches {
            self.reset(enabled, place);
        }
    }

    /// Est-il temps de relever ?
    pub fn due(&self, now: f64) -> bool {
        self.lock().due(now)
    }

    /// Un relevé si l'extension est active, qu'un lieu est choisi et qu'il est temps. Bloquant.
    /// `true` : un appel est parti. Ne panique jamais.
    pub fn poll(&self, now: f64, enabled: bool, place: Option<&Place>) -> bool {
        let _one_at_a_time = match self.poll_lock.try_lock() {
            Ok(guard) => guard,
            Err(std::sync::TryLockError::Poisoned(p)) => p.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => return false,
        };
        let Some(place) = place.filter(|_| enabled) else {
            return false;
        };
        let generation = {
            let inner = self.lock();
            // Pas (encore) accordé à ce lieu (réglage en cours) : on attend le prochain tour.
            if inner.place.as_ref() != Some(place) || !inner.due(now) {
                return false;
            }
            inner.generation
        };
        let result = self.api().current(place.latitude, place.longitude, now);
        let failed = result.as_ref().err().copied();
        // Une ligne au journal seulement quand l'état de santé change (jamais le lieu).
        if self.record(generation, now, result) == Some(true) {
            match failed {
                None => log::info!("météo : relevé rétabli"),
                Some(why) => log::warn!(
                    "météo : relevé impossible ({}), dernière valeur gardée",
                    match why {
                        WeatherError::Unreachable => "pas de réponse d'Open-Meteo",
                        WeatherError::BadReply => "réponse inattendue",
                    }
                ),
            }
        }
        true
    }

    /// Note le résultat d'une tentative partie à la génération `generation`. Une erreur garde la
    /// dernière valeur. `None` : la configuration a changé pendant l'appel, ce résultat ne vaut
    /// plus. `Some(true)` : l'état de santé a changé (pour le journal).
    pub fn record(
        &self,
        generation: u64,
        now: f64,
        result: Result<Reading, WeatherError>,
    ) -> Option<bool> {
        let mut inner = self.lock();
        if inner.generation != generation {
            return None;
        }
        inner.last_attempt = Some(now);
        let was_failing = inner.failing;
        let ok = result.is_ok();
        match result {
            Ok(mut reading) => {
                inner.hourly = std::mem::take(&mut reading.hourly);
                inner.reading = Some(reading);
                inner.failing = false;
                self.save(&inner);
            }
            Err(_) => inner.failing = true,
        }
        Some(was_failing == ok)
    }

    /// Écrit (ou efface) `meteo.json`. Appelé **sous le verrou de l'état** : les écritures ne
    /// s'entrecroisent pas (elles partagent le même fichier temporaire).
    fn save(&self, inner: &Inner) {
        let Some(dir) = &self.dir else { return };
        let path = dir.join(STATE_FILE);
        let result = if inner.reading.is_none() {
            match std::fs::remove_file(&path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
                _ => Ok(()),
            }
        } else {
            serde_json::to_vec(&Saved {
                reading: inner.reading.clone(),
                place: inner.place.clone(),
                hourly: inner.hourly.clone(),
            })
            .map_err(anyhow::Error::from)
            .and_then(|b| write_secret(&path, &b))
        };
        if let Err(e) = result {
            log::warn!("météo : relevé non gardé sur disque : {e:#}");
        }
    }
}

impl Extension for Weather {
    fn status(&self, enabled: bool, config: &Value) -> Value {
        serde_json::to_value(self.view(enabled, place_of(config).as_ref())).unwrap_or(Value::Null)
    }

    fn start(&self, settings: &Settings) {
        self.reconcile(settings.enabled, place_of(settings.config).as_ref());
    }

    fn on_change(&self, settings: &Settings, _changes: &Changes) {
        self.reset(settings.enabled, place_of(settings.config).as_ref());
    }

    fn tick(&self, now: f64, settings: &Settings) -> bool {
        self.poll(now, settings.enabled, place_of(settings.config).as_ref())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    const FORECAST: &str = include_str!("fixtures/forecast.json");
    const GEOCODING: &str = include_str!("fixtures/geocoding.json");
    const EMPTY: &str = include_str!("fixtures/geocoding-empty.json");

    #[test]
    fn parses_the_recorded_forecast() {
        let r = parse_current(FORECAST.as_bytes(), 42.0).unwrap();
        assert_eq!(r.temperature, Some(7.4));
        assert_eq!(r.humidity, Some(82.0));
        assert_eq!(r.pressure, Some(1013.6));
        assert_eq!(r.at, 42.0);
    }

    #[test]
    fn parses_the_recorded_hourly_series() {
        // 9 heures dans la fixture : une nulle (écartée) et deux dans le futur (écartées).
        let now = 1764250800.0;
        let series = parse_hourly(FORECAST.as_bytes(), now);
        assert_eq!(
            series,
            vec![
                (1764226800.0, 5.0),
                (1764230400.0, 5.5),
                (1764237600.0, 6.3),
                (1764241200.0, 7.0),
                (1764244800.0, 7.4),
                (1764248400.0, 9.9),
            ]
        );
        // Une heure plus tard, le futur d'avant est passé : il entre.
        assert_eq!(parse_hourly(FORECAST.as_bytes(), 1764252000.0).len(), 7);
        // Le relevé courant, lui, ne porte pas la série à l'extérieur.
        assert!(parse_current(FORECAST.as_bytes(), now)
            .unwrap()
            .hourly
            .is_empty());
    }

    #[test]
    fn hourly_series_is_sorted_bounded_and_forgiving() {
        let now = 1_000_000.0;
        let body = format!(
            r#"{{"hourly":{{"time":[{t3},{t1},{old},{t2},{t4},{t5},{t6}],"temperature_2m":[3.0,1.04,9.0,2.0,"x",200,-100]}}}}"#,
            t1 = 900_000,
            t2 = 950_000,
            t3 = 990_000,
            t4 = 960_000,
            t5 = 970_000,
            t6 = 980_000,
            old = 1_000_000.0 as i64 - 8 * 86400,
        );
        // Triée, arrondie à 0,1 ; l'ancienne (8 jours), le texte et les absurdes (200, -100) sont écartés.
        assert_eq!(
            parse_hourly(body.as_bytes(), now),
            vec![(900_000.0, 1.0), (950_000.0, 2.0), (990_000.0, 3.0)]
        );
        // Pas la bonne forme, ou séries de longueurs différentes : jamais de panique.
        for bad in [
            &b"<html>"[..],
            b"[]",
            b"{}",
            br#"{"hourly":{"time":3}}"#,
            br#"{"hourly":{"time":[1],"temperature_2m":null}}"#,
            br#"{"hourly":{"time":[],"temperature_2m":[]}}"#,
        ] {
            assert!(parse_hourly(bad, now).is_empty());
        }
        let ragged = br#"{"hourly":{"time":[900000,950000],"temperature_2m":[1.0]}}"#;
        assert_eq!(parse_hourly(ragged, now), vec![(900_000.0, 1.0)]);
        // Plafond : au plus 200 points, les plus récents.
        let times: Vec<String> = (0..300)
            .map(|i| (now as i64 - 3600 * (300 - i)).to_string())
            .collect();
        let temps = vec!["5"; 300].join(",");
        let long = format!(
            r#"{{"hourly":{{"time":[{}],"temperature_2m":[{temps}]}}}}"#,
            times.join(",")
        );
        let capped = parse_hourly(long.as_bytes(), now);
        assert_eq!(capped.len(), 168, "7 jours seulement, sous le plafond");
        let wide: Vec<String> = (0..300)
            .map(|i| (now as i64 - 1800 * (300 - i)).to_string())
            .collect();
        let wide = format!(
            r#"{{"hourly":{{"time":[{}],"temperature_2m":[{temps}]}}}}"#,
            wide.join(",")
        );
        assert_eq!(parse_hourly(wide.as_bytes(), now).len(), 200);
    }

    #[test]
    fn the_demo_series_is_plausible_and_deterministic() {
        let now = 1764250800.0;
        let a = demo_hourly(now);
        assert_eq!(a, demo_hourly(now));
        assert_eq!(a.len(), 168);
        assert!(a.windows(2).all(|w| w[1].0 - w[0].0 == 3600.0));
        assert!(a.last().unwrap().0 <= now && now - a.last().unwrap().0 < 3600.0);
        assert!(a.iter().all(|(_, c)| (8.0..=16.0).contains(c)));
        let (lo, hi) = a.iter().fold((99.0_f64, -99.0_f64), |(l, h), (_, c)| {
            (l.min(*c), h.max(*c))
        });
        assert!(hi - lo > 6.0, "un vrai cycle jour/nuit");
    }

    #[test]
    fn forecast_with_missing_or_absurd_values() {
        let body =
            br#"{"current":{"temperature_2m":null,"relative_humidity_2m":55,"surface_pressure":5}}"#;
        let r = parse_current(body, 1.0).unwrap();
        assert_eq!(
            (r.temperature, r.humidity, r.pressure),
            (None, Some(55.0), None)
        );
        // Rien d'exploitable, ou pas la bonne forme : jamais de relevé.
        assert!(parse_current(br#"{"current":{"temperature_2m":null}}"#, 1.0).is_none());
        assert!(parse_current(br#"{"error":true,"reason":"x"}"#, 1.0).is_none());
        assert!(parse_current(b"<html>", 1.0).is_none());
        assert!(parse_current(b"[]", 1.0).is_none());
    }

    #[test]
    fn parses_the_recorded_geocoding() {
        let places = parse_search(GEOCODING.as_bytes()).unwrap();
        // La 3e ville a une latitude impossible : écartée ; la 1re garde région et pays.
        assert_eq!(places.len(), 2);
        assert_eq!(places[0].name, "Lyon, Auvergne-Rhône-Alpes, France");
        // Deux décimales (environ un kilomètre) : pas plus précis que nécessaire.
        assert_eq!((places[0].latitude, places[0].longitude), (45.75, 4.85));
        assert_eq!(places[1].name, "Lyon, Géorgie, États-Unis");
    }

    #[test]
    fn geocoding_without_result_is_an_empty_list() {
        assert_eq!(parse_search(EMPTY.as_bytes()), Some(Vec::new()));
        assert!(parse_search(b"nope").is_none());
        assert!(parse_search(br#"{"results":3}"#).is_none());
    }

    #[test]
    fn config_is_checked_and_cleaned() {
        let ok = normalize(
            &json!({"place": {"name": " Lyon\u{7} ", "latitude": 45.74846, "longitude": 4.84671}}),
        )
        .unwrap();
        assert_eq!(ok["place"]["name"], "Lyon");
        assert_eq!(ok["place"]["latitude"], 45.75);
        assert_eq!(normalize(&json!({})).unwrap(), json!({"place": null}));
        for bad in [
            json!({"place": {"name": "X", "latitude": 91, "longitude": 0}}),
            json!({"place": {"name": "", "latitude": 1, "longitude": 0}}),
            json!({"place": {"name": "X", "latitude": 1}}),
            json!({"place": null, "extra": 1}),
            json!("Lyon"),
        ] {
            assert!(normalize(&bad).is_err(), "{bad}");
        }
    }

    fn lyon() -> Place {
        Place {
            name: "Lyon".into(),
            latitude: 45.75,
            longitude: 4.85,
        }
    }

    /// Compte ses appels ; peut être mis « hors ligne ».
    #[derive(Default)]
    struct Fake {
        reads: AtomicUsize,
        offline: AtomicBool,
    }
    impl WeatherApi for Fake {
        fn search(&self, q: &str) -> Result<Vec<Place>, WeatherError> {
            DemoWeather.search(q)
        }
        fn current(&self, la: f64, lo: f64, now: f64) -> Result<Reading, WeatherError> {
            self.reads.fetch_add(1, Ordering::SeqCst);
            if self.offline.load(Ordering::SeqCst) {
                return Err(WeatherError::Unreachable);
            }
            DemoWeather.current(la, lo, now)
        }
    }

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ostal-meteo-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn keeps_the_last_value_when_the_call_fails() {
        let api = Arc::new(Fake::default());
        let w = Weather::new(None, api.clone());
        w.reset(true, Some(&lyon()));
        assert!(w.poll(100.0, true, Some(&lyon())));
        let good = w.view(true, Some(&lyon())).reading.unwrap();
        assert!(!w.poll(200.0, true, Some(&lyon())), "pas avant 15 minutes");
        // Hors ligne : la valeur reste, avec son heure, marquée périmée ; réessai plus tôt.
        api.offline.store(true, Ordering::SeqCst);
        assert!(w.poll(100.0 + POLL_EVERY_S, true, Some(&lyon())));
        let status = w.view(true, Some(&lyon()));
        assert!(status.failing);
        assert_eq!(status.reading, Some(good));
        let t = 100.0 + POLL_EVERY_S;
        assert!(!w.poll(t + RETRY_AFTER_S - 1.0, true, Some(&lyon())));
        assert!(w.poll(t + RETRY_AFTER_S, true, Some(&lyon())));
        // Une horloge qui recule ne bloque rien.
        assert!(w.due(0.0));
        // Le « hors ligne » ne s'applique plus à un autre lieu.
        let other = Place {
            name: "Paris".into(),
            ..lyon()
        };
        assert!(!w.view(true, Some(&other)).failing);
    }

    #[test]
    fn a_reading_never_outlives_its_place_or_the_switch() {
        let w = Weather::new(None, Arc::new(Fake::default()));
        w.reset(true, Some(&lyon()));
        assert!(w.poll(1.0, true, Some(&lyon())));
        assert!(w.view(true, Some(&lyon())).reading.is_some());
        // Éteinte : rien à montrer, et plus rien en mémoire.
        assert_eq!(w.view(false, Some(&lyon())).reading, None);
        w.reset(false, Some(&lyon()));
        w.reset(true, Some(&lyon()));
        assert_eq!(w.view(true, Some(&lyon())).reading, None);
    }

    #[test]
    fn a_reading_in_flight_is_dropped_when_the_config_changes() {
        let dir = temp("flight");
        let w = Weather::new(Some(&dir), Arc::new(Fake::default()));
        w.reset(true, Some(&lyon()));
        let generation = w.lock().generation;
        // L'extension est éteinte pendant l'appel : le résultat revenu est jeté, rien n'est réécrit.
        w.reset(false, Some(&lyon()));
        let late = parse_current(FORECAST.as_bytes(), 9.0).unwrap();
        assert_eq!(w.record(generation, 9.0, Ok(late)), None);
        assert_eq!(w.view(true, Some(&lyon())).reading, None);
        assert!(!dir.join(STATE_FILE).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_hourly_series_is_kept_apart_and_follows_the_reading() {
        let dir = temp("hourly");
        let w = Weather::new(Some(&dir), Arc::new(Fake::default()));
        w.reset(true, Some(&lyon()));
        assert!(
            w.view(true, Some(&lyon())).hourly.is_empty(),
            "rien avant le relevé"
        );
        assert!(w.poll(1_764_250_800.0, true, Some(&lyon())));
        let status = w.view(true, Some(&lyon()));
        assert_eq!(status.hourly.len(), 168);
        // Ni dans le relevé, ni dans le statut des extensions (taille) : seulement dans `hourly`.
        assert!(status.reading.as_ref().unwrap().hourly.is_empty());
        let json = serde_json::to_value(&status).unwrap();
        assert!(json.get("hourly").is_none() && json["reading"].get("hourly").is_none());
        // Gardée sur disque, relue au redémarrage, mais jamais pour un autre lieu.
        let again = Weather::new(Some(&dir), Arc::new(Fake::default()));
        again.reconcile(true, Some(&lyon()));
        assert_eq!(again.view(true, Some(&lyon())).hourly, status.hourly);
        let paris = Place {
            name: "Paris".into(),
            ..lyon()
        };
        assert!(again.view(true, Some(&paris)).hourly.is_empty());
        // Hors ligne : la dernière série reste avec le dernier relevé.
        let offline = Arc::new(Fake::default());
        let w2 = Weather::new(Some(&dir), offline.clone());
        w2.reconcile(true, Some(&lyon()));
        offline.offline.store(true, Ordering::SeqCst);
        assert!(w2.poll(1_764_250_800.0 + POLL_EVERY_S, true, Some(&lyon())));
        assert_eq!(w2.view(true, Some(&lyon())).hourly, status.hourly);
        // Éteinte ou autre lieu : remise à zéro, fichier effacé.
        w2.reset(true, Some(&paris));
        assert!(w2.view(true, Some(&paris)).hourly.is_empty());
        again.reset(false, Some(&lyon()));
        assert!(again.view(true, Some(&lyon())).hourly.is_empty());
        assert!(!dir.join(STATE_FILE).exists());
        assert!(w.view(false, Some(&lyon())).hourly.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_old_state_file_without_the_series_is_still_read() {
        let dir = temp("old-file");
        let old = br#"{"reading":{"temperature":7.4,"humidity":82.0,"pressure":1013.6,"at":42.0},"place":{"name":"Lyon","latitude":45.75,"longitude":4.85}}"#;
        std::fs::write(dir.join(STATE_FILE), old).unwrap();
        let w = Weather::new(Some(&dir), Arc::new(Fake::default()));
        w.reconcile(true, Some(&lyon()));
        let status = w.view(true, Some(&lyon()));
        assert_eq!(status.reading.unwrap().temperature, Some(7.4));
        assert!(status.hourly.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_reading_survives_a_restart_in_a_temp_dir() {
        let dir = temp("restart");
        let w = Weather::new(Some(&dir), Arc::new(Fake::default()));
        w.reset(true, Some(&lyon()));
        assert!(w.poll(5.0, true, Some(&lyon())));
        let good = w.view(true, Some(&lyon())).reading.unwrap();
        let again = Weather::new(Some(&dir), Arc::new(Fake::default()));
        again.reconcile(true, Some(&lyon()));
        assert_eq!(again.view(true, Some(&lyon())).reading, Some(good));
        // Éteindre efface le fichier.
        again.reset(false, Some(&lyon()));
        assert!(!dir.join(STATE_FILE).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_restart_after_a_failed_poll_polls_once_then_waits() {
        // Activée et lieu choisi hors ligne : pas de meteo.json. Au redémarrage, le premier relevé
        // est gardé, puis aucun appel avant 15 minutes (et jamais un appel à chaque tour).
        let dir = temp("offline-restart");
        let api = Arc::new(Fake::default());
        api.offline.store(true, Ordering::SeqCst);
        let w = Weather::new(Some(&dir), api.clone());
        w.reset(true, Some(&lyon()));
        assert!(w.poll(10.0, true, Some(&lyon())));
        assert!(w.view(true, Some(&lyon())).failing);

        let again = Weather::new(Some(&dir), api.clone());
        again.reconcile(true, Some(&lyon()));
        api.offline.store(false, Ordering::SeqCst);
        assert!(again.poll(20.0, true, Some(&lyon())));
        assert!(again.view(true, Some(&lyon())).reading.is_some());
        let calls = api.reads.load(Ordering::SeqCst);
        for t in [50.0, 80.0, 400.0, 20.0 + POLL_EVERY_S - 1.0] {
            assert!(!again.poll(t, true, Some(&lyon())));
        }
        assert_eq!(api.reads.load(Ordering::SeqCst), calls);

        // Un meteo.json d'un autre lieu est écarté au démarrage.
        let paris = Place {
            name: "Paris".into(),
            latitude: 48.86,
            longitude: 2.35,
        };
        let third = Weather::new(Some(&dir), api);
        third.reconcile(true, Some(&paris));
        assert_eq!(third.view(true, Some(&paris)).reading, None);
        assert!(!dir.join(STATE_FILE).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
