// Essai à la main (non embarqué dans le serveur) : node crates/server/web/energie.test.mjs
import assert from "node:assert/strict";
import { dateKey, dayBars, dayCurve, electricity, fromKey, kwhText, linkyStatusText, monthBars, stateNote, tileModel, total } from "./energie.js";

const daily = [["2026-11-05", 9.5], ["2026-12-01", 10], ["2026-12-03", 12.25], ["2026-12-06", 14]];
const energy = (over = {}) => ({ electricity: { enabled: true, state: "ok", yesterday: { date: "2026-12-06", kwh: 14 }, daily, curve: [], last_ok: 1, backfilling: false, curve_unavailable: false, ...over } });

// Les mots et les nombres.
assert.equal(kwhText(12.34), "12,3 kWh");
assert.equal(kwhText(8), "8,0 kWh");
assert.equal(dateKey(fromKey("2026-03-29")), "2026-03-29", "un jour de changement d'heure reste le même jour");

// La tuile : seulement quand l'extension a quelque chose à montrer.
assert.equal(tileModel(null), null);
assert.equal(tileModel({}), null, "serveur plus ancien");
assert.equal(tileModel(energy({ enabled: false })), null);
assert.equal(tileModel(energy({ daily: [] })), null, "rien relevé encore");
assert.deepEqual(tileModel(energy()), { label: "Hier", value: "14,0 kWh", aria: "Électricité hier : 14,0 kWh. Voir la consommation" });
assert.equal(tileModel(energy({ yesterday: null })).value, "pas encore relevé");
assert.ok(electricity(energy()));

// Trente jours jusqu'à la veille : un trou reste un trou (null), jamais zéro.
{
  const bars = dayBars(daily, 30, "2026-12-07");
  assert.equal(bars.length, 30);
  assert.equal(bars[29].key, "2026-12-06");
  assert.equal(bars[29].value, 14);
  assert.equal(bars[0].key, "2026-11-07");
  assert.equal(bars.find((b) => b.key === "2026-12-02").value, null);
  assert.equal(bars[29].title, "dim. 6 déc.");
  assert.deepEqual(total(bars), { kwh: 36.3, count: 3 });
  // Le changement d'heure ne saute ni ne double aucun jour.
  const spring = dayBars([], 5, "2026-03-31").map((b) => b.key);
  assert.deepEqual(spring, ["2026-03-26", "2026-03-27", "2026-03-28", "2026-03-29", "2026-03-30"]);
}

// Douze mois : la somme des jours relevés, le nombre de jours, les mois sans relevé à null.
{
  const months = monthBars(daily, 12, "2026-12-07");
  assert.equal(months.length, 12);
  assert.equal(months[11].key, "2026-12");
  assert.equal(months[11].value, 36.3);
  assert.equal(months[11].days, 3);
  assert.equal(months[10].value, 9.5);
  assert.equal(months[0].key, "2026-01");
  assert.equal(months[0].value, null);
  assert.equal(months[11].label, "déc");
  assert.equal(monthBars(daily, 3, "2026-01-15")[0].key, "2025-11", "le passage d'année");
}

// La courbe d'un jour local : seulement ses demi-heures.
{
  const start = fromKey("2026-12-06");
  start.setHours(0, 0, 0, 0);
  const t0 = start.getTime() / 1000;
  const curve = [[t0 - 1800, 1], [t0, 0.2], [t0 + 1800, 0.5], [t0 + 86400, 3], [t0 + 3600, "x"]];
  assert.deepEqual(dayCurve(curve, "2026-12-06"), [{ at: t0, value: 0.2 }, { at: t0 + 1800, value: 0.5 }]);
}

// Les phrases d'état.
assert.equal(stateNote(energy().electricity), "");
assert.match(stateNote(energy({ state: "rejected" }).electricity), /renouveler/);
assert.match(stateNote(energy({ backfilling: true, curve_unavailable: true }).electricity), /historique.*Enedis/);
assert.equal(linkyStatusText({ status: { state: "ok", yesterday: { kwh: 12.34 } } }), "Hier : 12,3 kWh.");
assert.match(linkyStatusText({ status: { state: "unconfigured" } }), /Ostal Server/);
assert.match(linkyStatusText({ status: { state: "off" } }), /Inactive/);
console.log("energie ok");
