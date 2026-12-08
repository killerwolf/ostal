// Maison : la façon de montrer la maison, choisie sur l'appareil (décisions d'Hamdi du 8/12).
// Une seule clé `ostal.vue` dans le stockage local : { vue: "liste" | "plan", grouper, tri, dernierEtage }.
// La clé `ostal.rooms` (l'ordre personnel des pièces, tiles.js) ne change pas.
// Logique pure, sans DOM : essayée par affichage.test.mjs.
import { ROOMS_KEY } from "./tiles.js";

export const VUE_KEY = "ostal.vue";
export const VUES = ["liste", "plan"];
export const TRIS = ["plan", "perso", "nom"];

/** Les réglages par défaut. Un appareil qui a déjà un ordre personnel (`ostal.rooms`, d'avant cette clé) garde
 *  « Mon ordre » : sa liste ne change pas après la mise à jour. */
export function defaultVue(hasSavedOrder = false) {
  return { vue: "liste", grouper: false, tri: hasSavedOrder ? "perso" : "plan", dernierEtage: null };
}

/** Ramène un objet lu (ou n'importe quoi) à des réglages valides ; ce qui manque ou ne va pas prend sa valeur par défaut. */
export function normalizeVue(raw, hasSavedOrder = false) {
  const d = defaultVue(hasSavedOrder);
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return d;
  return {
    vue: VUES.includes(raw.vue) ? raw.vue : d.vue,
    grouper: typeof raw.grouper === "boolean" ? raw.grouper : d.grouper,
    tri: TRIS.includes(raw.tri) ? raw.tri : d.tri,
    dernierEtage: typeof raw.dernierEtage === "string" && raw.dernierEtage !== "" ? raw.dernierEtage : null,
  };
}

/** Lit les réglages ; stockage refusé, absent ou illisible : les valeurs par défaut. */
export function loadVue(storage) {
  let hasSavedOrder = false;
  try { hasSavedOrder = storage?.getItem(ROOMS_KEY) != null; } catch { /* stockage refusé */ }
  try {
    return normalizeVue(JSON.parse(storage?.getItem(VUE_KEY) ?? "null"), hasSavedOrder);
  } catch {
    return defaultVue(hasSavedOrder);
  }
}

/** Enregistre les réglages ; rend `false` si le stockage refuse (l'app les garde en mémoire, sans erreur). */
export function saveVue(storage, vue) {
  try {
    storage.setItem(VUE_KEY, JSON.stringify(normalizeVue(vue)));
    return true;
  } catch {
    return false;
  }
}

/** Une ancienne adresse vers l'onglet Plan (`#plan`, signets, écran d'accueil) : elle ouvre Maison › Plan. */
export const isPlanHash = (hash) => /^#plan(?:$|[/?&=])/.test(String(hash ?? ""));

// ---------------------------------------------------------------------------
// Menu « Affichage » : grouper par étage et trier les pièces (logique pure, sans DOM ni appareil).
// Les entrées sont des données simples, pour que la même fixture (`fixtures/maison-groupes.json`) serve aussi à un
// test Rust de l'app de bureau :
//   floors : [{ id, name }] dans l'ordre du plan ;
//   rooms  : [{ key, title, floor }] les pièces montrées (celles qui ont un appareil), dans l'ordre du plan ;
//            `key` est « étage/pièce » (comme `ostal.rooms`), `floor` l'identifiant de son étage.
// ---------------------------------------------------------------------------
export const OTHERS_TITLE = "Autres";

/** « Rez-de-chaussée · 3 pièces », « Étage · 1 pièce » : le titre d'un groupe d'étage. */
export const floorTitle = (name, count) => `${name} · ${count} pièce${count > 1 ? "s" : ""}`;

/**
 * « Mon ordre » : l'ordre enregistré (`ostal.rooms`) appliqué aux pièces montrées. Un identifiant disparu, un doublon ou
 * une valeur qui n'est pas un texte sont ignorés ; une pièce nouvelle va **à la fin de son étage** (juste après la
 * dernière pièce de son étage dans l'ordre, sinon à la fin), les nouvelles d'un même étage dans l'ordre du plan.
 */
export function mergeOrder(rooms, saved) {
  const planKeys = rooms.map((r) => r.key);
  if (!Array.isArray(saved) || saved.length === 0) return planKeys;
  const floorOf = new Map(rooms.map((r) => [r.key, String(r.floor)]));
  const out = [];
  for (const key of saved) if (typeof key === "string" && floorOf.has(key) && !out.includes(key)) out.push(key);
  for (const key of planKeys) {
    if (out.includes(key)) continue;
    let last = -1;
    out.forEach((k, i) => { if (floorOf.get(k) === floorOf.get(key)) last = i; });
    if (last < 0) out.push(key);
    else out.splice(last + 1, 0, key);
  }
  return out;
}

const byName = (titles, plan) => (a, b) =>
  titles.get(a).localeCompare(titles.get(b), "fr", { sensitivity: "base", numeric: true }) || plan.indexOf(a) - plan.indexOf(b);

/** Les clés des pièces dans le tri choisi : « plan » (ordre du plan), « perso » (Mon ordre), « nom » (A → Z). « Nom »
 *  n'efface pas Mon ordre : `saved` n'est jamais modifié. */
export function sortRooms(rooms, tri, saved) {
  const plan = rooms.map((r) => r.key);
  if (tri === "perso") return mergeOrder(rooms, saved);
  if (tri === "nom") return [...plan].sort(byName(new Map(rooms.map((r) => [r.key, r.title])), plan));
  return plan;
}

/**
 * Ce que montre la Liste. Non groupé : une section sans titre avec toutes les pièces triées, puis « Sans pièce »
 * (clé `loose`) et « Ponts » (clé `bridges`). Groupé : une section par étage qui a des pièces, titrée
 * « Rez-de-chaussée · 3 pièces », le tri s'appliquant dans chaque étage, puis « Autres » avec Sans pièce et Ponts.
 * Un plan à un seul étage groupé garde son titre d'étage (le choix reste visible).
 * Rend { grouped, sections: [{ id, title, keys }] }.
 */
export function arrange({ floors = [], rooms = [], loose = false, bridges = false, grouper = false, tri = "plan", saved = null }) {
  const sorted = sortRooms(rooms, tri, saved);
  const tail = [...(loose ? ["loose"] : []), ...(bridges ? ["bridges"] : [])];
  if (!grouper) return { grouped: false, sections: [{ id: "all", title: null, keys: [...sorted, ...tail] }] };
  const floorOf = new Map(rooms.map((r) => [r.key, String(r.floor)]));
  const sections = [];
  for (const f of floors) {
    const keys = sorted.filter((k) => floorOf.get(k) === String(f.id));
    if (keys.length) sections.push({ id: String(f.id), title: floorTitle(f.name, keys.length), keys });
  }
  // Une pièce dont l'étage n'est pas dans la liste (ne devrait pas arriver) : avec les autres, plutôt que perdue.
  const placed = new Set(sections.flatMap((s) => s.keys));
  const stray = sorted.filter((k) => !placed.has(k));
  if (stray.length || tail.length) sections.push({ id: "autres", title: OTHERS_TITLE, keys: [...stray, ...tail] });
  return { grouped: true, sections };
}

/**
 * Glisser une pièce **dans son étage** (Mon ordre, mode groupé) : `from` et `to` sont des rangs dans la liste de cet
 * étage. Les pièces de l'étage se réordonnent dans les places qu'elles occupent déjà dans l'ordre complet ; celles des
 * autres étages gardent leur place absolue. Rend un nouvel ordre complet.
 */
export function moveInFloor(order, rooms, floorId, from, to) {
  const floorOf = new Map(rooms.map((r) => [r.key, String(r.floor)]));
  const slots = [];
  order.forEach((k, i) => { if (floorOf.get(k) === String(floorId)) slots.push(i); });
  if (!Number.isInteger(from) || from < 0 || from >= slots.length) return [...order];
  const keys = slots.map((i) => order[i]);
  const target = Math.max(0, Math.min(keys.length - 1, Number.isInteger(to) ? to : from));
  const [key] = keys.splice(from, 1);
  keys.splice(target, 0, key);
  const out = [...order];
  slots.forEach((slot, n) => { out[slot] = keys[n]; });
  return out;
}

/** L'ordre à enregistrer dans `ostal.rooms` : `null` (la clé disparaît) quand il est celui du plan. */
export function orderToSave(order, rooms) {
  const plan = rooms.map((r) => r.key);
  return order.length === plan.length && order.every((k, i) => k === plan[i]) ? null : [...order];
}

/** L'annonce après un déplacement : « Cuisine, position 2 sur 3, Rez-de-chaussée » (groupé), sans l'étage sinon. */
export const movedText = (name, index, count, floorName = null) =>
  `${name}, position ${index + 1} sur ${count}${floorName ? `, ${floorName}` : ""}`;
