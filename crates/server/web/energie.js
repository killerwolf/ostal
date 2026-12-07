// Consommation (électricité, extension « linky ») : logique pure et phrases françaises, sans DOM, pour
// l'essayer à la main : node crates/server/web/energie.test.mjs
//
// Route lue : GET /api/energy → { electricity: { enabled, state, yesterday: { date, kwh } | null,
// daily: [[AAAA-MM-JJ, kWh]], curve: [[début de la demi-heure (s Unix), kW]], last_ok, backfilling,
// curve_unavailable } }. Les jours sont des dates locales du Mac (« hier » est calculé par le serveur) ;
// jamais le numéro du compteur ni le jeton. L'extension se règle seulement dans Ostal Server, sur le Mac.

const DAYS = ["dim.", "lun.", "mar.", "mer.", "jeu.", "ven.", "sam."];
const MONTHS = ["janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.", "déc."];
const pad = (n) => String(n).padStart(2, "0");

export const isMissingRoute = (error) => error?.status === 404 || error?.status === 405;

/** « 12,3 kWh » (une décimale, virgule décimale). */
export const kwhText = (kwh) => `${kwh.toLocaleString("fr-FR", { minimumFractionDigits: 1, maximumFractionDigits: 1 })} kWh`;

/** « 2026-12-06 » pour une date locale. */
export const dateKey = (d) => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;

/** La date (locale, à midi pour éviter les changements d'heure) d'une clé « AAAA-MM-JJ ». */
export function fromKey(key) {
  const [y, m, d] = key.split("-").map(Number);
  return new Date(y, m - 1, d, 12);
}

const addDays = (key, n) => {
  const d = fromKey(key);
  d.setDate(d.getDate() + n);
  return dateKey(d);
};

/** « sam. 6 déc. » */
export function dayLabel(key) {
  const d = fromKey(key);
  return `${DAYS[d.getDay()]} ${d.getDate()} ${MONTHS[d.getMonth()]}`;
}

/** L'électricité, si elle a quelque chose à montrer (extension active et au moins un jour). */
export function electricity(energy) {
  const e = energy?.electricity;
  if (!e?.enabled || !Array.isArray(e.daily) || !e.daily.length) return null;
  return e;
}

/** La tuile « Électricité » de Maison : `null` quand il n'y a rien à montrer (éteinte, pas encore de jour). */
export function tileModel(energy) {
  const e = electricity(energy);
  if (!e) return null;
  const y = e.yesterday;
  if (y && Number.isFinite(y.kwh)) return { label: "Hier", value: kwhText(y.kwh), aria: `Électricité hier : ${kwhText(y.kwh)}. Voir la consommation` };
  return { label: "Hier", value: "pas encore relevé", aria: "Électricité : la veille n'est pas encore relevée. Voir la consommation" };
}

/** Une barre par jour pour les `n` jours qui finissent la veille de `today` (clé locale) ; `value` nul pour un
 *  jour sans relevé. */
export function dayBars(daily, n, today) {
  const byDay = new Map((daily ?? []).filter((p) => Array.isArray(p) && Number.isFinite(p[1])).map((p) => [p[0], p[1]]));
  const out = [];
  for (let k = n; k >= 1; k--) {
    const key = addDays(today, -k);
    const d = fromKey(key);
    out.push({ key, label: `${d.getDate()}`, title: dayLabel(key), value: byDay.has(key) ? byDay.get(key) : null });
  }
  return out;
}

/** Une barre par mois pour les `n` derniers mois (celui de `today` compris), somme des jours relevés ;
 *  `days` : le nombre de jours relevés du mois (un mois incomplet se voit). */
export function monthBars(daily, n, today) {
  const [ty, tm] = today.split("-").map(Number);
  const sums = new Map();
  for (const p of daily ?? []) {
    if (!Array.isArray(p) || !Number.isFinite(p[1]) || typeof p[0] !== "string") continue;
    const m = p[0].slice(0, 7);
    const s = sums.get(m) ?? { kwh: 0, days: 0 };
    s.kwh += p[1];
    s.days += 1;
    sums.set(m, s);
  }
  const out = [];
  for (let k = n - 1; k >= 0; k--) {
    const d = new Date(ty, tm - 1 - k, 1, 12);
    const key = `${d.getFullYear()}-${pad(d.getMonth() + 1)}`;
    const s = sums.get(key);
    out.push({ key, label: MONTHS[d.getMonth()].replace(".", ""), title: `${MONTHS[d.getMonth()]} ${d.getFullYear()}`, value: s ? Math.round(s.kwh * 10) / 10 : null, days: s?.days ?? 0 });
  }
  return out;
}

/** Le total des barres relevées et leur nombre. */
export function total(bars) {
  const known = bars.filter((b) => Number.isFinite(b.value));
  return { kwh: Math.round(known.reduce((a, b) => a + b.value, 0) * 10) / 10, count: known.length };
}

/** La courbe à la demi-heure d'un jour local (clé « AAAA-MM-JJ ») : `[{ at, value }]` (kW). */
export function dayCurve(curve, key) {
  const start = fromKey(key);
  start.setHours(0, 0, 0, 0);
  const end = new Date(start);
  end.setDate(end.getDate() + 1);
  const a = start.getTime() / 1000;
  const b = end.getTime() / 1000;
  return (curve ?? [])
    .filter((p) => Array.isArray(p) && Number.isFinite(p[0]) && Number.isFinite(p[1]) && p[0] >= a && p[0] < b)
    .map((p) => ({ at: p[0], value: p[1] }));
}

/** Ce que dit la page sous le graphique (état de l'extension), ou `""`. */
export function stateNote(e) {
  if (!e) return "";
  const notes = [];
  switch (e.state) {
    case "offline": notes.push("Conso API ne répond pas pour l'instant : les valeurs sont celles du dernier relevé."); break;
    case "unexpected": notes.push("Réponse inattendue de Conso API : le dernier relevé a été sauté."); break;
    case "rejected": notes.push("Le jeton Conso API est refusé : à renouveler dans Ostal Server, sur le Mac. Les valeurs sont celles d'avant."); break;
    default: break;
  }
  if (e.backfilling) notes.push("Reprise de l'historique en cours : les mois anciens arrivent peu à peu.");
  if (e.curve_unavailable) notes.push("Courbe à la demi-heure indisponible : activez sa collecte dans votre espace Enedis.");
  return notes.join(" ");
}

/** La phrase d'état de la page de l'extension dans Réglages › Extensions (d'après `view.status`). */
export function linkyStatusText(view) {
  const s = view?.status ?? {};
  const y = Number.isFinite(s.yesterday?.kwh) ? `Hier : ${kwhText(s.yesterday.kwh)}.` : "";
  switch (s.state) {
    case "off": return "Inactive : Ostal n'appelle pas Conso API.";
    case "unconfigured": return "Aucun compteur : le numéro de compteur et le jeton se saisissent dans Ostal Server.";
    case "waiting": return "Premier relevé en cours…";
    case "offline": return `Conso API ne répond pas pour l'instant. ${y}`.trim();
    case "unexpected": return "Réponse inattendue de Conso API : relevé sauté, nouvel essai demain.";
    case "rejected": return "Jeton refusé par Conso API : à renouveler dans Ostal Server. Ostal n'essaiera plus tant qu'il ne change pas.";
    case "ok": return y || "Relevés reçus ; la veille n'est pas encore disponible.";
    default: return "";
  }
}
