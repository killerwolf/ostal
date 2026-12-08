// Essai à la main (non embarqué dans le serveur) : node crates/server/web/affichage.test.mjs
// Maison : les réglages d'affichage gardés sur l'appareil (clé « ostal.vue ») et l'ancienne adresse du Plan.
import assert from "node:assert/strict";
import { VUE_KEY, defaultVue, isPlanHash, loadVue, normalizeVue, saveVue } from "./affichage.js";

const memoryStorage = (init = {}) => {
  const m = new Map(Object.entries(init));
  return { getItem: (k) => (m.has(k) ? m.get(k) : null), setItem: (k, v) => m.set(k, String(v)), removeItem: (k) => m.delete(k), m };
};
const refusing = { getItem() { throw new Error("refusé"); }, setItem() { throw new Error("refusé"); }, removeItem() { throw new Error("refusé"); } };

// ---- Les réglages : défaut, lecture, écriture ----
{
  assert.deepEqual(defaultVue(), { vue: "liste", grouper: false, tri: "plan", dernierEtage: null });
  assert.deepEqual(loadVue(memoryStorage()), defaultVue(), "rien d'enregistré : Liste, non groupé, ordre du plan");
  assert.deepEqual(loadVue(null), defaultVue(), "pas de stockage");
  assert.deepEqual(loadVue(refusing), defaultVue(), "stockage refusé");
  assert.deepEqual(loadVue(memoryStorage({ [VUE_KEY]: "{pas du json" })), defaultVue(), "contenu illisible");
  // Un appareil qui avait déjà un ordre personnel garde « Mon ordre » après la mise à jour.
  assert.equal(loadVue(memoryStorage({ "ostal.rooms": '["1/2","1/1"]' })).tri, "perso");
  // Ce qui est enregistré l'emporte ; une valeur inconnue reprend la valeur par défaut, champ par champ.
  const s = memoryStorage({ [VUE_KEY]: JSON.stringify({ vue: "plan", grouper: true, tri: "nom", dernierEtage: "2" }) });
  assert.deepEqual(loadVue(s), { vue: "plan", grouper: true, tri: "nom", dernierEtage: "2" });
  assert.deepEqual(normalizeVue({ vue: "tuiles", grouper: "oui", tri: "allumées", dernierEtage: 3 }), defaultVue());
  assert.deepEqual(normalizeVue([1, 2]), defaultVue());
  // Écrire puis relire.
  const w = memoryStorage();
  assert.equal(saveVue(w, { vue: "plan", grouper: false, tri: "perso", dernierEtage: "1", autre: 1 }), true);
  assert.deepEqual(JSON.parse(w.m.get(VUE_KEY)), { vue: "plan", grouper: false, tri: "perso", dernierEtage: "1" }, "seuls les quatre champs sont écrits");
  assert.equal(saveVue(refusing, defaultVue()), false, "stockage refusé : faux, sans erreur");
}

// ---- L'ancienne adresse de l'onglet Plan ----
{
  assert.equal(isPlanHash("#plan"), true);
  assert.equal(isPlanHash("#plan=2"), true);
  assert.equal(isPlanHash("#planning"), false);
  assert.equal(isPlanHash("#maison"), false);
  assert.equal(isPlanHash("#evenement=17-ab"), false);
  assert.equal(isPlanHash(""), false);
  assert.equal(isPlanHash(undefined), false);
}

console.log("affichage.test.mjs : tout passe");
