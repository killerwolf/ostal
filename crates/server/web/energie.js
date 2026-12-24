// Consommation (électricité, extension « linky » ; gaz, extension « gazpar ») : logique pure et phrases
// françaises, sans DOM, pour l'essayer à la main : node crates/server/web/energie.test.mjs
//
// Route lue : GET /api/energy → { electricity: { enabled, state, yesterday: { date, kwh } | null,
// daily: [[AAAA-MM-JJ, kWh]], curve: [[début de la demi-heure (s Unix), kW]], last_ok, backfilling,
// curve_unavailable }, gas: { enabled, state, yesterday: { date, kwh, m3 } | null, latest (le dernier jour
// relevé, GRDF a 1 à 2 jours de retard), daily: [[AAAA-MM-JJ, kWh]], volume: [[AAAA-MM-JJ, m³]], last_ok,
// backfilling } }. Les jours sont des dates locales du Mac (« hier » est calculé par le serveur) ; jamais le
// numéro du compteur, le PCE, le jeton, l'identifiant ni le mot de passe. Les extensions se règlent
// seulement dans Ostal Server, sur le Mac. Un serveur plus ancien n'a pas `gas` : rien à montrer.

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

/** Le gaz, s'il a quelque chose à montrer (extension active et au moins un jour). */
export function gas(energy) {
  const g = energy?.gas;
  if (!g?.enabled || !Array.isArray(g.daily) || !g.daily.length) return null;
  return g;
}

/** « 6 m³ », « 6,5 m³ ». */
export const m3Text = (m3) => `${m3.toLocaleString("fr-FR", { maximumFractionDigits: 1 })} m³`;

/** « 6 déc. » d'une clé « AAAA-MM-JJ ». */
export function shortDay(key) {
  const d = fromKey(key);
  return `${d.getDate()} ${MONTHS[d.getMonth()]}`;
}

/** Le titre de la section de Maison : le fluide seul, ou « Énergie » pour les deux ; `null` sans rien. */
export function sectionTitle(energy) {
  const e = electricity(energy);
  const g = gas(energy);
  if (e && g) return "Énergie";
  if (e) return "Électricité";
  if (g) return "Gaz";
  return null;
}

/** Les rangées de la section de Maison, une par fluide qui a un relevé : `[{ fluid, label, value, aria }]`.
 *  Seul, un fluide garde « Hier · 12,3 kWh » (le titre de la section le nomme) ; à deux, chaque rangée commence par le
 *  sien (« Électricité, hier », « Gaz, hier »). Le gaz sans la veille montre le dernier jour relevé (« Gaz, 5 déc. »). */
export function tileRows(energy) {
  const rows = [];
  const both = Boolean(electricity(energy) && gas(energy));
  const elec = tileModel(energy);
  const named = (fluid, day) => (both ? `${fluid}, ${day.toLowerCase()}` : day);
  if (elec) rows.push({ fluid: "electricity", ...elec, label: named("Électricité", elec.label) });
  const g = gas(energy);
  if (g) {
    const y = Number.isFinite(g.yesterday?.kwh) ? g.yesterday : null;
    const last = y ?? (Number.isFinite(g.latest?.kwh) ? g.latest : null);
    if (last) {
      rows.push({ fluid: "gas", label: named("Gaz", y ? "Hier" : shortDay(last.date)), value: kwhText(last.kwh), aria: `Gaz ${y ? "hier" : `le ${shortDay(last.date)}`} : ${kwhText(last.kwh)}. Voir la consommation` });
    } else {
      rows.push({ fluid: "gas", label: named("Gaz", "Hier"), value: "pas encore relevé", aria: "Gaz : pas encore relevé. Voir la consommation" });
    }
  }
  return rows;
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

/** Ce que dit la page Consommation du gaz sous le graphique (état de l'extension), ou `""`. */
export function gasStateNote(g) {
  if (!g) return "";
  const notes = [];
  switch (g.state) {
    case "offline": notes.push("GRDF ne répond pas pour l'instant : les valeurs sont celles du dernier relevé."); break;
    case "unexpected": notes.push("Réponse inattendue de GRDF : le dernier relevé a été sauté."); break;
    case "rejected": notes.push("Identifiant ou mot de passe GRDF refusés : à corriger dans Ostal Server, sur le Mac. Les valeurs sont celles d'avant."); break;
    case "verification": notes.push("GRDF demande une vérification (CAPTCHA ou code) : à régler dans Ostal Server, sur le Mac. Les valeurs sont celles d'avant."); break;
    case "pce": notes.push("Le numéro de PCE est à préciser dans Ostal Server, sur le Mac."); break;
    default: break;
  }
  if (g.backfilling) notes.push("Reprise de l'historique en cours : les mois anciens arrivent peu à peu.");
  return notes.join(" ");
}

/** Le total des m³ des jours d'une période (barres de `dayBars`/`monthBars` appliquées au volume). */
export function volumeTotal(volume, bars) {
  const keys = new Set(bars.map((b) => b.key));
  let m3 = 0;
  let count = 0;
  for (const p of volume ?? []) {
    if (!Array.isArray(p) || !Number.isFinite(p[1]) || typeof p[0] !== "string") continue;
    if (keys.has(p[0]) || keys.has(p[0].slice(0, 7))) { m3 += p[1]; count += 1; }
  }
  return { m3: Math.round(m3 * 10) / 10, count };
}

/** La phrase d'état de la page de l'extension Gaz dans Réglages › Extensions (d'après `view.status`). */
export function gazparStatusText(view) {
  const s = view?.status ?? {};
  const day = (d) => (Number.isFinite(d?.kwh) ? `${kwhText(d.kwh)}${Number.isFinite(d.m3) ? ` (${m3Text(d.m3)})` : ""}` : "");
  const known = day(s.yesterday) ? `Hier : ${day(s.yesterday)}.` : day(s.latest) ? `Dernier jour relevé, ${shortDay(s.latest.date)} : ${day(s.latest)}.` : "";
  switch (s.state) {
    case "off": return "Inactive : Ostal ne se connecte pas à GRDF.";
    case "unconfigured": return "Aucun compte : l'identifiant et le mot de passe GRDF se saisissent dans Ostal Server.";
    case "waiting": return "Premier relevé en cours…";
    case "offline": return `GRDF ne répond pas pour l'instant. ${known}`.trim();
    case "unexpected": return "Réponse inattendue de GRDF : relevé sauté, nouvel essai demain.";
    case "rejected": return "Identifiant ou mot de passe refusés par GRDF : à corriger dans Ostal Server. Ostal n'essaiera plus tant qu'ils ne changent pas.";
    case "verification": return "GRDF demande une vérification (CAPTCHA ou code) qu'Ostal ne sait pas faire : à régler dans Ostal Server. Ostal n'essaiera plus d'ici là.";
    case "pce": return "PCE inconnu de ce compte, ou à choisir : à préciser dans Ostal Server.";
    case "ok": return known || "Relevés reçus ; aucun jour encore disponible.";
    default: return "";
  }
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

// ---- Graphique combiné de la page Consommation ------------------------------------------------------
// Routes lues en plus : `outside` de GET /api/energy → { enabled, daily: [[AAAA-MM-JJ, moyenne, min, max]] }
// (°C, 3 ans au plus ; vide tant que la Météo est éteinte), et GET /api/mode/history?since=AAAA-MM-JJ →
// { since, oldest, mode, intervals: [[début, fin, mode]], daily: [[AAAA-MM-JJ, part du temps vide (0 à 1)
// ou null]] } (« Absent » ou « Vacances », 6 mois au plus). Un jour inconnu reste `null`, jamais 0.

/** La température extérieure par jour : `Map(clé → { mean, min, max })` (vide sans Météo). */
export function outsideByDay(energy) {
  const o = energy?.outside;
  const map = new Map();
  if (!o?.enabled || !Array.isArray(o.daily)) return map;
  for (const p of o.daily) {
    if (Array.isArray(p) && typeof p[0] === "string" && [p[1], p[2], p[3]].every(Number.isFinite)) map.set(p[0], { mean: p[1], min: p[2], max: p[3] });
  }
  return map;
}

/** La part du temps où la maison était vide, par jour : `Map(clé → 0 à 1)` (les jours inconnus n'y sont pas). */
export function awayByDay(history) {
  const map = new Map();
  for (const p of history?.daily ?? []) {
    if (Array.isArray(p) && typeof p[0] === "string" && Number.isFinite(p[1])) map.set(p[0], Math.min(1, Math.max(0, p[1])));
  }
  return map;
}

const valueMap = (fluid) => new Map((fluid?.daily ?? []).filter((p) => Array.isArray(p) && Number.isFinite(p[1])).map((p) => [p[0], p[1]]));
const round1 = (v) => Math.round(v * 10) / 10;

/** Une entrée par jour des `n` jours qui finissent la veille de `today` : `{ key, label, title, electricity, gas,
 *  away, temp: { mean, min, max } | null }` ; une valeur inconnue est `null`, jamais 0. */
export function comboDays(energy, history, n, today) {
  const e = valueMap(electricity(energy));
  const g = valueMap(gas(energy));
  const away = awayByDay(history);
  const out = outsideByDay(energy);
  return dayBars([], n, today).map((b) => ({
    key: b.key, label: b.label, title: b.title,
    electricity: e.has(b.key) ? e.get(b.key) : null,
    gas: g.has(b.key) ? g.get(b.key) : null,
    away: away.has(b.key) ? away.get(b.key) : null,
    temp: out.get(b.key) ?? null,
  }));
}

/** Une entrée par mois des `n` derniers mois : sommes des kWh relevés, moyenne des parts d'absence connues et des
 *  températures moyennes connues (avec le minimum et le maximum du mois) ; `null` sans aucun jour connu. */
export function comboMonths(energy, history, n, today) {
  const months = monthBars([], n, today);
  const acc = new Map(months.map((m) => [m.key, { electricity: [0, 0], gas: [0, 0], away: [0, 0], temp: [0, 0, Infinity, -Infinity] }]));
  const add = (key, field, v) => { const a = acc.get(key.slice(0, 7)); if (a) { a[field][0] += v; a[field][1] += 1; } };
  for (const [k, v] of valueMap(electricity(energy))) add(k, "electricity", v);
  for (const [k, v] of valueMap(gas(energy))) add(k, "gas", v);
  for (const [k, v] of awayByDay(history)) add(k, "away", v);
  for (const [k, t] of outsideByDay(energy)) {
    const a = acc.get(k.slice(0, 7));
    if (!a) continue;
    a.temp[0] += t.mean; a.temp[1] += 1; a.temp[2] = Math.min(a.temp[2], t.min); a.temp[3] = Math.max(a.temp[3], t.max);
  }
  return months.map((m) => {
    const a = acc.get(m.key);
    return {
      key: m.key, label: m.label, title: m.title,
      electricity: a.electricity[1] ? round1(a.electricity[0]) : null,
      gas: a.gas[1] ? round1(a.gas[0]) : null,
      away: a.away[1] ? Math.round((a.away[0] / a.away[1]) * 1000) / 1000 : null,
      temp: a.temp[1] ? { mean: round1(a.temp[0] / a.temp[1]), min: a.temp[2], max: a.temp[3] } : null,
    };
  });
}

/** « 40 % » d'une part de 0 à 1. */
export const percentText = (share) => `${Math.round(share * 100)} %`;

/** « 7,2 °C ». */
export const celsiusText = (v) => `${v.toLocaleString("fr-FR", { minimumFractionDigits: 1, maximumFractionDigits: 1 })} °C`;

/** Les séries du graphique combiné : clé (celle des entrées), nom, classe de couleur et présence de données. */
export function comboSeries(entries) {
  const has = (f) => entries.some((d) => (f === "temp" ? d.temp !== null : Number.isFinite(d[f])));
  return [
    { key: "electricity", name: "Électricité", cls: "s1", present: has("electricity") },
    { key: "gas", name: "Gaz", cls: "s2", present: has("gas") },
    { key: "away", name: "Maison vide", cls: "away", present: has("away") },
    { key: "temp", name: "Dehors", cls: "s0", present: has("temp") },
  ];
}

/** La lecture d'un jour (ou d'un mois) sous le doigt : `[{ key, name, cls, value }]`, une par série cochée et
 *  présente (`show[key]`) ; « — » pour une valeur inconnue. */
export function comboReadout(entry, show) {
  if (!entry) return [];
  const kwh = (v) => (Number.isFinite(v) ? kwhText(v) : "—");
  const all = [
    { key: "electricity", name: "Électricité", cls: "s1", value: kwh(entry.electricity) },
    { key: "gas", name: "Gaz", cls: "s2", value: kwh(entry.gas) },
    { key: "away", name: "Maison vide", cls: "away", value: Number.isFinite(entry.away) ? percentText(entry.away) : "—" },
    { key: "temp", name: "Dehors", cls: "s0", value: entry.temp ? celsiusText(entry.temp.mean) : "—" },
  ];
  return all.filter((i) => show[i.key]);
}

/** La phrase sous le graphique : ce que montrent le fond et la courbe, et leurs limites ; `""` sans eux. */
export function comboNote(entries, history, months) {
  const present = new Map(comboSeries(entries).map((s) => [s.key, s.present]));
  const notes = [];
  if (present.get("away")) notes.push(`Fond grisé : part du temps où la maison était en mode Absent ou Vacances${months ? " (moyenne du mois)" : ""}, d'après le journal du mode (6 mois au plus).`);
  else if (history) notes.push("Aucun changement de mode connu sur cette période (le journal du mode remonte à 6 mois au plus).");
  if (present.get("temp")) notes.push(`Courbe en tirets : température extérieure moyenne ${months ? "du mois" : "du jour"} (°C, axe de droite), d'Open-Meteo.`);
  return notes.join(" ");
}
