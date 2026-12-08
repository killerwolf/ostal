// Essai à la main (non embarqué dans le serveur) : node crates/server/web/energie.test.mjs
import assert from "node:assert/strict";
import { dateKey, dayBars, dayCurve, electricity, fromKey, gas, gasStateNote, gazparStatusText, kwhText, linkyStatusText, m3Text, monthBars, sectionTitle, shortDay, stateNote, tileModel, tileRows, total, volumeTotal } from "./energie.js";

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

// ---- Le gaz ----
{
  const gdaily = [["2026-12-03", 67], ["2026-12-05", 89], ["2026-12-06", 78.5]];
  const gvol = [["2026-12-03", 6], ["2026-12-05", 8], ["2026-12-06", 7]];
  const withGas = (over = {}, elec = {}) => ({
    ...energy(elec),
    gas: { enabled: true, state: "ok", yesterday: { date: "2026-12-06", kwh: 78.5, m3: 7 }, latest: { date: "2026-12-06", kwh: 78.5, m3: 7 }, daily: gdaily, volume: gvol, last_ok: 1, backfilling: false, ...over },
  });
  assert.equal(m3Text(7), "7 m³");
  assert.equal(m3Text(6.5), "6,5 m³");
  assert.equal(shortDay("2026-12-05"), "5 déc.");
  // Un serveur sans gaz : rien ne change pour l'électricité.
  assert.equal(gas(energy()), null);
  assert.equal(sectionTitle(energy()), "Électricité");
  assert.deepEqual(tileRows(energy()), [{ fluid: "electricity", ...tileModel(energy()) }]);
  assert.deepEqual(tileRows({}), []);
  assert.equal(sectionTitle({}), null);
  // Les deux : « Énergie », chaque valeur dit son fluide.
  const both = tileRows(withGas());
  assert.equal(sectionTitle(withGas()), "Énergie");
  assert.equal(both.length, 2);
  assert.equal(both[0].value, "14,0 kWh (électricité)");
  assert.deepEqual(both[1], { fluid: "gas", label: "Hier", value: "78,5 kWh (gaz)", aria: "Gaz hier : 78,5 kWh. Voir la consommation" });
  // Le gaz sans la veille (GRDF a 1 à 2 jours de retard) : le dernier jour relevé.
  const late = tileRows(withGas({ yesterday: null, latest: { date: "2026-12-05", kwh: 89, m3: 8 } }));
  assert.equal(late[1].label, "5 déc.");
  assert.equal(late[1].value, "89,0 kWh (gaz)");
  // Le gaz seul.
  const gasOnly = withGas({}, { enabled: false });
  assert.equal(sectionTitle(gasOnly), "Gaz");
  assert.equal(tileRows(gasOnly).length, 1);
  assert.equal(gas(withGas({ enabled: false })), null);
  assert.equal(gas(withGas({ daily: [] })), null);
  // Les barres et les totaux réemploient ceux de l'électricité ; le volume se totalise à part.
  const bars = dayBars(gdaily, 30, "2026-12-07");
  assert.deepEqual(total(bars), { kwh: 234.5, count: 3 });
  assert.deepEqual(volumeTotal(gvol, bars), { m3: 21, count: 3 });
  assert.deepEqual(volumeTotal(gvol, monthBars(gdaily, 12, "2026-12-07")), { m3: 21, count: 3 });
  // Les phrases d'état.
  assert.equal(gasStateNote(withGas().gas), "");
  assert.match(gasStateNote(withGas({ state: "verification" }).gas), /CAPTCHA/);
  assert.match(gasStateNote(withGas({ state: "rejected", backfilling: true }).gas), /refusés.*historique/);
  assert.equal(gazparStatusText({ status: { state: "ok", yesterday: { date: "2026-12-06", kwh: 78.5, m3: 7 } } }), "Hier : 78,5 kWh (7 m³).");
  assert.equal(gazparStatusText({ status: { state: "ok", latest: { date: "2026-12-05", kwh: 89, m3: null } } }), "Dernier jour relevé, 5 déc. : 89,0 kWh.");
  assert.match(gazparStatusText({ status: { state: "pce" } }), /PCE/);
  assert.match(gazparStatusText({ status: { state: "off" } }), /Inactive/);
  console.log("energie gaz ok");
}
