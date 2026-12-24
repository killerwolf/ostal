// Automatismes en lecture seule (Réglages › Automatismes) : ce que fait chaque règle, sa dernière exécution connue et,
// quand il y en a une, la raison pour laquelle elle ne tourne pas. Tout vient de l'état complet (`rules`, `rule_runs`) et
// des événements `rules_changed` et `rule_run`. Fonctions pures, essayées par rules.test.mjs.
//
// Ce que le serveur ne dit pas, on ne l'invente pas : il ne note que les exécutions, depuis son démarrage (pas les fois
// où une condition a empêché la règle de partir). La page montre donc ce qui bloque EN CE MOMENT, jamais « à cause de ».
// L'adresse d'un appel web n'est jamais montrée : elle contient souvent une clé.
import { modeLabel } from "./mode.js";
import { whenText } from "./events.js";

const METRICS = { Temperature: "temperature", Humidity: "humidity", Power: "power", Energy: "energy", Battery: "battery", Position: "position" };
const MEASURES = { Temperature: ["la température", "°C"], Humidity: ["l'humidité", "%"], Power: ["la puissance", "W"], Energy: ["l'énergie", "kWh"], Battery: ["la pile", "%"], Position: ["l'ouverture", "%"] };
const CLASSES = { personne: "une personne", chat: "un chat", chien: "un chien", vehicule: "un véhicule" };
const TRIGGERS = ["Contact", "Threshold", "Switch", "Unreachable", "Time", "Mode", "Detection"];
const DAYS = ["lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche"];

/** Les guillemets collés au nom par des espaces insécables. */
const quoted = (name) => `«\u00a0${name}\u00a0»`;
const two = (n) => String(n).padStart(2, "0");
const hm = ([h, m]) => `${two(h)}:${two(m)}`;
const list = (words, last) => (words.length < 2 ? words[0] ?? "" : `${words.slice(0, -1).join(", ")} ${last} ${words.at(-1)}`);
const capital = (s) => s.charAt(0).toUpperCase() + s.slice(1);

/** « 45 s », « 10 min », « 2 h ». */
function duration(s) {
  if (s < 60) return `${s} s`;
  if (s < 3600 || s % 3600) return `${Math.round(s / 60)} min`;
  return `${s / 3600} h`;
}

/** Les noms de la maison pour les phrases : `devices` (Map de l'app) et `cameras` (liste du serveur). */
export function namesOf(devices, cameras = []) {
  return {
    device: (id) => (devices.has(id) ? quoted(devices.get(id).info.name) : "un appareil qui n'existe plus"),
    camera: (id) => { const c = cameras.find((x) => x.id === id); return c ? quoted(c.name) : "une caméra qui n'existe plus"; },
  };
}

function measureText(c) {
  const [name, unit] = MEASURES[c.measure] ?? ["une mesure", ""];
  return `${name} ${c.above ? "dépasse" : "passe sous"} ${String(c.value).replace(".", ",")}${unit ? ` ${unit}` : ""}`;
}

/** « tous les jours », « du lundi au vendredi », « le samedi et le dimanche ». */
export function daysText(days = []) {
  const on = DAYS.filter((_, i) => days[i] !== false);
  if (on.length === 7) return "tous les jours";
  if (!on.length) return "aucun jour choisi";
  if (on.length === 5 && !on.includes("samedi") && !on.includes("dimanche")) return "du lundi au vendredi";
  return list(on.map((d) => `le ${d}`), "et");
}

function triggerText(t, names) {
  switch (t?.type) {
    case "Contact": return `Quand ${names.device(t.node_id)} ${t.open ? "s'ouvre" : "se ferme"}`;
    case "Threshold": return `Quand ${measureText(t)} (${names.device(t.node_id)})${t.for_s ? ` pendant ${duration(t.for_s)}` : ""}`;
    case "Switch": return `Quand ${names.device(t.node_id)} ${t.on ? "s'allume" : "s'éteint"}`;
    case "Unreachable": return `Quand ${names.device(t.node_id)} ne répond plus depuis ${duration(t.for_s ?? 0)}`;
    case "Time": return `À ${hm([t.hour, t.minute])}, ${daysText(t.days)}`;
    case "Mode": return `Quand la maison passe en mode ${modeLabel(t.to)}`;
    case "Detection": {
      const who = { unknown: "quelqu'un d'inconnu", house: "quelqu'un de la maison", person: "une personne précise" }[t.faces?.type];
      const what = who ?? (t.classes?.length ? list(t.classes.map((c) => CLASSES[c] ?? "un objet"), "ou") : "quelque chose");
      return `Quand ${t.camera_id == null ? "une caméra" : names.camera(t.camera_id)} voit ${what}`;
    }
    default: return "Déclencheur inconnu de cette app";
  }
}

function conditionText(c, names) {
  switch (c?.type) {
    case "TimeBetween": return `entre ${hm(c.from)} et ${hm(c.to)}`;
    case "Contact": return `si ${names.device(c.node_id)} est ${c.open ? "ouvert" : "fermé"}`;
    case "Switch": return `si ${names.device(c.node_id)} est ${c.on ? "allumé" : "éteint"}`;
    case "Threshold": return `si ${measureText(c)} (${names.device(c.node_id)})`;
    case "Mode": return `en mode ${list((c.is ?? []).map(modeLabel), "ou")}`;
    default: return "si une condition inconnue de cette app est remplie";
  }
}

function actionText(a, names) {
  switch (a?.type) {
    case "Notify": return "envoyer une notification";
    case "SetOnOff": return `${{ On: "allumer", Off: "éteindre" }[a.command] ?? "inverser"} ${names.device(a.node_id)}`;
    case "SetCover": {
      if (typeof a.command === "object") return `ouvrir ${names.device(a.node_id)} à ${a.command?.Position} %`;
      return `${{ Open: "ouvrir", Close: "fermer" }[a.command] ?? "arrêter"} ${names.device(a.node_id)}`;
    }
    case "Webhook": return "appeler une adresse web";
    case "Delay": return `attendre ${duration(a.seconds)}`;
    case "SetMode": return `passer en mode ${modeLabel(a.mode)}`;
    default: return "une action inconnue de cette app";
  }
}

/** « Quand « Porte » s'ouvre, entre 22:00 et 07:00 : allumer « Plafonnier », envoyer une notification. » */
export function ruleSentence(rule, names) {
  const when = [triggerText(rule.trigger, names), ...(rule.conditions ?? []).map((c) => conditionText(c, names))].join(", ");
  const what = (rule.actions ?? []).map((a) => actionText(a, names));
  return `${when} : ${what.length ? what.join(", ") : "ne rien faire"}.`;
}

/** Le compte rendu d'une exécution : `outcome` « ok », « stopped » (arrêté après une attente : le serveur le note
 *  « réussi », la suite n'a pourtant pas eu lieu) ou « failed », et la raison en mots simples (`""` si tout a réussi). */
export function runOutcome(run) {
  const parts = String(run.detail ?? "").split(" ; ");
  const bad = [];
  let stopped = false;
  for (const p of parts) {
    if (p.startsWith("échec : webhook")) {
      const code = /HTTP (\d{3})/.exec(p)?.[1];
      bad.push(code ? `l'adresse web a refusé (code ${code})` : "l'adresse web n'a pas répondu");
    } else if (p.startsWith("échec : ")) bad.push(p.slice(8));
    else if (p.startsWith("refusé : ")) bad.push(p.slice(9));
    else if (p.startsWith("arrêtée : ")) { stopped = true; bad.push(p.slice(10)); }
  }
  const outcome = !run.ok ? "failed" : stopped ? "stopped" : "ok";
  const why = bad.join(" ; ").replace(/\bla règle a été (\S+?)e\b/g, "l'automatisme a été $1").replace(/\binjoignables?\b/g, "ne répond plus");
  return { outcome, why };
}

/** La dernière exécution connue d'une règle (`runs` : les plus récentes en dernier) ; `null` : aucune. */
export const lastRun = (id, runs) => runs.filter((r) => r.rule_id === id).at(-1) ?? null;

/** Une condition est-elle fausse en ce moment ? `null` : on ne sait pas (l'heure dépend de l'horloge du Mac, pas de
 *  celle du téléphone ; un appareil muet n'a pas de valeur sûre). */
function conditionFalse(c, { devices, mode }) {
  const d = devices.get(c.node_id);
  const read = (metric) => (d && d.status?.state !== "unreachable" ? d.latest?.[metric]?.value ?? null : null);
  if (c.type === "Mode") return !(c.is ?? []).includes(mode);
  if (c.type === "Contact") { const v = read("open"); return v === null ? null : (v > 0) !== c.open; }
  if (c.type === "Switch") { const v = read("on_off"); return v === null ? null : (v > 0) !== c.on; }
  if (c.type === "Threshold") { const v = read(METRICS[c.measure]); return v === null ? null : !(c.above ? v > c.value : v < c.value); }
  return null;
}

/** Ce qui empêche la règle de tourner en ce moment, seulement ce qui se prouve d'après l'état reçu. `broken` : quelque
 *  chose est à réparer (appareil muet ou disparu) ; `waiting` : tout va bien, une condition n'est pas remplie. */
export function blockers(rule, { devices, cameras = [], mode }) {
  const broken = new Set();
  const waiting = new Set();
  if (!rule.enabled) return { broken: [], waiting: [] };
  const names = namesOf(devices, cameras);
  const t = rule.trigger ?? {};
  if (!TRIGGERS.includes(t.type)) broken.add("déclencheur inconnu");
  if (t.type === "Time" && (t.days ?? []).length && t.days.every((d) => d === false)) broken.add("aucun jour choisi");
  if (t.type === "Detection" && t.camera_id != null && !cameras.some((c) => c.id === t.camera_id)) broken.add("sa caméra n'existe plus");
  const check = (id) => {
    if (id == null) return;
    const d = devices.get(id);
    if (!d) broken.add("un de ses appareils n'existe plus");
    else if (d.status?.state === "unreachable") broken.add(`${quoted(d.info.name)} ne répond plus`);
  };
  if (t.type !== "Unreachable" || !devices.has(t.node_id)) check(t.node_id);
  for (const c of rule.conditions ?? []) check(c.node_id);
  for (const a of rule.actions ?? []) check(a.node_id);
  for (const c of rule.conditions ?? []) {
    if (conditionFalse(c, { devices, mode })) waiting.add(c.type === "Mode" ? `la maison est en mode ${modeLabel(mode)}` : `condition non remplie (${conditionText(c, names)})`);
  }
  return { broken: [...broken], waiting: [...waiting] };
}

/** Une rangée de la page : { id, name, active, sentence, last, lastTone, broken, waiting }. */
export function ruleRow(rule, runs, house, now = Date.now()) {
  const run = lastRun(rule.id, runs);
  let last = "Aucune exécution connue depuis le démarrage du serveur";
  let lastTone = "";
  if (run) {
    const { outcome, why } = runOutcome(run);
    const word = { ok: "réussie", stopped: "arrêtée en route", failed: "échouée" }[outcome];
    last = `Dernière exécution : ${whenText(run.at, now)}, ${word}${why ? ` : ${why}` : ""}`;
    lastTone = outcome === "failed" ? "error" : outcome === "stopped" ? "warn" : "";
  }
  return {
    id: rule.id, name: rule.name, active: Boolean(rule.enabled), sentence: capital(ruleSentence(rule, namesOf(house.devices, house.cameras))),
    last, lastTone, ...blockers(rule, house),
  };
}

/** La valeur de la rangée « Automatismes » de Réglages : « 3 actifs », « Aucun ». */
export function rulesValue(rules) {
  if (!rules) return "";
  if (!rules.length) return "Aucun";
  const n = rules.filter((r) => r.enabled).length;
  return n === 0 ? "Aucun actif" : `${n} actif${n > 1 ? "s" : ""}`;
}
