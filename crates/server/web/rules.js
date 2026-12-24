// Automatismes en lecture seule (Réglages › Automatismes) : ce que fait chaque règle, sa dernière exécution connue et,
// quand il y en a une, la raison pour laquelle elle ne tourne pas. Tout vient de l'état complet (`rules`, `rule_runs`) et
// des événements `rules_changed` et `rule_run`. Fonctions pures, essayées par rules.test.mjs.
//
// Ce que le serveur ne dit pas, on ne l'invente pas : il ne note que les exécutions, depuis son démarrage (pas les fois
// où une condition a empêché la règle de partir). La page montre donc ce qui bloque EN CE MOMENT, jamais « à cause de ».
// L'adresse d'un appel web n'est jamais montrée : elle contient souvent une clé.
import { cameraBehavior, modeLabel } from "./mode.js";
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

// Les causes connues d'un échec, en une phrase. Le détail du serveur est écrit pour le journal (« pas de cluster On/Off »,
// un code de statut, un message de curl) : il n'est jamais montré tel quel. `who` : l'appareil visé.
const CAUSES = [
  [/non connecté|injoignable/, (who) => `${who} ne répond plus`],
  [/pas de réponse à la commande/, (who) => `${who} n'a pas répondu`],
  [/refusée par l'appareil/, (who) => `${who} a refusé l'ordre`],
  [/appareil inconnu|n'est plus dans l'extension/, () => "un de ses appareils n'existe plus"],
  [/ne se commande pas|n'est pas un volet|ne sait qu'ouvrir et fermer/, (who) => `${who} ne peut pas faire cela`],
  [/Somfy refuse l'identifiant/, () => "Somfy refuse l'identifiant ou le mot de passe"],
  [/extension Somfy est éteinte/, () => "l'extension Somfy est éteinte ou sans mot de passe"],
  [/Somfy refuse l'ordre|Somfy vient de refuser/, (who) => `Somfy a refusé l'ordre à ${who}`],
  [/trop de demandes/, () => "Somfy a reçu trop de demandes"],
  [/Somfy ne répond pas|réponse inattendue de Somfy|pas de réponse de l'extension/, () => "Somfy n'a pas répondu"],
  [/ordres en attente|en attente|ordre abandonné/, (who) => `l'ordre à ${who} n'est pas parti`],
  [/action inconnue/, () => "le serveur ne connaît pas une de ses actions"],
];
const STOPS = [
  [/supprimée/, "l'automatisme a été supprimé pendant l'attente"],
  [/désactivée/, "l'automatisme a été coupé pendant l'attente"],
  [/modifiée/, "l'automatisme a été modifié pendant l'attente"],
  [/changé de mode/, "la maison a changé de mode"],
];

/** « Volet : fermer (appareil non connecté…, même au second essai) » → « Volet » ne répond plus. La cause suit l'ordre
 *  après « : » (échec tout de suite) ou entre parenthèses (second essai raté ou abandonné : sa raison n'est pas la panne). */
function failureText(text) {
  if (text.startsWith("webhook")) {
    const code = /HTTP (\d{3})/.exec(text)?.[1];
    if (code) return `l'adresse web a refusé (code ${code})`;
    return /adresse invalide|caractère interdit/.test(text) ? "l'adresse web ou son texte n'est pas valable" : "l'adresse web n'a pas répondu";
  }
  const mode = /^mode (\S+) non changé/.exec(text);
  if (mode) return `la maison n'est pas passée en mode ${mode[1]}`;
  const m = /^(.+?) : (?:allumer|éteindre|inverser|ouvrir à \d+ %|ouvrir|fermer|arrêter)(?:(?: ?: | \()(.*))?$/.exec(text);
  // Un appareil sans nom connu du serveur est écrit par son numéro : il n'est pas montré.
  const who = m && !/^[0-9A-F]{16}$/.test(m[1]) ? quoted(m[1]) : "un appareil";
  const cause = (m ? m[2] ?? "" : text).split(", pas de nouvel essai")[0]; // jamais cherchée dans le nom de l'appareil
  const known = CAUSES.find(([re]) => re.test(cause));
  if (known) return known[1](who);
  return m ? `l'ordre à ${who} a échoué` : "une action a échoué";
}

/** Le compte rendu d'une exécution : `outcome` « ok », « stopped » (arrêté après une attente : le serveur le note
 *  « réussi », la suite n'a pourtant pas eu lieu), « restarted » (un départ plus récent l'a remplacé : c'est lui qui fera
 *  la suite), « missed » (jamais parti) ou « failed », et la raison en mots simples (`""` si tout a réussi). */
export function runOutcome(run) {
  const bad = new Set();
  let missed = false;
  let stopped = null;
  for (const p of String(run.detail ?? "").split(" ; ")) {
    if (p.startsWith("échec : ")) bad.add(failureText(p.slice(8)));
    else if (p.startsWith("refusé : ")) bad.add("un automatisme déclenché par un visage n'a pas le droit de faire cela");
    else if (p.startsWith("arrêtée : ")) { stopped = "stopped"; bad.add(STOPS.find(([re]) => re.test(p))?.[1] ?? "la suite n'était plus voulue"); }
    else if (p.startsWith("suite abandonnée : ")) bad.add("le Mac ou Ostal Server s'est arrêté avant la fin");
    else if (p.startsWith("pas exécutée à ")) { missed = true; bad.add("le Mac ou Ostal Server était arrêté à cette heure-là"); }
    else if (p.startsWith("ignorée : ")) { missed = true; bad.add("il n'avait pas fini ses exécutions d'avant"); }
    else if (p.startsWith("relancée pendant l'attente") || p === "remplacée par un déclenchement plus récent") stopped = "restarted";
  }
  return { outcome: missed ? "missed" : !run.ok ? "failed" : stopped ?? "ok", why: [...bad].join(", ") };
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

/** Ce que le déclencheur dit d'une condition au moment où la règle part (le serveur regarde les conditions après le
 *  changement) : `true` toujours remplie, `false` jamais, `null` il ne la fixe pas, « later » elle porte sur la mesure même
 *  qui déclenche : sa valeur de maintenant n'apprend rien. */
function settledByTrigger(t, c) {
  if (t.type === "Mode" && c.type === "Mode") return (c.is ?? []).includes(t.to);
  if (t.type !== c.type || t.node_id !== c.node_id) return null;
  if (t.type === "Contact") return t.open === c.open;
  if (t.type === "Switch") return t.on === c.on;
  if (t.type !== "Threshold" || t.measure !== c.measure) return null;
  if (t.above === c.above && (t.above ? c.value <= t.value : c.value >= t.value)) return true;
  if (t.above !== c.above && (t.above ? c.value <= t.value : c.value >= t.value)) return false;
  return "later";
}

/** Une caméra ne déclenche rien si elle est muette, arrêtée, ou seulement en direct : le serveur n'analyse que les caméras
 *  en Surveillance dans le mode actuel (hub/cameras.rs, `cameras_to_watch`). Un ancien serveur sans `modes` : on se tait. */
function cameraBlockers(t, cameras, mode, broken, waiting) {
  const inMode = waiting.size && [...waiting].some((w) => w.startsWith("la maison est en mode")) ? "dans ce mode" : `en mode ${modeLabel(mode)}`;
  const muted = (c) => c.status?.state === "unreachable";
  const doing = (c) => (c.modes ? cameraBehavior(c, mode) : "surveillance");
  if (t.camera_id == null) {
    const watching = cameras.filter((c) => doing(c) === "surveillance");
    if (!cameras.length) broken.add("il n'y a aucune caméra");
    else if (!watching.length) waiting.add(`aucune caméra n'est en surveillance ${inMode}`);
    else if (watching.every(muted)) broken.add(watching.length > 1 ? "les caméras en surveillance ne répondent plus" : `${quoted(watching[0].name)} ne répond plus`);
    return;
  }
  const cam = cameras.find((c) => c.id === t.camera_id);
  if (!cam) { broken.add("sa caméra n'existe plus"); return; }
  const does = doing(cam);
  if (does === "eteinte") waiting.add(`${quoted(cam.name)} est arrêtée ${inMode}`);
  else if (does === "diffusion") waiting.add(`${quoted(cam.name)} n'est pas en surveillance ${inMode}`);
  if (does !== "eteinte" && muted(cam)) broken.add(`${quoted(cam.name)} ne répond plus`);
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
  const check = (id) => {
    if (id == null) return;
    const d = devices.get(id);
    if (!d) broken.add("un de ses appareils n'existe plus");
    else if (d.status?.state === "unreachable") broken.add(`${quoted(d.info.name)} ne répond plus`);
  };
  const awaited = t.type === "Unreachable" && devices.has(t.node_id) ? t.node_id : null; // son silence est ce que la règle attend
  if (awaited === null) check(t.node_id);
  for (const c of rule.conditions ?? []) if (awaited === null || c.node_id !== awaited) check(c.node_id);
  for (const a of rule.actions ?? []) check(a.node_id);
  for (const c of rule.conditions ?? []) {
    const settled = settledByTrigger(t, c);
    if (settled === false) broken.add(`son déclencheur et sa condition se contredisent (${conditionText(c, names)})`);
    else if (settled === null && conditionFalse(c, { devices, mode })) waiting.add(c.type === "Mode" ? `la maison est en mode ${modeLabel(mode)}` : `condition non remplie (${conditionText(c, names)})`);
  }
  if (t.type === "Detection") cameraBlockers(t, cameras, mode, broken, waiting);
  return { broken: [...broken], waiting: [...waiting] };
}

/** Une rangée de la page : { id, name, active, sentence, last, lastTone, broken, waiting }. */
export function ruleRow(rule, runs, house, now = Date.now()) {
  const run = lastRun(rule.id, runs);
  let last = "Aucune exécution connue depuis le démarrage du serveur";
  let lastTone = "";
  if (run) {
    const { outcome, why } = runOutcome(run);
    const word = { ok: "réussie", stopped: "arrêtée en route", restarted: "remplacée par un départ plus récent", missed: "manquée", failed: "échouée" }[outcome];
    last = `Dernière exécution : ${whenText(run.at, now)}, ${word}${why ? ` : ${why}` : ""}`;
    lastTone = { failed: "error", missed: "error", stopped: "warn" }[outcome] ?? "";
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
