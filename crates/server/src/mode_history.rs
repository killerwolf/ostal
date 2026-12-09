//! L'historique du mode de la maison, pour la page Consommation : quels jours la maison était vide.
//!
//! Aucune série n'est tenue à part : la source est le journal d'audit (`audit.rs`), où chaque
//! changement de mode laisse une ligne `mode_changed` (cible : le nouveau mode). On en tire des
//! intervalles `[début, fin, mode]` et, pour chaque jour local, la **part du temps où la maison était
//! vide** (mode « Absent » ou « Vacances », de 0 à 1).
//!
//! Ce qui en sort : le mode de la maison et ses heures de changement, **jamais** qui l'a changé, d'où
//! ni pourquoi (ni compte, ni connexion, ni nom de raccourci : le champ `detail` du journal reste
//! dedans), ni qui est présent.
//!
//! Limites :
//! - **6 mois** au plus : le journal n'est pas gardé plus longtemps (`audit::RETENTION_MONTHS`) ;
//! - avant le premier changement connu, le mode est **inconnu** (`null`, jamais 0) : la ligne d'un
//!   changement ne dit pas quel était le mode d'avant. Sans aucun changement dans le journal, le mode
//!   est celui d'aujourd'hui depuis la plus ancienne ligne du journal (tout changement y est noté) ;
//! - un mode remis par l'import d'une sauvegarde (`mode.json`) n'est pas noté au journal.

use chrono::{Duration, Local, NaiveDate, TimeZone};
use protocol::mode::HomeMode;
use serde::Serialize;

use crate::audit::{Action, Entry, Outcome};

/// Par défaut, les 30 derniers jours (aujourd'hui compris).
pub const DEFAULT_DAYS: i64 = 30;
/// En dessous d'une heure connue dans la journée, la part n'est pas donnée (`null`).
const MIN_KNOWN_S: f64 = 3600.0;

/// Ce que rend `GET /api/mode/history`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ModeHistory {
    /// Le premier jour de la réponse (date locale `AAAA-MM-JJ`), après la limite des 6 mois.
    pub since: String,
    /// Le plus ancien jour que le journal peut couvrir : avant, rien n'est connu.
    pub oldest: String,
    /// Le mode d'aujourd'hui.
    pub mode: HomeMode,
    /// `[début, fin, mode]` (secondes Unix), triés, contigus, coupés à la période ; le dernier finit
    /// maintenant. Rien avant le premier instant où le mode est connu.
    pub intervals: Vec<(f64, f64, HomeMode)>,
    /// `[date locale, part du temps vide (0 à 1) ou null]`, un par jour de `since` à aujourd'hui.
    pub daily: Vec<(String, Option<f64>)>,
}

/// La maison est vide dans ce mode.
pub fn is_away(mode: HomeMode) -> bool {
    matches!(mode, HomeMode::Absent | HomeMode::Vacances)
}

/// Minuit (heure locale) de ce jour, en secondes Unix. Un minuit qui n'existe pas (changement
/// d'heure à minuit dans certains pays) : la première heure qui existe.
fn midnight(day: NaiveDate) -> f64 {
    for hour in 0..3 {
        if let Some(t) = day
            .and_hms_opt(hour, 0, 0)
            .and_then(|d| Local.from_local_datetime(&d).earliest())
        {
            return t.timestamp() as f64;
        }
    }
    day.and_hms_opt(0, 0, 0)
        .map(|d| d.and_utc().timestamp() as f64)
        .unwrap_or(0.0)
}

/// Le jour local d'un instant.
pub fn day_of(at: f64) -> Option<NaiveDate> {
    Local
        .timestamp_opt(at.floor() as i64, 0)
        .single()
        .map(|d| d.date_naive())
}

/// Les changements de mode réussis d'une liste de lignes du journal, du plus ancien au plus récent.
pub fn changes(entries: &[Entry]) -> Vec<(f64, HomeMode)> {
    let mut out: Vec<(f64, HomeMode)> = entries
        .iter()
        .filter(|e| e.action == Action::ModeChanged && e.result == Outcome::Ok)
        .filter_map(|e| Some((e.at, HomeMode::from_key(e.target.as_deref()?)?)))
        .filter(|(at, _)| at.is_finite())
        .collect();
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

/// L'historique d'après les lignes du journal (`entries` : les 6 mois, dans n'importe quel ordre),
/// le mode d'aujourd'hui, le premier jour demandé et le plus ancien que le journal couvre.
pub fn build(
    entries: &[Entry],
    current: HomeMode,
    since: NaiveDate,
    oldest: NaiveDate,
    now: f64,
) -> ModeHistory {
    let today = day_of(now).unwrap_or(since);
    let since = since.max(oldest);
    let changes = changes(entries);
    // Le premier instant où le mode est connu, et ce mode.
    let start = match changes.first() {
        Some(first) => Some(*first),
        None => entries
            .iter()
            .map(|e| e.at)
            .filter(|t| t.is_finite())
            .min_by(f64::total_cmp)
            .map(|at| (at, current)),
    };
    let mut timeline: Vec<(f64, f64, HomeMode)> = Vec::new();
    if let Some(first) = start {
        let mut points = vec![first];
        points.extend(changes.iter().skip(1).copied());
        for (i, (at, mode)) in points.iter().enumerate() {
            let end = points.get(i + 1).map_or(now, |p| p.0).min(now);
            if end > *at {
                timeline.push((*at, end, *mode));
            }
        }
    }
    let from = midnight(since);
    let intervals: Vec<(f64, f64, HomeMode)> = timeline
        .iter()
        .filter(|(a, b, _)| *b > from && *a < now)
        .map(|(a, b, m)| (a.max(from), *b, *m))
        .collect();
    let mut daily = Vec::new();
    let mut day = since;
    while day <= today {
        let (a, b) = (midnight(day), day.succ_opt().map_or(now, midnight).min(now));
        let (mut known, mut away) = (0.0, 0.0);
        for (s, e, m) in &intervals {
            let overlap = (e.min(b) - s.max(a)).max(0.0);
            known += overlap;
            if is_away(*m) {
                away += overlap;
            }
        }
        let share = (known >= MIN_KNOWN_S.min(b - a).max(1.0))
            .then(|| ((away / known).clamp(0.0, 1.0) * 1000.0).round() / 1000.0);
        daily.push((day.format("%Y-%m-%d").to_string(), share));
        match day.succ_opt() {
            Some(next) => day = next,
            None => break,
        }
    }
    ModeHistory {
        since: since.format("%Y-%m-%d").to_string(),
        oldest: oldest.format("%Y-%m-%d").to_string(),
        mode: current,
        intervals,
        daily,
    }
}

/// Le premier jour par défaut : il y a 29 jours (30 jours avec aujourd'hui).
pub fn default_since(now: f64) -> Option<NaiveDate> {
    day_of(now).map(|d| d - Duration::days(DEFAULT_DAYS - 1))
}

/// Le plus ancien jour que le journal couvre (il y a 6 mois) : le lendemain de la limite, pour ne
/// donner que des jours entiers.
pub fn oldest_day(now: f64) -> Option<NaiveDate> {
    crate::audit::cutoff_ts(now)
        .and_then(day_of)
        .and_then(|d| d.succ_opt())
}

/// Une date `AAAA-MM-JJ`, rien d'autre.
pub fn parse_day(text: &str) -> Option<NaiveDate> {
    (text.len() == 10)
        .then(|| NaiveDate::parse_from_str(text, "%Y-%m-%d").ok())
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audit::Who;

    fn at(day: NaiveDate, hour: u32) -> f64 {
        Local
            .from_local_datetime(&day.and_hms_opt(hour, 0, 0).unwrap())
            .earliest()
            .unwrap()
            .timestamp() as f64
    }

    fn change(t: f64, mode: HomeMode) -> Entry {
        Entry::new(Action::ModeChanged, &Who::server_app())
            .at(t)
            .target(mode.key())
            .detail("Raccourci de Léa")
    }

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn shares_by_local_day_and_unknown_before_the_first_change() {
        let d1 = d(2026, 11, 10);
        let d2 = d(2026, 11, 11);
        let d3 = d(2026, 11, 12);
        let now = at(d3, 18);
        let entries = vec![
            // Ordre quelconque, comme rendu par le journal.
            change(at(d2, 6), HomeMode::Present),
            change(at(d1, 12), HomeMode::Absent),
            Entry::new(Action::Login, &Who::server_app()).at(at(d1, 1)),
            change(at(d3, 12), HomeMode::Vacances),
        ];
        let h = build(
            &entries,
            HomeMode::Vacances,
            d(2026, 11, 9),
            d(2026, 6, 1),
            now,
        );
        assert_eq!(h.since, "2026-11-09");
        assert_eq!(h.daily.len(), 4);
        // Avant le premier changement : inconnu, jamais 0.
        assert_eq!(h.daily[0], ("2026-11-09".into(), None));
        // Le 10 : connu de midi à minuit, absent tout ce temps.
        assert_eq!(h.daily[1].1, Some(1.0));
        // Le 11 : absent de minuit à 6 h.
        let eleven = h.daily[2].1.unwrap();
        let expected = (at(d2, 6) - midnight(d2)) / (midnight(d3) - midnight(d2));
        assert!((eleven - expected).abs() < 0.001, "{eleven} ≠ {expected}");
        // Le 12, jusqu'à maintenant (18 h) : vacances de midi à 18 h = 6 h sur 18.
        let twelve = h.daily[3].1.unwrap();
        assert!((twelve - 6.0 / 18.0).abs() < 0.01, "{twelve}");
        // Intervalles : trois, contigus, le dernier jusqu'à maintenant.
        assert_eq!(h.intervals.len(), 3);
        assert_eq!(h.intervals[0].2, HomeMode::Absent);
        assert_eq!(h.intervals[0].1, h.intervals[1].0);
        assert_eq!(h.intervals[2], (at(d3, 12), now, HomeMode::Vacances));
        // Ni personne, ni connexion, ni détail dans la réponse.
        let json = serde_json::to_string(&h).unwrap();
        assert!(
            !json.contains("Léa") && !json.contains("Ostal Server"),
            "{json}"
        );
        assert!(json.contains(r#""mode":"vacances""#), "{json}");
    }

    #[test]
    fn without_any_change_the_current_mode_holds_since_the_oldest_line() {
        let d1 = d(2026, 11, 10);
        let now = at(d(2026, 11, 12), 12);
        let entries = vec![Entry::new(Action::Login, &Who::server_app()).at(at(d1, 12))];
        let h = build(
            &entries,
            HomeMode::Absent,
            d(2026, 11, 9),
            d(2026, 6, 1),
            now,
        );
        let shares: Vec<_> = h.daily.iter().map(|x| x.1).collect();
        assert_eq!(shares, vec![None, Some(1.0), Some(1.0), Some(1.0)]);
        // Un journal vide : rien n'est connu.
        let empty = build(&[], HomeMode::Present, d(2026, 11, 9), d(2026, 6, 1), now);
        assert!(empty.daily.iter().all(|x| x.1.is_none()));
        assert!(empty.intervals.is_empty());
    }

    #[test]
    fn since_is_clamped_to_six_months_and_intervals_to_the_period() {
        let old = d(2026, 6, 2);
        let now = at(d(2026, 6, 4), 12);
        let entries = vec![change(at(d(2026, 5, 1), 8), HomeMode::Absent)];
        let h = build(&entries, HomeMode::Absent, d(2020, 1, 1), old, now);
        assert_eq!(h.since, "2026-06-02");
        assert_eq!(h.daily.len(), 3);
        assert_eq!(h.intervals.len(), 1);
        assert_eq!(
            h.intervals[0].0,
            midnight(old),
            "coupé au début de la période"
        );
        // Une ligne illisible (mode inconnu) ou un échec ne compte pas.
        let mut bad = change(at(d(2026, 6, 3), 8), HomeMode::Present);
        bad.target = Some("salon".into());
        let failed = change(at(d(2026, 6, 3), 9), HomeMode::Present).result(Outcome::Error);
        assert_eq!(changes(&[bad, failed]), vec![]);
    }

    #[test]
    fn dates_are_strict() {
        assert_eq!(parse_day("2026-11-09"), Some(d(2026, 11, 9)));
        for bad in ["2026-11-9", "2026-13-01", "hier", "", "2026-11-09T00:00"] {
            assert_eq!(parse_day(bad), None, "{bad}");
        }
    }
}
