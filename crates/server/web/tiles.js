// Ce qu'on affiche pour un appareil : les mêmes règles que le client de bureau
// (crates/client/src/ui/devices.rs) : une valeur par appareil, « Ne répond plus » et « pile faible »
// seulement quand c'est anormal, « Ouverte » / « Fermée » au féminin (porte, fenêtre).
// Lexique (règle R3) : « ne répond plus », jamais « injoignable », y compris dans la phrase d'état de `statusSummary`
// (jumelle de `protocol::status`).
import { ICONS, shutterIcon } from "./icons.js";
import { whenText } from "./events.js";

export const NO_VALUE = "—";
export const NOT_RESPONDING = "Ne répond plus";

const metric = (d, name) => d.latest[name];
export const isOn = (d) => (metric(d, "on_off") ? metric(d, "on_off").value > 0.5 : null);
export const isOpen = (d) => (metric(d, "open") ? metric(d, "open").value > 0.5 : null);
export const position = (d) => metric(d, "position")?.value ?? null;
export const temperature = (d) => metric(d, "temperature")?.value ?? null;
export const batteryLow = (d) => (metric(d, "battery_low")?.value ?? 0) > 0.5;

export function isStale(d) {
  const state = d.status?.state;
  return state === "unreachable" || (state === "connecting" && d.last_seen == null);
}

const oneDecimal = (c) => `${c.toFixed(1).replace(".", ",")} °C`;

export function watts(w) {
  if (Math.abs(w) >= 1000) return `${(w / 1000).toFixed(2).replace(".", ",")} kW`;
  if (Math.abs(w) >= 10) return `${Math.round(w)} W`;
  return `${w.toFixed(1).replace(".", ",")} W`;
}

export const openLabel = (open) => (open ? "Ouverte" : "Fermée");

/** Pictogramme choisi par l'utilisateur, sinon déduit de ce que l'appareil fait. */
export function symbolOf(d) {
  if (d.info.icon) return d.info.icon;
  const caps = d.info.caps;
  const types = (d.info.device_types ?? []).join(" ");
  if (caps.contact) return "Door";
  if (caps.cover) return "Shutter";
  if (caps.temperature) return "Thermometer";
  if (caps.power || (caps.on_off && types.includes("Prise"))) return "Plug";
  if (types.includes("Lampe")) return "Light";
  if (types.includes("Interrupteur")) return "Button";
  return null;
}

// Les appareils d'une extension (volets Somfy…) ont des identifiants dans cette plage
// (protocol::events::EXTENSION_ID_MIN..=MAX) ; ils sont en texte, car ils dépassent 2^53.
const EXTENSION_MIN = 0xffffffef00000000n;
const EXTENSION_MAX = 0xffffffefffffffffn;
export function isExtensionDevice(d) {
  try {
    const n = BigInt(d.id);
    return n >= EXTENSION_MIN && n <= EXTENSION_MAX;
  } catch {
    return false;
  }
}

/** Un volet d'extension sans retour d'état (RTS) : ce qu'on affiche est le dernier ordre donné par
 *  Ostal, pas l'état réel ; il ne sait qu'ouvrir et fermer (ni arrêt, ni mouvement en cours). */
export const isAssumedCover = (d) => Boolean(d.info.caps.cover) && !d.info.caps.cover_position && isExtensionDevice(d);

export const ASSUMED_NOTE = "d'après le dernier ordre d'Ostal";

const coverIsOpen = (d) => {
  const p = position(d);
  return p != null ? p > 0 : d.cover_motion === "opening";
};
const coverIsMoving = (d, expect) =>
  (expect && expect.motion) || d.cover_motion === "opening" || d.cover_motion === "closing";

function coverValue(d, expectedMotion) {
  if (isAssumedCover(d)) {
    const p = position(d);
    return p == null ? UNKNOWN_POSITION : p > 0 ? "Ouvert" : "Fermé";
  }
  const motion = expectedMotion ?? d.cover_motion;
  const arrow = motion === "opening" ? " ▲" : motion === "closing" ? " ▼" : "";
  const p = position(d);
  let base;
  if (p != null && p <= 0) base = "Fermé";
  else if (p != null && p >= 100) base = "Ouvert";
  else if (p != null) base = `${Math.round(p)} %`;
  else if (d.info.caps.cover_position) base = NO_VALUE;
  else return motion === "opening" ? "S'ouvre" : motion === "closing" ? "Se ferme" : UNKNOWN_POSITION;
  return `${base}${arrow}`;
}

/** Un volet qui n'a jamais dit où il est : on ne devine pas s'il faut l'ouvrir ou le fermer, on propose les deux. */
const UNKNOWN_POSITION = "Position inconnue";
const coverUnknown = (d, expect) => position(d) == null && !coverIsMoving(d, expect);

/**
 * La tuile d'un appareil. `expect` : une commande qui vient de partir (retour visuel immédiat).
 * action : "toggle" | "cover-open" | "cover-close" | "cover-stop" | "detail".
 */
export function tileOf(d, expect) {
  const caps = d.info.caps;
  const stale = isStale(d);
  const on = expect?.on ?? isOn(d);
  const symbol = symbolOf(d);
  let icon;
  let iconWarn = false;
  switch (symbol) {
    case "Light": icon = on ? ICONS.lightOn : ICONS.lightOff; break;
    case "Plug": icon = on ? ICONS.plugOn : ICONS.plugOff; break;
    case "Door":
    case "Window": {
      const open = stale ? null : isOpen(d);
      const window_ = symbol === "Window";
      icon = open ? (window_ ? ICONS.windowOpen : ICONS.doorOpen) : (window_ ? ICONS.windowClosed : ICONS.doorClosed);
      iconWarn = open === true;
      break;
    }
    case "Shutter": icon = shutterIcon(stale ? null : position(d)); break;
    case "Thermometer": icon = ICONS.thermometer; break;
    case "Button": icon = ICONS.button; break;
    default: icon = caps.temperature ? ICONS.thermometer : ICONS.generic;
  }
  let value = null;
  let valueWarn = false;
  let small = null; // { kind: "" | "warn" | "err", text }
  if (stale) {
    small = d.status?.state === "connecting" ? { kind: "", text: "Connexion…" } : { kind: "err", text: NOT_RESPONDING };
  } else if (caps.temperature) {
    const t = temperature(d);
    value = t == null ? null : oneDecimal(t);
    const h = metric(d, "humidity");
    if (h) small = { kind: "", text: `${Math.round(h.value)} %` };
  } else if (caps.contact) {
    const open = isOpen(d);
    if (open != null) { value = openLabel(open); valueWarn = open; }
  } else if (caps.cover) {
    value = coverValue(d, expect?.motion);
    if (isAssumedCover(d) && position(d) != null) small = { kind: "", text: ASSUMED_NOTE };
  } else if (caps.on_off) {
    if (on === true) value = metric(d, "power") ? watts(metric(d, "power").value) : "Allumée";
    else value = on === false ? "Éteinte" : NO_VALUE;
  } else if (caps.power) {
    value = metric(d, "power") ? watts(metric(d, "power").value) : null;
  } else if (symbol === "Button") {
    value = "Bouton";
  }
  const low = batteryLow(d) && !stale;
  if (low) small = { kind: "warn", text: "pile faible" }; // le mot remplace l'humidité

  let action = "detail";
  if (!stale) {
    if (caps.cover) {
      // Un volet sans retour d'état ne s'arrête pas : le tap l'ouvre ou le ferme, d'après son
      // dernier ordre.
      action = !isAssumedCover(d) && coverIsMoving(d, expect) ? "cover-stop" : coverIsOpen(d) ? "cover-close" : "cover-open";
    } else if (symbol === "Light" && caps.on_off) {
      action = "toggle"; // seules les lumières se basculent d'un tap : une prise peut alimenter un frigo
    }
  }
  return { icon, iconWarn, value, valueWarn, small, lit: symbol === "Light" && on === true, dim: stale, lowBattery: low, action };
}

/** Un pont expose d'autres appareils, ou se déclare « Passerelle ». */
function bridgeIds(devices) {
  const ids = new Set();
  for (const d of devices.values()) {
    const b = d.info.bridge;
    if (b && devices.has(b.node_id)) ids.add(b.node_id);
    if ((d.info.device_types ?? []).includes("Passerelle")) ids.add(d.id);
  }
  return ids;
}

/** Pièce d'un appareil : la première pose qui tombe dans une pièce (HomePlan::room_of). */
export function roomOf(plan, id) {
  const inRoom = (floor, item) => {
    const rooms = floor.rooms ?? [];
    for (let i = rooms.length - 1; i >= 0; i--) {
      const r = rooms[i];
      if (item.x >= r.x && item.x <= r.x + r.w && item.y >= r.y && item.y <= r.y + r.h) {
        return { floor, room: r };
      }
    }
    return null;
  };
  for (const floor of plan?.floors ?? []) {
    for (const item of floor.items ?? []) {
      if (item.kind?.type !== "Device" || item.kind.node_id !== id) continue;
      const hit = inRoom(floor, item);
      if (hit) return hit;
    }
  }
  // Un volet qui équipe une porte ou une fenêtre est dans la pièce de cette ouverture.
  const link = (plan?.shutters ?? []).find((l) => String(l.node_id) === String(id));
  if (link) {
    for (const floor of plan?.floors ?? []) {
      const item = (floor.items ?? []).find((i) => String(i.id) === String(link.id));
      const hit = item && inRoom(floor, item);
      if (hit) return hit;
    }
  }
  return null;
}

/** Les pièces (dans l'ordre du plan), « Sans pièce », et à part les ponts. */
export function groups(devices, plan) {
  const bridges = bridgeIds(devices);
  const byName = (a, b) => devices.get(a).info.name.toLowerCase().localeCompare(devices.get(b).info.name.toLowerCase(), "fr") || (a < b ? -1 : 1);
  const perRoom = new Map();
  const loose = [];
  for (const id of devices.keys()) {
    if (bridges.has(id)) continue;
    const hit = roomOf(plan, id);
    if (!hit) { loose.push(id); continue; }
    const key = `${hit.floor.id}/${hit.room.id}`;
    if (!perRoom.has(key)) perRoom.set(key, []);
    perRoom.get(key).push(id);
  }
  const result = [];
  const floors = plan?.floors ?? [];
  for (const floor of floors) {
    for (const room of floor.rooms ?? []) {
      const key = `${floor.id}/${room.id}`;
      const ids = perRoom.get(key);
      if (ids) {
        result.push({ key, title: room.name, note: floors.length > 1 ? floor.name : null, ids: ids.sort(byName) });
      }
    }
  }
  if (loose.length) result.push({ key: "loose", title: "Sans pièce", note: null, ids: loose.sort(byName) });
  return { groups: result, bridges: [...bridges].sort(), averages: roomAverages(devices, plan) };
}

/** Température moyenne de chaque pièce (capteurs joignables), arrondie à la décimale affichée. */
export function roomAverages(devices, plan) {
  const sums = new Map();
  for (const d of devices.values()) {
    const t = temperature(d);
    if (t == null || isStale(d)) continue;
    const hit = roomOf(plan, d.id);
    if (!hit) continue;
    const key = `${hit.floor.id}/${hit.room.id}`;
    const e = sums.get(key) ?? [0, 0];
    sums.set(key, [e[0] + t, e[1] + 1]);
  }
  const out = new Map();
  for (const [key, [sum, n]] of sums) out.set(key, Math.round((sum / n) * 10) / 10);
  return out;
}

/** Palier de température le plus proche (16 ou moins : bleu ; 24 ou plus : rouge). */
export function tempClass(celsius) {
  const step = Math.max(16, Math.min(24, Math.round(celsius / 2) * 2));
  return `t${step}`;
}

export const formatTemperature = oneDecimal;

// ---------------------------------------------------------------------------
// La phrase d'état : jumelle de `protocol::status` (crates/protocol/src/status.rs) ; les mêmes
// textes, mot pour mot, essayés par tiles.test.mjs avec les mêmes cas.
// ---------------------------------------------------------------------------

/** Le nom est entre guillemets français : « « Lampe d'Adam » ne répond plus. »,
 *  « « A » et « B » ne répondent plus. », « « A », « B » et 1 autre ne répondent plus. » ; pour des
 *  caméras, « La caméra « X » ne répond plus. » et « Les caméras … ». */
export function unreachablePhrase(names, cameras = false) {
  const one = cameras ? "La caméra " : "";
  const many = cameras ? "Les caméras " : "";
  if (names.length === 0) return "";
  if (names.length === 1) return `${one}« ${names[0]} » ne répond plus.`;
  if (names.length === 2) return `${many}« ${names[0]} » et « ${names[1]} » ne répondent plus.`;
  const others = names.length - 2;
  return `${many}« ${names[0]} », « ${names[1]} » et ${others} ${others > 1 ? "autres" : "autre"} ne répondent plus.`;
}

/** Le seuil d'une panne d'ensemble (jumelle de `protocol::status::dropped_together`) : au moins 3
 *  appareils, dont 80 % ou plus injoignables au même moment. */
export function droppedTogether(unreachable, total) {
  return total >= 3 && unreachable <= total && unreachable * 10 >= total * 8;
}

/** « Tous les appareils ont décroché en même temps : … » (ou « La plupart des appareils … »). */
export function droppedTogetherPhrase(all) {
  const lead = all ? "Tous les" : "La plupart des";
  return `${lead} appareils ont décroché en même temps : le Mac n'est sans doute plus sur le réseau de la maison (Wi-Fi, IPv6). Vérifiez le Wi-Fi du Mac.`;
}

/** Le titre pour `n` points (catégories) à regarder. */
export function headline(n) {
  if (n === 0) return "La maison va bien.";
  if (n === 1) return "Une chose à regarder";
  if (n === 2) return "Deux choses à regarder";
  return `${n} choses à regarder`;
}

/** « 10 appareils, tous répondent. » (le détail quand tout va bien). */
export function allReachable(devices) {
  if (devices === 0) return "Aucun appareil.";
  if (devices === 1) return "1 appareil, il répond.";
  return `${devices} appareils, tous répondent.`;
}

/**
 * Les points à regarder : une catégorie qui demande attention, jamais un appareil. `points` :
 * [{ kind: "devices" | "together" | "cameras" | "other", names?: [], all?: bool, text?: "" }]. Le détail est la phrase du
 * premier point non vide, les appareils passant d'abord, puis les caméras, puis les autres.
 */
export function summarize(points, deviceCount) {
  const rank = { devices: 0, together: 0, cameras: 1, other: 2 };
  const phrase = (p) => {
    if (p.kind === "other") return String(p.text ?? "").trim();
    if (p.kind === "together") return droppedTogetherPhrase(Boolean(p.all));
    return unreachablePhrase(p.names ?? [], p.kind === "cameras");
  };
  const real = points.filter((p) => phrase(p) !== "");
  const first = real.reduce((best, p) => (best === null || rank[p.kind] < rank[best.kind] ? p : best), null);
  return {
    count: real.length,
    title: headline(real.length),
    detail: first ? phrase(first) : allReachable(deviceCount),
  };
}

/** Un appareil « injoignable » au sens de la phrase d'état : le serveur l'a déclaré tel. Un
 *  appareil qui se connecte encore n'est pas à regarder. */
export const isUnreachable = (d) => d.status?.state === "unreachable";

/**
 * La phrase d'état de l'accueil : `devices` est la Map de l'app, `cameras` la liste du serveur.
 * Les ponts n'entrent ni dans le compte ni dans les noms (comme sur le Mac). Rend
 * { title, detail, count, ok }.
 */
export function statusSummary(devices, cameras = []) {
  const bridges = bridgeIds(devices);
  const shown = [...devices.values()].filter((d) => !bridges.has(d.id));
  const byName = (a, b) => a.localeCompare(b, "fr");
  const down = shown.filter(isUnreachable).map((d) => d.info.name).sort(byName);
  const points = [
    droppedTogether(down.length, shown.length)
      ? { kind: "together", all: down.length === shown.length }
      : { kind: "devices", names: down },
    { kind: "cameras", names: (cameras ?? []).filter((c) => c.status?.state === "unreachable").map((c) => c.name).sort(byName) },
  ];
  const s = summarize(points, shown.length);
  return { ...s, ok: s.count === 0 };
}

/** La ligne d'alerte de Maison (une seule, 44 pt) : `null` quand tout répond. Un appareil : « Garage ne
 *  répond plus » ; plusieurs : « 2 appareils ne répondent plus ». Les ponts n'entrent pas dans le compte
 *  (comme `statusSummary`). `ids` : les appareils concernés, par nom, le premier ouvre sa fiche.
 *  Texte propre à l'app web (lexique : « ne répond plus »), à ne pas confondre avec `unreachablePhrase`,
 *  jumelle de `protocol::status`. */
export function alertLine(devices, plan = null) {
  const bridges = bridgeIds(devices);
  const byName = (a, b) => a.info.name.localeCompare(b.info.name, "fr");
  const shown = [...devices.values()].filter((d) => !bridges.has(d.id));
  const down = shown.filter(isUnreachable).sort(byName);
  if (!down.length) return null;
  let text = `${down.length} appareils ne répondent plus`;
  if (down.length === 1) {
    // Un nom qui existe plusieurs fois dans la maison (« Volet ») est précédé de sa pièce : « <pièce> · Volet ne répond plus ».
    const key = (d) => d.info.name.trim().toLowerCase();
    const room = shown.filter((d) => key(d) === key(down[0])).length > 1 ? roomOf(plan, down[0].id)?.room.name : null;
    text = `${room ? `${room} · ` : ""}${down[0].info.name} ne répond plus`;
  }
  return { count: down.length, ids: down.map((d) => d.id), text };
}

/** « 18:42 », l'heure locale d'un instant en millisecondes. */
export function clockText(ms) {
  const d = new Date(ms);
  return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
}

/** « depuis 18:02 » (aujourd'hui), « depuis hier 18:02 », « depuis le 3 nov. 22:40 » : `at` en secondes. `null`
 *  quand le serveur ne sait pas (jamais répondu) : on ne dit rien plutôt qu'une heure fausse. */
export function sinceWhen(at, now = Date.now()) {
  if (!at) return null;
  const text = whenText(at, now);
  if (text.startsWith("aujourd'hui ")) return `depuis ${text.slice(12)}`;
  return text.startsWith("hier ") ? `depuis ${text}` : `depuis le ${text}`;
}

/** Depuis quand un appareil ne répond plus, d'après sa dernière communication. */
export const unreachableSince = (d, now = Date.now()) => sinceWhen(d.last_seen, now);

/**
 * « Vérifier maintenant » : où en est la vérification demandée. `check` : { phase, at } ou null ; `state` : l'état que
 * le serveur vient d'annoncer. « asked » : demandée ; « trying » : le serveur a dit oui, et le premier « unreachable » qui
 * suit est le résultat. Le serveur n'annonce jamais le début d'un essai pour un appareil déjà muet (hub/mod.rs,
 * `a_retry_does_not_hide_an_outage`) : « connecting » n'apprend rien. « slow » : pas de résultat à temps.
 */
export function nextCheck(check, state, now = Date.now()) {
  if (!check || check.phase === "failed") return check;
  if (check.phase === "back") return state === "unreachable" ? null : check; // de nouveau muet : « répond de nouveau » serait faux
  if (state === "online") return { phase: "back", at: now };
  if (state !== "unreachable" || check.phase === "asked") return check;
  return { phase: "failed", at: now };
}

/** Ce que la fiche dit de la vérification ; `null` tant qu'elle court (le bouton dit « Vérification… »). */
export function checkVerdict(check) {
  if (check?.phase === "failed") return `Vérifié à ${clockText(check.at)} : ne répond toujours pas.`;
  if (check?.phase === "back") return `Vérifié à ${clockText(check.at)} : répond de nouveau.`;
  if (check?.phase === "slow") return `À ${clockText(check.at)}, toujours pas de réponse. Le Mac continue d'essayer.`;
  return null;
}
export const checkRunning = (check) => check?.phase === "asked" || check?.phase === "trying";

// ---------------------------------------------------------------------------
// Maison (refonte mobile) : le modèle d'une tuile de pièce et d'une fiche d'appareil. Des fonctions
// pures (essayées par tiles.test.mjs) ; app.js n'a plus qu'à les dessiner.
// ---------------------------------------------------------------------------

const NBSP = " ";
/** « 21,8 °C » avec une espace insécable : la valeur ne passe jamais à la ligne au milieu. */
export const temperatureText = (c) => oneDecimal(c).replace(" ", NBSP);
const percentText = (n) => `${Math.round(n)}${NBSP}%`;

/** Le rôle d'un appareil sur la tuile : « door » et « thermo » (des capteurs, dans l'en-tête), « cover »,
 *  « light », « plug » (des rangées commandables), « info » (une rangée sans contrôle). */
export function kindOf(d) {
  const caps = d.info.caps;
  if (caps.contact) return "door";
  if (caps.temperature) return "thermo";
  if (caps.cover) return "cover";
  if (caps.on_off) return symbolOf(d) === "Light" ? "light" : "plug";
  return "info";
}

// Par type : lampes, prises, volets, puis le reste (archi.md § 5 et la planche « sans plan » ; la pièce sans capteur de
// Mob-Maison dessine le Frigo avant le Volet : écart connu, la règle écrite l'emporte).
const ROW_RANK = { light: 0, plug: 1, cover: 2, info: 3, thermo: 4, door: 5 };
const byNameThenId = (a, b) => a.info.name.toLowerCase().localeCompare(b.info.name.toLowerCase(), "fr") || (a.id < b.id ? -1 : 1);

/** La rangée d'un appareil commandable (ou sans contrôle) : ce qu'on dit, ce qui commande. `expect` : une
 *  commande qui vient de partir (retour visuel immédiat). */
function rowOf(d, expect, room = null) {
  const who = room ? `${d.info.name} (${room})` : d.info.name; // le nom que dit un lecteur d'écran : deux « Volet » dans deux pièces
  const kind = kindOf(d);
  const stale = isStale(d);
  const t = tileOf(d, expect);
  const row = { id: d.id, kind, name: d.info.name, icon: "rowGeneric", tone: "", value: "", valueWarn: false, valueTail: null, control: null, stale, pending: Boolean(expect) && !expect.done, label: "" };
  const on = expect?.on ?? isOn(d);
  switch (kind) {
    case "light": row.icon = "rowLight"; row.tone = on ? "lueur" : ""; break;
    case "plug": row.icon = "rowPlug"; row.tone = on ? "accent" : ""; break;
    case "cover": row.icon = "rowShutter"; break;
    case "thermo": row.icon = "rowThermo"; break;
    case "door": row.icon = stale ? "rowDoor" : isOpen(d) ? "rowDoorOpen" : symbolOf(d) === "Window" ? "rowWindow" : "rowDoor"; break;
    default: row.icon = symbolOf(d) === "Button" ? "rowButton" : "rowGeneric";
  }
  let state = "";
  if (stale) {
    row.tone = "warn";
    row.value = t.small?.text ?? NOT_RESPONDING;
    row.valueWarn = t.small?.kind === "err";
    state = row.valueWarn ? "ne répond plus" : "connexion en cours";
  } else if (kind === "light") {
    row.control = { type: "switch", on: on === true, tone: "lueur", label: `${who} : ${on ? "allumé" : "éteint"}` };
    state = on ? "allumé" : "éteint";
  } else if (kind === "plug") {
    row.value = on === true && metric(d, "power") ? watts(metric(d, "power").value) : "";
    row.control = { type: "switch", on: on === true, tone: "ok", label: `${who} : ${on ? "allumée" : "éteinte"}` };
    state = on ? "allumée" : "éteinte";
  } else if (kind === "cover") {
    row.value = t.value ?? "";
    const open = t.action === "cover-close";
    const stop = t.action === "cover-stop";
    if (coverUnknown(d, expect)) {
      row.value = ""; // deux boutons prennent la place ; la fiche et le lecteur d'écran le disent
      row.control = {
        type: "cover", action: "cover-close", icon: "arrowDown", label: `Fermer ${who}`,
        also: { action: "cover-open", icon: "arrowUp", label: `Ouvrir ${who}` },
      };
    } else row.control = stop
      ? { type: "cover", action: "cover-stop", icon: "stopSquare", label: `Arrêter ${who}` }
      : { type: "cover", action: t.action, icon: open ? "arrowDown" : "arrowUp", label: `${open ? "Fermer" : "Ouvrir"} ${who}` };
    state = (row.value || t.value || "").replace(NBSP, " ").toLowerCase();
  } else if (kind === "thermo") {
    // « Sans pièce » : le thermomètre est une rangée (« 21,8 °C · 46 % », ou « 19,3 °C · Pile faible » en warn).
    const tt = temperature(d);
    const h = metric(d, "humidity");
    row.value = tt == null ? NO_VALUE : temperatureText(tt);
    if (batteryLow(d)) row.valueTail = { text: "Pile faible", warn: true };
    else if (h) row.valueTail = { text: percentText(h.value), warn: false };
    state = [row.value, row.valueTail?.text].filter(Boolean).join(", ").replaceAll(NBSP, " ");
  } else if (kind === "door") {
    const open = isOpen(d);
    row.value = open == null ? "" : openLabel(open);
    row.valueWarn = open === true;
    if (batteryLow(d)) row.valueTail = { text: "Pile faible", warn: true };
    state = row.value.toLowerCase();
  } else {
    row.value = t.value ?? "";
    state = row.value;
  }
  row.label = `${who}${state ? `, ${state}` : ""} : ouvrir la fiche`;
  return row;
}

/** Les lectures de capteur de l'en-tête, dans l'ordre : alertes (pile faible, ne répond plus), portes,
 *  humidité (ou, s'il y a plusieurs thermomètres, un relevé nommé par thermomètre). `who` : le nom du capteur,
 *  donné seulement s'il lève un doute ; c'est lui qui se coupe (…) si la place manque, jamais `text`. */
function pillsOf(sensors, { named }) {
  const alerts = [];
  const doors = [];
  const reads = [];
  const doorCount = sensors.filter((d) => kindOf(d) === "door").length;
  const thermoCount = sensors.filter((d) => kindOf(d) === "thermo" && !isStale(d)).length;
  for (const d of sensors) {
    const door = kindOf(d) === "door";
    const icon = door ? (symbolOf(d) === "Window" ? "rowWindow" : "rowDoor") : "rowThermo";
    if (isStale(d)) {
      const text = d.status?.state === "connecting" ? "Connexion…" : NOT_RESPONDING;
      alerts.push({ id: d.id, kind: "stale", icon, who: sensors.length > 1 ? d.info.name : "", text, warn: true, label: `${d.info.name} : ${text.toLowerCase().replace("…", "")}` });
      continue;
    }
    if (batteryLow(d)) alerts.push({ id: d.id, kind: "battery", icon: "rowBattery", text: "Pile faible", warn: true, label: `${d.info.name}, pile faible` });
    if (door) {
      const open = isOpen(d);
      if (open == null) continue;
      const word = openLabel(open);
      doors.push({
        id: d.id, kind: "door", icon: open ? "rowDoorOpen" : icon, who: doorCount > 1 ? d.info.name : "", text: word, warn: open,
        label: `${d.info.name}, ${word.toLowerCase()}`,
      });
      continue;
    }
    const t = temperature(d);
    const h = metric(d, "humidity");
    if (named || thermoCount > 1) {
      const bits = [t == null ? null : temperatureText(t), h ? percentText(h.value) : null].filter(Boolean);
      if (bits.length) reads.push({ id: d.id, kind: "thermo", icon: "rowThermo", who: d.info.name, text: bits.join(" · "), warn: false, label: `${d.info.name}, ${bits.join(", ").replace(NBSP, " ")}` });
    } else if (h && !batteryLow(d)) {
      // Pile faible : le mot remplace l'humidité dans l'en-tête (elle reste dans la fiche), comme sur la maquette.
      reads.push({ id: d.id, kind: "humidity", icon: "rowHumidity", text: percentText(h.value), warn: false, label: `${d.info.name}, humidité ${Math.round(h.value)} pour cent` });
    }
  }
  return [...alerts, ...doors, ...reads];
}

/**
 * Le modèle d'une tuile de pièce. `ids` : ses appareils (hors ponts) ; `average` : la température moyenne de
 * la pièce (`roomAverages`) ou null ; `named` : « Sans pièce » (pas de moyenne : un relevé nommé par
 * thermomètre) ; `expectOf(id)` : la commande en cours d'un appareil.
 */
export function roomModel(ids, devices, { average = null, named = false, expectOf = () => null, room = null } = {}) {
  const list = ids.map((id) => devices.get(id)).filter(Boolean);
  const isSensor = (d) => ["door", "thermo"].includes(kindOf(d));
  // « Sans pièce » (named) : pas de bande de lectures, les capteurs sont des rangées comme les autres appareils.
  const sensors = named ? [] : list.filter(isSensor).sort(byNameThenId);
  const rows = list
    .filter((d) => named || !isSensor(d))
    .sort((a, b) => ROW_RANK[kindOf(a)] - ROW_RANK[kindOf(b)] || byNameThenId(a, b))
    .map((d) => rowOf(d, expectOf(d.id), room));
  return {
    pills: pillsOf(sensors, { named }),
    temp: average == null ? null : { text: temperatureText(average), tone: tempClass(average), value: average },
    rows,
    lit: rows.some((r) => r.kind === "light" && r.control?.on),
    alert: list.some(isUnreachable),
  };
}

/** Le modèle de la tuile « Ponts » : une rangée par pont, « 3 appareils » en valeur, sans contrôle. */
export function bridgeRows(ids, devices) {
  return ids.map((id) => devices.get(id)).filter(Boolean).map((d) => {
    const n = [...devices.values()].filter((o) => o.info.bridge?.node_id === d.id).length;
    const stale = isStale(d);
    const value = stale ? (d.status?.state === "connecting" ? "Connexion…" : NOT_RESPONDING) : `${n} appareil${n > 1 ? "s" : ""}`;
    return { id: d.id, kind: "bridge", name: d.info.name, icon: "rowBridge", tone: stale ? "warn" : "", value, valueWarn: stale && d.status?.state !== "connecting", valueTail: null, control: null, stale, pending: false, label: `${d.info.name}, ${value.replace(NBSP, " ")} : ouvrir la fiche` };
  }).sort((a, b) => a.name.toLowerCase().localeCompare(b.name.toLowerCase(), "fr"));
}

/** Une prise ne se coupe pas d'un geste : elle alimente parfois un frigo. Le texte du dialogue de confirmation
 *  (décision n° 2 : le serveur ne marque aucune prise « sensible » pour l'app web, donc toute prise). */
export function cutConfirmation(name) {
  return { title: `Couper ${name} ?`, text: "Ce qui est branché dessus s'arrêtera.", action: "Couper" };
}

/** Faut-il confirmer avant ce geste ? Couper une prise : oui ; allumer, une lampe, un volet : non. */
export const needsCutConfirmation = (d, wantOn) => kindOf(d) === "plug" && wantOn === false;

const CAUSES = {
  thermo: "Le thermomètre n'envoie plus rien : sa pile est peut-être vide ou il est trop loin du Mac.",
  door: "Le capteur n'envoie plus rien : sa pile est peut-être vide ou il est trop loin du Mac.",
  cover: "Le volet n'envoie plus rien : il est peut-être éteint ou trop loin du Mac.",
  light: "La lampe n'envoie plus rien : elle est peut-être éteinte au courant ou trop loin du Mac.",
  plug: "La prise n'envoie plus rien : elle est peut-être débranchée ou trop loin du Mac.",
  bridge: "Le pont n'envoie plus rien : il est peut-être éteint ou son réseau ne répond plus.",
  info: "L'appareil n'envoie plus rien : il est peut-être éteint ou trop loin du Mac.",
};
/** Un appareil d'extension (volet Somfy) : c'est son service qui se tait, et cela se règle sur le Mac. */
export const SERVICE_CAUSE = "Le service de cet appareil ne répond plus : voyez Extensions dans Ostal Server, sur le Mac.";
/** Panne d'ensemble (au moins 3 appareils dont 80 % ne répondent plus) : la cause est le Mac, pas l'appareil.
 *  Phrase propre à l'app web (sans « IPv6 » ni « injoignable »), à ne pas confondre avec la jumelle de
 *  `protocol::status` (`droppedTogetherPhrase`). */
export const NETWORK_CAUSE = "Le Mac n'est sans doute plus sur le réseau de la maison : vérifiez son Wi-Fi.";

/** « Ouvert en partie », « Ouverture en cours »… : ce que dit un volet sous sa valeur. */
function coverNote(d) {
  if (d.cover_motion === "opening") return "Ouverture en cours";
  if (d.cover_motion === "closing") return "Fermeture en cours";
  const p = position(d);
  return !isAssumedCover(d) && p != null && p > 0 && p < 100 ? "Ouvert en partie" : null;
}

/**
 * Le modèle d'une fiche d'appareil. `ctx` : { room, expect, bridge (nom du pont), whole (panne d'ensemble) }.
 * `head` : la grande valeur (34/700) ; `switch` : l'interrupteur à droite ; `pill` : « Pile faible » ;
 * `check` (de `nextCheck`) : la vérification demandée ; `verdict` : son résultat ; `button` : l'action d'un appareil muet ; `buttons` : les boutons d'un volet ; `card` : la rangée à
 * interrupteur d'une prise ; `chart` : la courbe 24 h d'un thermomètre ; `link` : « Voir toutes les températures ».
 */
export function sheetModel(d, { room = null, expect = null, bridge = null, whole = false, check = null, now = Date.now() } = {}) {
  const kind = kindOf(d);
  const stale = isStale(d);
  const t = tileOf(d, expect);
  const on = expect?.on ?? isOn(d);
  const m = {
    id: d.id, name: d.info.name, kind, stale,
    head: { text: "", warn: false, lit: false, icon: null },
    sub: "", cause: null, switch: null, pill: null, buttons: null, card: null, chart: false, link: false, note: null, button: null,
    bridge, tech: techRows(d, room), verdict: checkVerdict(check),
  };
  const sub = (...parts) => parts.filter(Boolean).join(" · ");
  if (stale) {
    const connecting = d.status?.state === "connecting";
    m.head = { text: connecting ? "Connexion…" : NOT_RESPONDING, warn: !connecting, lit: false, icon: connecting ? null : "alert" };
    m.sub = sub(room, connecting ? null : unreachableSince(d, now));
    if (!connecting) {
      const service = isExtensionDevice(d);
      m.cause = whole ? NETWORK_CAUSE : service ? SERVICE_CAUSE : (CAUSES[kind] ?? CAUSES.info);
      // Le Mac ne joint pas lui-même un appareil d'extension : le serveur refuserait la vérification.
      if (!service) m.button = checkRunning(check) ? { label: "Vérification…", busy: true } : { label: "Vérifier maintenant", busy: false };
    }
    return m;
  }
  switch (kind) {
    case "light":
      m.head = { text: on ? "Allumé" : "Éteint", warn: false, lit: on === true, icon: null };
      m.switch = { on: on === true, tone: "lueur", label: `${d.info.name} : ${on ? "allumé" : "éteint"}` };
      m.sub = sub(room, metric(d, "power") ? watts(metric(d, "power").value).replace(" ", NBSP) : null);
      break;
    case "plug": {
      const p = metric(d, "power");
      m.head = { text: p ? watts(p.value).replace(" ", NBSP) : on ? "Allumée" : "Éteinte", warn: false, lit: false, icon: null };
      m.sub = sub(room, "Prise");
      m.card = { label: on ? "Allumée" : "Éteinte", on: on === true, tone: "ok", ariaLabel: `${d.info.name} : ${on ? "allumée" : "éteinte"}` };
      break;
    }
    case "cover":
      m.head = { text: (t.value ?? "").replace(" ", NBSP), warn: false, lit: false, icon: null };
      m.sub = sub(room, coverNote(d));
      m.buttons = [
        { action: "cover-open", label: "Ouvrir", icon: "chevUp" },
        ...(isAssumedCover(d) ? [] : [{ action: "cover-stop", label: "Arrêter", icon: "stopSquare" }]),
        { action: "cover-close", label: "Fermer", icon: "chevDown" },
      ];
      if (isAssumedCover(d)) m.note = `Position ${ASSUMED_NOTE}.`;
      break;
    case "thermo": {
      const tt = temperature(d);
      const h = metric(d, "humidity");
      m.head = { text: tt == null ? NO_VALUE : temperatureText(tt), warn: false, lit: false, icon: null };
      if (t.lowBattery) m.pill = { text: "Pile faible" };
      m.sub = sub(room, h ? `Humidité ${percentText(h.value)}` : null);
      m.chart = true;
      m.link = true;
      break;
    }
    case "door": {
      const open = isOpen(d);
      m.head = { text: open == null ? NO_VALUE : openLabel(open), warn: open === true, lit: false, icon: null };
      if (t.lowBattery) m.pill = { text: "Pile faible" };
      m.sub = sub(room);
      break;
    }
    default:
      m.head = { text: t.value ?? "", warn: t.valueWarn, lit: false, icon: null };
      m.sub = sub(room, t.small?.text);
  }
  return m;
}

function techRows(d, room) {
  const state = d.status?.state === "online" ? "Répond" : d.status?.state === "connecting" ? "Connexion…" : NOT_RESPONDING;
  const rows = [
    ["Pièce", room],
    ["Type", (d.info.device_types ?? []).join(", ") || null],
    ["Fabricant", d.info.vendor], ["Produit", d.info.product],
    ["Nœud", d.id],
    ["État", state],
    ["Dernière communication", d.last_seen ? new Date(d.last_seen * 1000).toLocaleString("fr-FR") : null],
    ["Pile", d.latest.battery ? `${Math.round(d.latest.battery.value)} %${batteryLow(d) ? " (faible)" : ""}` : batteryLow(d) ? "faible" : null],
    ["Puissance", d.latest.power ? watts(d.latest.power.value) : null],
    ["Position", position(d) != null ? `${Math.round(position(d))} %` : null],
  ];
  return rows.filter(([, v]) => v != null && v !== "");
}

/**
 * La courbe 24 h d'une fiche de thermomètre, en coordonnées d'un cadre `w` × `h` : les points (x, y) de la
 * ligne, le dernier point, et les deux repères (max en haut, min en bas). `points` : [{ at, value }] ; `from`
 * et `to` : les bornes de temps en secondes. Rien à tracer sous deux points.
 */
export function sparkline(points, from, to, { w = 393, h = 140, top = 34, bottom = 96, margin = 16 } = {}) {
  const pts = (points ?? []).filter((p) => Number.isFinite(p.value) && p.at >= from && p.at <= to).sort((a, b) => a.at - b.at);
  if (pts.length < 2) return null;
  const lo = Math.min(...pts.map((p) => p.value));
  const hi = Math.max(...pts.map((p) => p.value));
  const span = Math.max(1, to - from);
  const xy = pts.map((p) => ({
    x: Math.round((margin + ((p.at - from) / span) * (w - 2 * margin)) * 10) / 10,
    y: Math.round((hi === lo ? (top + bottom) / 2 : bottom - ((p.value - lo) / (hi - lo)) * (bottom - top)) * 10) / 10,
  }));
  return { w, h, top, bottom, margin, lo, hi, last: xy[xy.length - 1], d: xy.map((q, i) => `${i ? "L" : "M"}${q.x} ${q.y}`).join(" "), now: pts[pts.length - 1].value };
}

/** Une panne d'ensemble : au moins 3 appareils (hors ponts) dont 80 % ne répondent plus au même moment
 *  (le seuil de `droppedTogether`) ; la fiche d'un appareil muet accuse alors le Mac, pas l'appareil. */
export function wholeOutage(devices) {
  const bridges = bridgeIds(devices);
  const shown = [...devices.values()].filter((d) => !bridges.has(d.id));
  return droppedTogether(shown.filter(isUnreachable).length, shown.length);
}

// ---------------------------------------------------------------------------
// L'ordre des pièces (mode Modifier de Maison, archi.md § 5 bis) : enregistré SUR L'APPAREIL
// (`localStorage`, clé `ostal.rooms`, un tableau d'identifiants `étage/pièce` : ceux de `groups`).
// Des fonctions pures, essayées par tiles.test.mjs ; app.js n'a qu'à les brancher.
// ---------------------------------------------------------------------------

export const ROOMS_KEY = "ostal.rooms";

/** Applique un ordre enregistré à la liste du plan. `planKeys` : les identifiants dans l'ordre du plan ;
 *  `saved` : le tableau enregistré (ou n'importe quoi : on l'ignore s'il n'est pas un tableau). Un identifiant
 *  disparu est ignoré, un doublon aussi ; une pièce absente de l'ordre enregistré (nouvelle) se place à la fin,
 *  dans l'ordre du plan. Sans rien d'enregistré, l'ordre du plan. */
export function applyRoomOrder(planKeys, saved) {
  if (!Array.isArray(saved) || saved.length === 0) return [...planKeys];
  const known = new Set(planKeys);
  const out = [];
  for (const key of saved) {
    if (typeof key === "string" && known.has(key) && !out.includes(key)) out.push(key);
  }
  for (const key of planKeys) if (!out.includes(key)) out.push(key);
  return out;
}

/** Les groupes de `groups(...)` dans l'ordre enregistré : « Sans pièce » (clé `loose`) reste à la fin. */
export function orderGroups(list, saved) {
  const rooms = list.filter((g) => g.key !== "loose");
  const byKey = new Map(rooms.map((g) => [g.key, g]));
  const ordered = applyRoomOrder(rooms.map((g) => g.key), saved).map((k) => byKey.get(k));
  return [...ordered, ...list.filter((g) => g.key === "loose")];
}

/** Une copie de `list` où l'élément en `from` est passé en `to` (les autres glissent d'un cran). Hors bornes :
 *  la position est ramenée dans la liste ; rien ne bouge si `from` n'existe pas. */
export function moveItem(list, from, to) {
  if (!Number.isInteger(from) || from < 0 || from >= list.length) return [...list];
  const target = Math.max(0, Math.min(list.length - 1, Number.isInteger(to) ? to : from));
  const out = [...list];
  const [item] = out.splice(from, 1);
  out.splice(target, 0, item);
  return out;
}

/** L'ordre courant diffère-t-il de celui du plan ? (Alors « Rétablir l'ordre du plan » apparaît.) */
export const differsFromPlan = (order, planKeys) =>
  order.length !== planKeys.length || order.some((key, i) => key !== planKeys[i]);

/** « Pièce A, position 2 sur 4 » : l'annonce après un déplacement. */
export const positionText = (name, index, count) => `${name}, position ${index + 1} sur ${count}`;

/** Lit l'ordre enregistré ; `storage` refusé, absent ou contenu illisible : `null` (l'ordre du plan). */
export function loadRoomOrder(storage) {
  try {
    const parsed = JSON.parse(storage?.getItem(ROOMS_KEY) ?? "null");
    return Array.isArray(parsed) ? parsed.filter((k) => typeof k === "string") : null;
  } catch {
    return null;
  }
}

/** Enregistre l'ordre (`order` null : « Rétablir », la clé disparaît). Rend `false` si le stockage refuse :
 *  l'appelant garde l'ordre en mémoire, sans erreur. */
export function saveRoomOrder(storage, order) {
  try {
    if (order == null) storage.removeItem(ROOMS_KEY);
    else storage.setItem(ROOMS_KEY, JSON.stringify(order));
    return true;
  } catch {
    return false;
  }
}
