//! Le socle commun des extensions de consommation (électricité avec `linky.rs`, gaz avec
//! `gazpar.rs` ; eau plus tard) : les séries, leur fichier, l'analyse des réponses et la
//! planification. Un connecteur ne fait que l'appel réseau (et, pour le gaz, l'analyse de la
//! forme propre à GRDF).
//!
//! - **Séries** : la consommation par jour (date locale `AAAA-MM-JJ`, kWh), gardée 3 ans ; pour le
//!   gaz, aussi le volume par jour (m³) ; la courbe de charge (début de chaque demi-heure en
//!   secondes Unix, kW moyens), gardée 7 jours. Des plafonds durs à l'écriture.
//! - **Fichier** : un par fluide dans `serveur/` (`linky.json`…), écrit d'un coup par
//!   `write_secret` (0600, atomique), jamais exporté. Il ne contient **jamais** le numéro du
//!   compteur ni le jeton : seulement leurs empreintes.
//! - **Analyse** : tolérante (voir [`parse_daily`] et [`parse_curve`]). La forme connue est celle
//!   de Conso API depuis la nouvelle API d'Enedis (« Mesure synchrone V2 », 2026), relevée dans les
//!   réponses enregistrées par `bokub/linky` : `{"grandeur": [{"unite": "Wh", "points": [{"v": "9271",
//!   "d": "2026-04-01"}]}]}`. Une unité inconnue, une valeur absurde ou une date illisible sont
//!   écartées, jamais devinées.
//! - **Planification** : une heure fixe par compteur entre 6 h 10 et 7 h 50 (gigue tirée de
//!   l'empreinte : jamais une heure ronde, la même après un redémarrage), un second essai entre
//!   9 h 30 et 10 h si la veille manque, rien après 10 h.

use std::path::Path;

use chrono::{Duration as Days, LocalResult, NaiveDate, NaiveDateTime, TimeZone};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::security::write_secret;

/// Trois ans de jours.
pub const DAILY_KEEP_DAYS: i64 = 3 * 366;
pub const DAILY_MAX: usize = 1100;
/// Sept jours de courbe, à la demi-heure.
pub const CURVE_KEEP_S: i64 = 7 * 86400;
pub const CURVE_MAX: usize = 7 * 48 + 48;
/// Bornes de vraisemblance : au-delà, la valeur est écartée (une erreur d'unité, ×1000, se voit
/// ici plutôt que sur le graphique).
pub const DAILY_MAX_KWH: f64 = 500.0;
/// Le gaz : au-delà de 60 m³ par jour (plus de 600 kWh), le volume est écarté.
pub const DAILY_MAX_M3: f64 = 60.0;
pub const CURVE_MAX_KW: f64 = 60.0;
/// La fenêtre du relevé quotidien, en minutes après minuit (heure locale du Mac).
pub const FIRST_SLOT_FROM: u32 = 6 * 60 + 10;
pub const FIRST_SLOT_TO: u32 = 7 * 60 + 50;
pub const SECOND_SLOT_FROM: u32 = 9 * 60 + 30;
pub const WINDOW_END: u32 = 10 * 60;
/// Recul après une erreur passagère : 1, 2, 4… minutes, 15 au plus.
pub const RETRY_MIN_S: f64 = 60.0;
pub const RETRY_MAX_S: f64 = 15.0 * 60.0;

// ---- empreintes ------------------------------------------------------------------------------

/// L'empreinte SHA-256 (hexadécimale) de ces morceaux, séparés par un octet nul, sous une étiquette.
pub fn fingerprint(label: &str, parts: &[&str]) -> String {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    hash.update(label.as_bytes());
    for p in parts {
        hash.update(b"\0");
        hash.update(p.as_bytes());
    }
    hash.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

// ---- planification ---------------------------------------------------------------------------

/// Les deux heures du relevé quotidien d'un compteur (minutes après minuit) : la première entre
/// 6 h 10 et 7 h 50, la seconde entre 9 h 30 et 10 h, tirées de l'empreinte du compteur.
pub fn slots(point: &str) -> (u32, u32) {
    let seed = fingerprint("ostal-conso-gigue", &[point]);
    let n = u64::from_str_radix(&seed[..12], 16).unwrap_or(0);
    let first = FIRST_SLOT_FROM + (n % u64::from(FIRST_SLOT_TO - FIRST_SLOT_FROM)) as u32;
    let second = SECOND_SLOT_FROM + ((n >> 20) % u64::from(WINDOW_END - SECOND_SLOT_FROM)) as u32;
    (first, second)
}

/// Le recul après `failures` erreurs passagères de suite (au moins 1).
pub fn backoff(failures: u32) -> f64 {
    (RETRY_MIN_S * 2f64.powi(failures.saturating_sub(1).min(16) as i32)).min(RETRY_MAX_S)
}

// ---- séries ----------------------------------------------------------------------------------

/// Les séries d'un fluide et ce qu'il faut pour reprendre après un redémarrage. Ni numéro de
/// compteur, ni jeton : leurs empreintes seulement.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Saved {
    #[serde(default)]
    pub version: u32,
    /// L'empreinte du compteur de ces séries : une autre empreinte, et tout est oublié.
    #[serde(default)]
    pub point: String,
    /// `[date locale, kWh]`, triées, une par jour.
    #[serde(default)]
    pub daily: Vec<(String, f64)>,
    /// `[début de la demi-heure (s Unix), kW moyens]`, triées.
    #[serde(default)]
    pub curve: Vec<(i64, f64)>,
    /// Le dernier appel réussi (s Unix).
    #[serde(default)]
    pub last_ok: Option<f64>,
    /// La reprise de l'historique : la date (exclue) de fin de la prochaine tranche à demander.
    #[serde(default)]
    pub backfill_until: Option<String>,
    /// L'historique quotidien est repris jusqu'au bout (3 ans, ou ce qu'Enedis a).
    #[serde(default)]
    pub backfill_done: bool,
    /// La courbe des 7 derniers jours a été demandée une fois (réussie ou non disponible).
    #[serde(default)]
    pub curve_backfill_done: bool,
    /// L'empreinte du couple compteur et jeton refusé : jamais réessayé tant qu'il ne change pas.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rejected: Option<String>,
    /// Pourquoi `rejected` (gaz : `rejected`, `verification`, `pce`) ; absent pour l'électricité.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocked: Option<String>,
    /// Le gaz : `[date locale, m³]`, triées, une par jour (absent pour l'électricité).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub volume: Vec<(String, f64)>,
}

impl Saved {
    pub fn new(point: &str) -> Self {
        Saved {
            version: 1,
            point: point.to_string(),
            ..Saved::default()
        }
    }

    /// La valeur d'un jour, s'il est connu.
    pub fn day(&self, date: NaiveDate) -> Option<f64> {
        let key = date.format("%Y-%m-%d").to_string();
        self.daily.iter().find(|(d, _)| *d == key).map(|(_, v)| *v)
    }

    /// Le dernier jour connu.
    pub fn last_day(&self) -> Option<NaiveDate> {
        self.daily.last().and_then(|(d, _)| parse_date(d))
    }

    /// Ajoute ou remplace des jours ; garde 3 ans avant `today`, rien après, au plus `DAILY_MAX`.
    pub fn merge_daily(&mut self, days: &[(NaiveDate, f64)], today: NaiveDate) {
        merge_days(&mut self.daily, days, today);
    }

    /// Comme [`Saved::merge_daily`], pour les volumes (m³) du gaz.
    pub fn merge_volume(&mut self, days: &[(NaiveDate, f64)], today: NaiveDate) {
        merge_days(&mut self.volume, days, today);
    }

    /// Le volume d'un jour (gaz), s'il est connu.
    pub fn volume_of(&self, date: NaiveDate) -> Option<f64> {
        let key = date.format("%Y-%m-%d").to_string();
        self.volume.iter().find(|(d, _)| *d == key).map(|(_, v)| *v)
    }

    /// Ajoute ou remplace des demi-heures ; garde 7 jours avant `now`, au plus `CURVE_MAX`.
    pub fn merge_curve(&mut self, points: &[(i64, f64)], now: f64) {
        let now = now as i64;
        let oldest = now - CURVE_KEEP_S;
        let mut map: std::collections::BTreeMap<i64, f64> = self.curve.drain(..).collect();
        for (t, v) in points {
            if v.is_finite() {
                map.insert(*t, round3(*v));
            }
        }
        map.retain(|t, _| *t >= oldest && *t <= now);
        self.curve = map.into_iter().collect();
        self.curve
            .drain(..self.curve.len().saturating_sub(CURVE_MAX));
    }

    /// Relu d'un fichier : valeurs non finies et doublons écartés, plafonds appliqués.
    fn cleaned(mut self) -> Self {
        for series in [&mut self.daily, &mut self.volume] {
            series.retain(|(d, v)| v.is_finite() && parse_date(d).is_some());
            series.sort_by(|a, b| a.0.cmp(&b.0));
            series.dedup_by(|a, b| a.0 == b.0);
            series.drain(..series.len().saturating_sub(DAILY_MAX));
        }
        self.curve.retain(|(_, v)| v.is_finite());
        self.curve.sort_by_key(|p| p.0);
        self.curve.dedup_by_key(|p| p.0);
        self.curve
            .drain(..self.curve.len().saturating_sub(CURVE_MAX));
        self
    }
}

/// Ajoute ou remplace des jours d'une série ; garde 3 ans avant `today`, rien après, au plus
/// `DAILY_MAX`.
fn merge_days(series: &mut Vec<(String, f64)>, days: &[(NaiveDate, f64)], today: NaiveDate) {
    let oldest = today - Days::days(DAILY_KEEP_DAYS);
    let mut map: std::collections::BTreeMap<String, f64> = series.drain(..).collect();
    for (d, v) in days {
        if *d >= oldest && *d < today && v.is_finite() {
            map.insert(d.format("%Y-%m-%d").to_string(), round3(*v));
        }
    }
    let oldest = oldest.format("%Y-%m-%d").to_string();
    map.retain(|d, _| *d >= oldest);
    *series = map.into_iter().collect();
    series.drain(..series.len().saturating_sub(DAILY_MAX));
}

pub(crate) fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

pub fn parse_date(text: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(text.get(..10)?, "%Y-%m-%d").ok()
}

/// Lit un fichier de séries. Absent ou illisible : `None` (on repart de zéro, l'historique se
/// reprend chez le distributeur).
pub fn load(path: &Path) -> Option<Saved> {
    let bytes = std::fs::read(path).ok()?;
    serde_json::from_slice::<Saved>(&bytes)
        .ok()
        .map(Saved::cleaned)
}

/// Écrit le fichier d'un coup (0600, atomique).
pub fn save(path: &Path, saved: &Saved) -> anyhow::Result<()> {
    write_secret(path, &serde_json::to_vec(saved)?)
}

/// Efface le fichier (absent : rien à faire).
pub fn remove(path: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

// ---- analyse des réponses --------------------------------------------------------------------

/// Les points bruts d'une réponse : chaque groupe de mesures (`grandeur`) avec son unité. On prend
/// `grandeur[]` s'il est là ; sinon une liste `points` au premier niveau ; sinon la réponse
/// elle-même si c'est une liste. Un groupe d'une autre nature (production) est écarté.
fn groups(value: &Value) -> Option<Vec<(Option<String>, &Vec<Value>)>> {
    let unit_of = |g: &Value| {
        ["unite", "unit", "unité"]
            .iter()
            .find_map(|k| g.get(*k).and_then(Value::as_str))
            .map(|u| u.trim().to_string())
    };
    if let Some(list) = value.get("grandeur").and_then(Value::as_array) {
        let mut out = Vec::new();
        for g in list {
            // La production (panneaux solaires) n'est pas de la consommation.
            if let Some(m) = g.get("grandeurMetier").and_then(Value::as_str) {
                if !m.eq_ignore_ascii_case("CONS") {
                    continue;
                }
            }
            if let Some(points) = g.get("points").and_then(Value::as_array) {
                out.push((unit_of(g), points));
            }
        }
        return Some(out);
    }
    if let Some(points) = value.get("points").and_then(Value::as_array) {
        return Some(vec![(unit_of(value), points)]);
    }
    value.as_array().map(|points| vec![(None, points)])
}

/// La valeur d'un point : `v` (texte ou nombre), sinon `value` ou `valeur`. `null` : pas de mesure.
fn value_of(point: &Value) -> Option<f64> {
    let raw = ["v", "value", "valeur"]
        .iter()
        .find_map(|k| point.get(*k))?;
    let v = match raw {
        Value::Number(n) => n.as_f64()?,
        Value::String(s) => s.trim().replace(',', ".").parse::<f64>().ok()?,
        _ => return None,
    };
    v.is_finite().then_some(v)
}

fn date_of(point: &Value) -> Option<&str> {
    ["d", "date", "horodatage"]
        .iter()
        .find_map(|k| point.get(*k).and_then(Value::as_str))
}

/// Le facteur vers kWh (quotidien) ou kW (courbe). Sans unité : Wh ou W, comme toutes les réponses
/// d'Enedis connues (à confirmer, voir docs/energie.md). Une autre unité : groupe écarté.
fn factor(unit: Option<&str>, curve: bool) -> Option<f64> {
    let Some(unit) = unit else { return Some(0.001) };
    let u = unit.to_ascii_lowercase();
    match (curve, u.as_str()) {
        (false, "wh") | (true, "w") | (true, "va") => Some(0.001),
        (false, "kwh") | (true, "kw") | (true, "kva") => Some(1.0),
        _ => None,
    }
}

/// La consommation par jour d'une réponse `consommation_quotidienne` : `(date locale, kWh)`.
/// `None` : pas du JSON, ou aucune liste de points (ce n'est pas la forme attendue). Une liste vide
/// est une réponse valide (aucune mesure sur la période).
pub fn parse_daily(body: &[u8]) -> Option<Vec<(NaiveDate, f64)>> {
    let value: Value = serde_json::from_slice(body).ok()?;
    let mut out = Vec::new();
    for (unit, points) in groups(&value)? {
        let Some(k) = factor(unit.as_deref(), false) else {
            continue;
        };
        for p in points {
            let (Some(d), Some(v)) = (date_of(p).and_then(parse_date), value_of(p)) else {
                continue;
            };
            let kwh = round3(v * k);
            if (0.0..=DAILY_MAX_KWH).contains(&kwh) {
                out.push((d, kwh));
            }
        }
    }
    out.sort_by_key(|p| p.0);
    out.dedup_by_key(|p| p.0);
    Some(out)
}

/// Les dates de tous les points de consommation d'une réponse, avec ou sans valeur (pour le
/// journal : savoir si un jour manque ou s'il est arrivé sans mesure). `None` : pas la forme
/// attendue.
pub fn point_dates(body: &[u8]) -> Option<Vec<NaiveDate>> {
    let value: Value = serde_json::from_slice(body).ok()?;
    let mut out: Vec<NaiveDate> = groups(&value)?
        .into_iter()
        .flat_map(|(_, points)| {
            points
                .iter()
                .filter_map(|p| date_of(p).and_then(parse_date))
        })
        .collect();
    out.sort();
    out.dedup();
    Some(out)
}

/// La durée d'un point (`p` : `PT30M`, `PT10M`, `PT1H`) en secondes ; 30 minutes sans indication.
fn step_of(point: &Value) -> i64 {
    let Some(p) = point.get("p").and_then(Value::as_str) else {
        return 1800;
    };
    let p = p.to_ascii_uppercase();
    let Some(rest) = p.strip_prefix("PT") else {
        return 1800;
    };
    let (num, unit) = rest.split_at(rest.len().saturating_sub(1));
    match (num.parse::<i64>().ok(), unit) {
        (Some(n), "M") if (1..=60).contains(&n) => n * 60,
        (Some(n), "H") if (1..=2).contains(&n) => n * 3600,
        _ => 1800,
    }
}

/// Un horodatage de point : avec décalage (`2026-04-01T00:30:00+02:00`, `…Z`), il est exact ; sans
/// (`2026-04-01 00:30:00`, le cas connu), c'est une heure locale, convertie par `local`, qui rend
/// les instants possibles (deux à l'heure doublée de l'automne, aucun à l'heure sautée du
/// printemps). `after` départage l'heure doublée : le premier instant après le point précédent.
fn instant_of(text: &str, local: &dyn Fn(NaiveDateTime) -> Vec<i64>, after: i64) -> Option<i64> {
    let text = text.trim();
    if let Ok(t) = chrono::DateTime::parse_from_rfc3339(text) {
        return Some(t.timestamp());
    }
    let naive = NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M:%S")
        .or_else(|_| NaiveDateTime::parse_from_str(text, "%Y-%m-%dT%H:%M:%S"))
        .or_else(|_| NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M"))
        .ok()?;
    let mut candidates = local(naive);
    candidates.sort_unstable();
    candidates
        .iter()
        .copied()
        .find(|t| *t > after)
        .or_else(|| candidates.first().copied())
}

/// Les instants possibles d'une heure locale du Mac (fuseau du système).
pub fn mac_local(naive: NaiveDateTime) -> Vec<i64> {
    match chrono::Local.from_local_datetime(&naive) {
        LocalResult::Single(t) => vec![t.timestamp()],
        LocalResult::Ambiguous(a, b) => vec![a.timestamp(), b.timestamp()],
        LocalResult::None => Vec::new(),
    }
}

/// La courbe de charge d'une réponse `courbe_de_charge_consommation` : `(début de l'intervalle en
/// s Unix, kW moyens)`. L'horodatage d'Enedis est la **fin** de l'intervalle (comme le lit
/// `ha-linky`) : on retire la durée du point (`p`, 30 minutes sans indication). `None` : pas la
/// forme attendue ; une liste vide est valide.
pub fn parse_curve(
    body: &[u8],
    local: &dyn Fn(NaiveDateTime) -> Vec<i64>,
) -> Option<Vec<(i64, f64)>> {
    let value: Value = serde_json::from_slice(body).ok()?;
    let mut out = Vec::new();
    for (unit, points) in groups(&value)? {
        let Some(k) = factor(unit.as_deref(), true) else {
            continue;
        };
        let mut previous = i64::MIN;
        for p in points {
            let Some(end) = date_of(p).and_then(|d| instant_of(d, local, previous)) else {
                continue;
            };
            previous = end;
            let Some(v) = value_of(p) else { continue };
            let kw = round3(v * k);
            if (0.0..=CURVE_MAX_KW).contains(&kw) {
                out.push((end - step_of(p), kw));
            }
        }
    }
    out.sort_by_key(|p| p.0);
    out.dedup_by_key(|p| p.0);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAILY: &str = include_str!("fixtures/conso-quotidienne.json");
    const CURVE: &str = include_str!("fixtures/conso-courbe.json");
    const BAD_DATES: &str = include_str!("fixtures/conso-erreur-dates.json");

    fn date(s: &str) -> NaiveDate {
        parse_date(s).unwrap()
    }

    /// Paris : +1 h l'hiver, +2 h l'été (passages du 29/03/2026 et du 25/10/2026, à 1 h UTC).
    fn paris(naive: NaiveDateTime) -> Vec<i64> {
        let summer_from = date("2026-03-29")
            .and_hms_opt(1, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp();
        let winter_from = date("2026-10-25")
            .and_hms_opt(1, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp();
        let as_utc = naive.and_utc().timestamp();
        [3600, 7200]
            .iter()
            .map(|off| as_utc - off)
            .filter(|t| {
                let summer = *t >= summer_from && *t < winter_from;
                (as_utc - t == 7200) == summer
            })
            .collect()
    }

    #[test]
    fn parses_the_recorded_daily_shape() {
        let days = parse_daily(DAILY.as_bytes()).unwrap();
        // Cinq points : un `null` (pas de mesure) et un texte illisible écartés.
        assert_eq!(
            days,
            vec![
                (date("2026-11-30"), 9.418),
                (date("2026-12-01"), 12.6),
                (date("2026-12-03"), 14.002),
            ]
        );
    }

    #[test]
    fn point_dates_include_days_without_a_value() {
        let dates = point_dates(DAILY.as_bytes()).unwrap();
        assert_eq!(dates.len(), 5);
        assert_eq!(dates.first(), Some(&date("2026-11-30")));
        assert_eq!(dates.last(), Some(&date("2026-12-04")));
        assert_eq!(point_dates(b"<html>"), None);
    }

    #[test]
    fn parses_the_recorded_curve_shape_as_interval_starts_in_kw() {
        let curve = parse_curve(CURVE.as_bytes(), &paris).unwrap();
        // « 2026-12-01 00:30:00 » (Paris, hiver : 23:30 UTC la veille) est la fin du premier
        // intervalle : il commence à 00:00 locale, soit 23:00 UTC.
        let first = date("2026-11-30")
            .and_hms_opt(23, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp();
        assert_eq!(curve[0], (first, 0.124));
        assert_eq!(curve[1], (first + 1800, 0.43));
        assert!(
            curve.windows(2).all(|w| w[1].0 - w[0].0 == 1800),
            "{curve:?}"
        );
        // Le point `null` et la valeur absurde (72 kW) sont écartés.
        assert_eq!(curve.len(), 6);
        assert!(curve.iter().all(|(_, kw)| *kw <= CURVE_MAX_KW));
    }

    #[test]
    fn units_are_read_not_guessed() {
        let kwh = br#"{"grandeur":[{"unite":"kWh","points":[{"v":"12.5","d":"2026-12-01"}]}]}"#;
        assert_eq!(parse_daily(kwh).unwrap(), vec![(date("2026-12-01"), 12.5)]);
        // Une unité inconnue : rien, plutôt qu'une valeur fausse d'un facteur 1000.
        let m3 = br#"{"grandeur":[{"unite":"m3","points":[{"v":"3","d":"2026-12-01"}]}]}"#;
        assert_eq!(parse_daily(m3).unwrap(), vec![]);
        // Des kWh annoncés en Wh se voient : 12 500 kWh par jour est écarté.
        let wrong = br#"{"grandeur":[{"unite":"kWh","points":[{"v":"12500","d":"2026-12-01"}]}]}"#;
        assert_eq!(parse_daily(wrong).unwrap(), vec![]);
        // La production n'est pas de la consommation.
        let prod = br#"{"grandeur":[{"grandeurMetier":"PROD","unite":"Wh","points":[{"v":"3000","d":"2026-12-01"}]}]}"#;
        assert_eq!(parse_daily(prod).unwrap(), vec![]);
        // Les variantes : une liste à plat, `value`/`date`, nombres, virgule décimale.
        let flat =
            br#"[{"value":1200,"date":"2026-12-02"},{"valeur":"1500,5","date":"2026-12-01"}]"#;
        assert_eq!(
            parse_daily(flat).unwrap(),
            vec![(date("2026-12-01"), 1.501), (date("2026-12-02"), 1.2)],
            "arrondi au wattheure"
        );
        let curve_kw =
            br#"{"points":[{"v":1.5,"d":"2026-12-01T10:00:00Z","p":"PT10M"}],"unite":"kW"}"#;
        let ten = date("2026-12-01")
            .and_hms_opt(9, 50, 0)
            .unwrap()
            .and_utc()
            .timestamp();
        assert_eq!(parse_curve(curve_kw, &paris).unwrap(), vec![(ten, 1.5)]);
    }

    #[test]
    fn unexpected_replies_never_panic() {
        for bad in [
            &b"<html>"[..],
            b"",
            b"{}",
            b"{\"grandeur\":3}",
            b"null",
            b"42",
        ] {
            assert!(
                parse_daily(bad).is_none(),
                "{:?}",
                String::from_utf8_lossy(bad)
            );
            assert!(parse_curve(bad, &paris).is_none());
        }
        // L'erreur 400 d'Enedis (dates) n'a pas de points : pas la forme attendue.
        assert!(parse_daily(BAD_DATES.as_bytes()).is_none());
        // Une liste vide est une vraie réponse : aucune mesure.
        let empty = br#"{"grandeur":[{"unite":"Wh","points":[]}]}"#;
        assert_eq!(parse_daily(empty), Some(vec![]));
        let odd = br#"{"grandeur":[{"unite":"Wh","points":[3,{"v":{"x":1},"d":"2026-12-01"},{"v":"1","d":"hier"}]}]}"#;
        assert_eq!(parse_daily(odd), Some(vec![]));
    }

    #[test]
    fn daylight_saving_changes_keep_every_half_hour() {
        // Automne : 02:30 locale existe deux fois (UTC+2, puis UTC+1).
        let body = br#"{"grandeur":[{"unite":"W","points":[
            {"v":"100","d":"2026-10-25 02:00:00"},{"v":"200","d":"2026-10-25 02:30:00"},
            {"v":"300","d":"2026-10-25 02:00:00"},{"v":"400","d":"2026-10-25 02:30:00"},
            {"v":"500","d":"2026-10-25 03:00:00"}]}]}"#;
        let curve = parse_curve(body, &paris).unwrap();
        assert_eq!(curve.len(), 5, "{curve:?}");
        assert!(
            curve.windows(2).all(|w| w[1].0 - w[0].0 == 1800),
            "{curve:?}"
        );
        // Printemps : 02:30 locale n'existe pas ; le point est écarté sans casser les autres.
        let spring = br#"{"grandeur":[{"unite":"W","points":[
            {"v":"100","d":"2026-03-29 01:30:00"},{"v":"200","d":"2026-03-29 02:30:00"},
            {"v":"300","d":"2026-03-29 03:30:00"}]}]}"#;
        assert_eq!(parse_curve(spring, &paris).unwrap().len(), 2);
    }

    #[test]
    fn series_are_merged_bounded_and_survive_a_rewrite() {
        let today = date("2026-12-07");
        let mut s = Saved::new("p");
        let old = today - Days::days(DAILY_KEEP_DAYS + 3);
        s.merge_daily(
            &[
                (date("2026-12-05"), 10.0),
                (date("2026-12-04"), 9.0),
                (old, 1.0),
                (today, 99.0),
                (date("2026-12-06"), f64::NAN),
            ],
            today,
        );
        assert_eq!(
            s.daily,
            vec![("2026-12-04".into(), 9.0), ("2026-12-05".into(), 10.0)],
            "trié ; trop vieux, aujourd'hui (incomplet) et NaN écartés"
        );
        s.merge_daily(&[(date("2026-12-05"), 11.0)], today);
        assert_eq!(
            s.day(date("2026-12-05")),
            Some(11.0),
            "une correction remplace"
        );
        assert_eq!(s.last_day(), Some(date("2026-12-05")));
        // Le plafond : jamais plus de 1 100 jours.
        let many: Vec<_> = (1..=1500).map(|k| (today - Days::days(k), 1.0)).collect();
        s.merge_daily(&many, today);
        assert!(s.daily.len() <= DAILY_MAX);
        assert_eq!(s.last_day(), Some(today - Days::days(1)));

        let now = 2_000_000_000.0;
        s.merge_curve(
            &[(1_999_999_000, 0.5), (1_000, 1.0), (2_000_000_100, 2.0)],
            now,
        );
        assert_eq!(
            s.curve,
            vec![(1_999_999_000, 0.5)],
            "ni trop vieux ni futur"
        );

        let dir = std::env::temp_dir().join(format!("ostal-conso-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("linky.json");
        save(&path, &s).unwrap();
        assert_eq!(load(&path), Some(s.clone()));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        // Les champs du gaz n'apparaissent pas dans le fichier de l'électricité.
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(
            !text.contains("volume") && !text.contains("blocked"),
            "{text}"
        );
        let mut gas = s.clone();
        gas.merge_volume(&[(date("2026-12-05"), 3.5), (today, 1.0)], today);
        gas.blocked = Some("verification".into());
        save(&path, &gas).unwrap();
        let back = load(&path).unwrap();
        assert_eq!(back.volume, vec![("2026-12-05".to_string(), 3.5)]);
        assert_eq!(back.volume_of(date("2026-12-05")), Some(3.5));
        assert_eq!(back.blocked.as_deref(), Some("verification"));
        std::fs::write(&path, b"pas du json").unwrap();
        assert_eq!(load(&path), None);
        remove(&path).unwrap();
        remove(&path).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn slots_are_stable_off_the_hour_and_inside_the_window() {
        let (a, b) = slots("compteur-1");
        assert_eq!(
            slots("compteur-1"),
            (a, b),
            "la même heure après un redémarrage"
        );
        assert!((FIRST_SLOT_FROM..FIRST_SLOT_TO).contains(&a), "{a}");
        assert!((SECOND_SLOT_FROM..WINDOW_END).contains(&b), "{b}");
        let firsts: std::collections::BTreeSet<u32> =
            (0..50).map(|i| slots(&format!("c{i}")).0).collect();
        assert!(firsts.len() > 20, "des heures étalées : {firsts:?}");
        assert_eq!(backoff(1), 60.0);
        assert_eq!(backoff(3), 240.0);
        assert_eq!(backoff(40), RETRY_MAX_S);
    }
}
