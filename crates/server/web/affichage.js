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
