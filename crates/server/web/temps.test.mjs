// Essai à la main (non embarqué dans le serveur) : node crates/server/web/temps.test.mjs
// La page Températures : noms des courbes, ligne des extrêmes, phrases pour un lecteur d'écran.
import assert from "node:assert/strict";
import { OUTSIDE_ID, WINDOWS, chartLabel, degrees, outsideCurve, rowLabel, seriesName, subLine } from "./temps.js";

const NBSP = " ";

// Une pièce = une ligne ; plusieurs thermomètres dans une pièce : « Pièce · Nom ».
{
  const perRoom = new Map([["Salon", 1], ["Chambre", 2]]);
  assert.equal(seriesName({ room: "Salon", label: "Thermomètre" }, perRoom), "Salon");
  assert.equal(seriesName({ room: "Chambre", label: "Bureau" }, perRoom), "Chambre · Bureau");
  assert.equal(seriesName({ room: null, label: "Sonde du garage" }, perRoom), "Sonde du garage");
}

// La durée : 1 h, 24 h, 7 j (et non « 1 semaine »).
assert.deepEqual(WINDOWS.map((w) => w.label), ["1 h", "24 h", "7 j"]);
assert.deepEqual(WINDOWS.map((w) => w.key), ["1h", "24h", "7d"], "les clés mémorisées ne changent pas");

// La valeur : une espace insécable avant l'unité, virgule décimale.
assert.equal(degrees(21.8), `21,8${NBSP}°C`);

// Ligne 2 : « min 18,2 °C · max 23,1 °C · 46 % » ; les morceaux connus seulement.
{
  assert.equal(subLine({ range: { lo: 18.2, hi: 23.1 }, humidity: 46 }), `min 18,2${NBSP}°C · max 23,1${NBSP}°C · 46${NBSP}%`);
  assert.equal(subLine({ range: { lo: 16.1, hi: 20.4 }, humidity: null }), `min 16,1${NBSP}°C · max 20,4${NBSP}°C`);
  assert.equal(subLine({ range: null, humidity: 52 }), `52${NBSP}%`);
  assert.equal(subLine({ range: null, humidity: null }), "");
}

// Lecteur d'écran : « Courbe … », la valeur, les extrêmes, l'humidité ; l'état est dit par la case elle-même.
{
  const shown = rowLabel({ name: "Salon", stale: false, current: 21.8, range: { lo: 18.2, hi: 23.1 }, humidity: 46 });
  assert.equal(shown, "Courbe Salon, 21,8 degrés, minimum 18,2, maximum 23,1, humidité 46 pour cent");
  assert.doesNotMatch(shown, /toucher|masquée|affichée/, "pas d'état dans le libellé : la case le dit");
  const stale = rowLabel({ name: "Chambre", stale: true, current: 19.3, range: null, humidity: null });
  assert.match(stale, /^Courbe Chambre, ne répond plus$/, "jamais « injoignable »");
  assert.equal(rowLabel({ name: "À l'extérieur", current: 8.4, range: { lo: 3.1, hi: 9.6 } }), "Courbe À l'extérieur, 8,4 degrés, minimum 3,1, maximum 9,6");
}

// Le graphique, pour un lecteur d'écran.
assert.equal(
  chartLabel("24h", [{ name: "Salon", range: { lo: 18.2, hi: 23.1 } }, { name: "Chambre", range: null }]),
  "Températures sur 24 heures. Salon : de 18,2 à 23,1 °C.",
);
assert.equal(
  chartLabel("24h", [{ name: "À l'extérieur", range: { lo: 3.1, hi: 9.6 } }, { name: "Salon", range: { lo: 18.2, hi: 23.1 } }]),
  "Températures sur 24 heures. À l'extérieur : de 3,1 à 9,6 °C. Salon : de 18,2 à 23,1 °C.",
);
assert.equal(
  chartLabel("24h", [{ name: "Salon", range: { lo: 18.2, hi: 23.1 } }], ["À l'extérieur"]),
  "Températures sur 24 heures. Salon : de 18,2 à 23,1 °C. La courbe À l'extérieur est masquée.",
);
assert.equal(OUTSIDE_ID, "outside", "l'identifiant réservé de la courbe extérieure dans `hidden`");

// La courbe extérieure : relevés horaires de la période, prolongés par le relevé courant ; min/max de la période.
{
  const now = 1_000_000;
  const hour = (k, c) => [now - k * 3600, c];
  const weather = { enabled: true, hourly: [hour(30, 1), hour(23, 5), hour(12, 3.1), hour(6, 9.6), hour(1, 8), hour(0, 8.4)] };
  // 24 h : le relevé de 30 h n'entre pas dans les extrêmes, mais ancre la courbe à gauche.
  const day = outsideCurve(weather, now - 86400, now, 8.4);
  assert.equal(day.segments.length, 1);
  assert.deepEqual(day.range, { lo: 3.1, hi: 9.6 });
  assert.equal(day.segments[0].at(-1).at, now);
  assert.ok(day.segments[0].every((p, i, a) => i === 0 || p.at >= a[i - 1].at), "dans l'ordre du temps");
  // 1 h : deux relevés plats (celui d'avant la période, puis le relevé courant) : un segment, pas de trou.
  const hourly = outsideCurve(weather, now - 3600, now, 8.4);
  assert.equal(hourly.segments.length, 1);
  assert.ok(hourly.segments[0].length >= 2);
  assert.deepEqual([hourly.range.lo, hourly.range.hi], [8, 8.4]);
  // Sans série (serveur plus ancien) ou Météo éteinte : ni courbe ni extrêmes.
  assert.deepEqual(outsideCurve({ enabled: true, reading: { temperature: 8.4 } }, now - 86400, now, 8.4), { segments: [], range: null });
  assert.deepEqual(outsideCurve({ enabled: false, hourly: weather.hourly }, now - 86400, now, 8.4), { segments: [], range: null });
  assert.deepEqual(outsideCurve(null, now - 86400, now, 8.4), { segments: [], range: null });
}
console.log("temps.test.mjs : ok");
