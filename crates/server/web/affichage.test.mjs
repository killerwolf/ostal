// Essai à la main (non embarqué dans le serveur) : node crates/server/web/affichage.test.mjs
// Maison : les réglages d'affichage gardés sur l'appareil (clé « ostal.vue ») et l'ancienne adresse du Plan.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { VUE_KEY, arrange, defaultVue, floorTitle, isPlanHash, loadVue, mergeOrder, moveInFloor, movedText, normalizeVue, orderToSave, saveVue } from "./affichage.js";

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

// ---- Le menu Affichage : la fixture partagée avec le test Rust de l'app de bureau ----
const fx = JSON.parse(readFileSync(new URL("./fixtures/maison-groupes.json", import.meta.url), "utf8"));
{
  for (const c of fx.arrange) {
    const saved = c.saved == null ? null : JSON.parse(JSON.stringify(c.saved));
    const got = arrange({ floors: c.floors ?? fx.floors, rooms: c.rooms ?? fx.rooms, loose: c.loose, bridges: c.bridges, grouper: c.grouper, tri: c.tri, saved });
    assert.equal(got.grouped, c.grouper, c.name);
    assert.deepEqual(got.sections.map((s) => ({ title: s.title, keys: s.keys })), c.sections, c.name);
    assert.deepEqual(saved, c.saved, `${c.name} : l'ordre enregistré n'est jamais modifié`);
  }
  for (const m of fx.moves) assert.deepEqual(moveInFloor(m.order, fx.rooms, m.floor, m.from, m.to), m.expect, m.name);
  for (const v of fx.save) assert.deepEqual(orderToSave(v.order, fx.rooms), v.expect, v.name);
  for (const a of fx.announce) assert.equal(movedText(a.room, a.index, a.count, a.floor), a.expect, a.name);
  assert.ok(fx.arrange.length >= 10 && fx.moves.length >= 3, "la fixture couvre les cas annoncés");
}

// ---- Quelques propriétés de plus, hors fixture ----
{
  assert.equal(floorTitle("Étage", 1), "Étage · 1 pièce");
  assert.equal(floorTitle("Étage", 2), "Étage · 2 pièces");
  // Mon ordre puis un déplacement dans un étage, puis relecture : le même ordre revient (aller-retour par ostal.rooms).
  const order = mergeOrder(fx.rooms, ["2/6", "1/3"]);
  const moved = moveInFloor(order, fx.rooms, "2", 0, 2);
  assert.deepEqual(mergeOrder(fx.rooms, moved), moved);
  // Les places des pièces des autres étages sont les mêmes avant et après.
  order.forEach((k, i) => { if (k.startsWith("1/")) assert.equal(moved[i], k); });
  // Rien enregistré : mergeOrder rend l'ordre du plan, et l'enregistrer efface la clé.
  assert.equal(orderToSave(mergeOrder(fx.rooms, null), fx.rooms), null);
}

console.log("affichage.test.mjs : tout passe");
