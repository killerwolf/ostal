// Essai à la main (non embarqué dans le serveur) : node crates/server/web/energie.test.mjs
import assert from "node:assert/strict";
import { awayByDay, celsiusText, comboDays, comboMonths, comboNote, comboReadout, comboSeries, dateKey, dayBars, dayCurve, electricity, fromKey, gas, gasStateNote, gazparStatusText, kwhText, linkyStatusText, m3Text, monthBars, outsideByDay, percentText, sectionTitle, shortDay, stateNote, tileModel, tileRows, total, volumeTotal } from "./energie.js";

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
  // Les deux : « Énergie », chaque rangée commence par son fluide.
  const both = tileRows(withGas());
  assert.equal(sectionTitle(withGas()), "Énergie");
  assert.equal(both.length, 2);
  assert.deepEqual([both[0].label, both[0].value], ["Électricité, hier", "14,0 kWh"]);
  assert.deepEqual(both[1], { fluid: "gas", label: "Gaz, hier", value: "78,5 kWh", aria: "Gaz hier : 78,5 kWh. Voir la consommation" });
  // Le gaz sans la veille (GRDF a 1 à 2 jours de retard) : le dernier jour relevé.
  const late = tileRows(withGas({ yesterday: null, latest: { date: "2026-12-05", kwh: 89, m3: 8 } }));
  assert.equal(late[1].label, "Gaz, 5 déc.");
  assert.equal(late[1].value, "89,0 kWh");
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

// Le graphique combiné : un jour inconnu reste null (jamais 0), les mois font sommes et moyennes des jours connus.
{
  const e2 = {
    electricity: { enabled: true, daily: [["2026-12-05", 10], ["2026-12-06", 6]] },
    gas: { enabled: true, daily: [["2026-12-06", 60], ["2026-11-20", 80]] },
    outside: { enabled: true, daily: [["2026-12-06", 4.2, 1.0, 8.0], ["2026-11-20", 2.0, -1.5, 5.0], ["2026-11-21", 4.0, 0.0, 7.5], ["bad", 1, 2]] },
  };
  const modes = { daily: [["2026-12-06", 0.5], ["2026-12-05", null], ["2026-11-20", 1], ["2026-11-21", 0]] };
  const days = comboDays(e2, modes, 30, "2026-12-07");
  assert.equal(days.length, 30);
  const last = days.at(-1);
  assert.deepEqual(last, { key: "2026-12-06", label: "6", title: "dim. 6 déc.", electricity: 6, gas: 60, away: 0.5, temp: { mean: 4.2, min: 1, max: 8 } });
  const before = days.at(-2);
  assert.equal(before.gas, null, "pas de gaz relevé : null");
  assert.equal(before.away, null, "mode inconnu : null, jamais 0");
  assert.equal(before.temp, null);
  // Sans Météo (éteinte) ni route du mode (serveur plus ancien) : rien, sans erreur.
  const bare = comboDays({ ...e2, outside: { enabled: false, daily: e2.outside.daily } }, null, 30, "2026-12-07");
  assert.ok(bare.every((d) => d.temp === null && d.away === null));
  assert.equal(outsideByDay({}).size, 0);
  assert.equal(awayByDay(undefined).size, 0);
  const months = comboMonths(e2, modes, 12, "2026-12-07");
  assert.equal(months.length, 12);
  const nov = months.find((m) => m.key === "2026-11");
  assert.deepEqual(nov, { key: "2026-11", label: "nov", title: "nov. 2026", electricity: null, gas: 80, away: 0.5, temp: { mean: 3, min: -1.5, max: 7.5 } });
  assert.equal(months.at(-1).electricity, 16);
  // Les séries présentes, la lecture et les mots.
  assert.deepEqual(comboSeries(days).map((s) => [s.key, s.present]), [["electricity", true], ["gas", true], ["away", true], ["temp", true]]);
  assert.deepEqual(comboSeries(bare).map((s) => s.present), [true, true, false, false]);
  const read = comboReadout(before, { electricity: true, gas: true, away: true, temp: false });
  assert.deepEqual(read.map((r) => r.value), ["10,0 kWh", "—", "—"]);
  assert.deepEqual(comboReadout(last, { electricity: false, gas: true, away: true, temp: true }).map((r) => `${r.name} ${r.value}`), ["Gaz 60,0 kWh", "Maison vide 50 %", "Dehors 4,2 °C"]);
  assert.deepEqual(comboReadout(null, {}), []);
  assert.equal(percentText(0.417), "42 %");
  assert.equal(celsiusText(-1.25).replace(/−/, "-"), "-1,3 °C");
  assert.match(comboNote(days, modes, false), /Absent ou Vacances.*6 mois.*tirets/);
  assert.match(comboNote(bare, { daily: [] }, false), /Aucun changement de mode/);
  assert.equal(comboNote(bare, null, true), "");
  console.log("energie combiné ok");
}
