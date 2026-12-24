// Essai à la main (non embarqué dans le serveur) : node crates/server/web/extensions.test.mjs
// Les phrases de la météo extérieure et des extensions.
import assert from "node:assert/strict";
import {
  ON_THE_MAC, activeValue, bboxStatusText, errorText, readingParts, somfyLastError, outsideRow, outsideSeries, somfyStatusText, stateLabel, weatherCard, weatherStatusText,
} from "./extensions.js";

const at = Date.UTC(2026, 10, 27, 13, 30) / 1000;
const reading = { temperature: 7.4, humidity: 82, pressure: 1013.6, at };

// Les grandeurs, en français ; une grandeur absente est sautée.
{
  const parts = readingParts(reading);
  assert.equal(parts.length, 3);
  assert.match(parts[0], /^7,4\s°C$/);
  assert.match(parts[1], /^82\s%$/);
  assert.match(parts[2], /^1\s?014\shPa$/);
  assert.deepEqual(readingParts({ temperature: null, humidity: 55, pressure: null, at }).length, 1);
  assert.deepEqual(readingParts(null), []);
}

// La carte : rien tant qu'éteinte ou sans relevé ; la dernière valeur reste, marquée, hors ligne.
{
  assert.equal(weatherCard(null), null);
  assert.equal(weatherCard({ enabled: false, reading }), null);
  assert.equal(weatherCard({ enabled: true, place: "Lyon", reading: null }), null);
  const ok = weatherCard({ enabled: true, place: "Lyon", reading, failing: false });
  assert.equal(ok.stale, false);
  assert.match(ok.note, /^Relevé à \d\d:\d\d$/);
  assert.match(ok.aria, /^À l'extérieur : 7,4/);
  const stale = weatherCard({ enabled: true, place: "Lyon", reading, failing: true });
  assert.equal(stale.stale, true);
  assert.match(stale.note, /^Dernier relevé à \d\d:\d\d : Open-Meteo ne répond pas$/);
  assert.equal(stale.line, ok.line);
}

// La page de la météo : l'état seulement (elle se règle sur le Mac).
{
  assert.match(weatherStatusText({ enabled: false }), /^Inactive : Ostal n'appelle pas Open-Meteo/);
  assert.match(weatherStatusText({ enabled: true, status: { place: null } }), /^Aucun lieu choisi/);
  assert.match(weatherStatusText({ enabled: true, status: { place: "Lyon", reading: null } }), /^Lyon : premier relevé/);
  assert.match(weatherStatusText({ enabled: true, status: { place: "Lyon", reading: null, failing: true } }), /ne répond pas/);
  assert.match(weatherStatusText({ enabled: true, status: { place: "Lyon", reading, failing: true } }), /^Lyon : dernier relevé à \d\d:\d\d \(Open-Meteo/);
  assert.match(weatherStatusText({ enabled: true, status: { place: "Lyon", reading } }), /^Lyon : dernier relevé à \d\d:\d\d\.$/);
  for (const view of [null, { enabled: false }, { enabled: true, status: { place: "Lyon", reading } }]) {
    assert.doesNotMatch(weatherStatusText(view), /Choisissez|cherchez|Activez/, "aucun geste de réglage dans l'app web");
  }
}

// Les erreurs, l'état en un mot, la ligne qui renvoie au Mac.
{
  assert.equal(errorText({ detail: "La météo extérieure se règle dans Ostal Server, sur le Mac" }), "La météo extérieure se règle dans Ostal Server, sur le Mac");
  assert.match(errorText({ status: 404 }), /mettez-le à jour/);
  assert.equal(errorText(new Error("x")), "Échec, réessayez.");
  assert.equal(stateLabel({ enabled: true }), "Active");
  assert.equal(stateLabel({ enabled: false }), "Inactive");
  assert.equal(stateLabel(null), "Inactive");
  assert.equal(ON_THE_MAC, "Se règle dans Ostal Server, sur le Mac");
}

console.log("extensions.test.mjs : ok");

// Somfy : les phrases d'état, sans identifiant ni geste de réglage.
{
  const view = (state, devices = 2) => ({ status: { state, devices } });
  assert.match(somfyStatusText(view("off")), /^Inactive/);
  assert.match(somfyStatusText(view("unconfigured")), /^Aucun compte TaHoma/);
  assert.match(somfyStatusText(view("ok", 2)), /^Connecté à Somfy : 2 volets dans Ostal\.$/);
  assert.match(somfyStatusText(view("ok", 1)), /1 volet dans Ostal/);
  assert.match(somfyStatusText(view("ok", 0)), /aucun volet n'est montré/);
  assert.match(somfyStatusText(view("offline", 2)), /dernière liste connue/);
  assert.match(somfyStatusText(view("rejected")), /n'essaiera plus/);
  assert.equal(somfyStatusText(null), "");
  assert.equal(somfyLastError({ status: { last_error: "Somfy ne répond pas." } }), "Somfy ne répond pas.");
  for (const state of ["off", "unconfigured", "ok", "offline"]) {
    assert.doesNotMatch(somfyStatusText(view(state, 0)), /Saisissez|cochez|ci-dessous/, state);
  }
}

// Bbox : l'état de la box en une phrase, sans adresse ni mot de passe.
{
  const view = (state, extra = {}) => ({ status: { state, ...extra } });
  assert.match(bboxStatusText(view("off")), /^Inactive/);
  assert.match(bboxStatusText(view("unconfigured")), /mot de passe de la box manque/);
  assert.match(bboxStatusText(view("waiting")), /Premier relevé/);
  assert.match(bboxStatusText(view("unreachable")), /figée/);
  assert.match(bboxStatusText(view("refused")), /refuse le mot de passe/);
  assert.match(bboxStatusText(view("busy")), /nouvel essai dans moins d'une heure/);
  assert.match(bboxStatusText(view("no_session")), /n'ouvre pas de session/);
  assert.match(bboxStatusText(view("legacy")), /Ancien réglage/);
  assert.match(bboxStatusText(view("ok", { devices: 0 })), /aucun appareil actif/);
  assert.match(bboxStatusText(view("ok", { devices: 1 })), /1 appareil actif sur/);
  assert.match(bboxStatusText(view("ok", { devices: 6, last_ok: at })), /6 appareils actifs sur le Wi-Fi \(relevé à \d\d:\d\d\)/);
  assert.equal(bboxStatusText(null), "");
}

// La série horaire de la température extérieure, pour la courbe de Températures.
{
  const hourly = [[3600, 5], [1800, 4.5], [7200, 6.1], [10800, null], [14400, "7"], [18000, Number.NaN], [21600, 8], "x", null];
  const on = { enabled: true, place: "Lyon", reading, failing: false, hourly };
  assert.deepEqual(outsideSeries(on, 0, 99999), [[1800, 4.5], [3600, 5], [7200, 6.1], [21600, 8]], "triée, nombres finis seulement");
  assert.deepEqual(outsideSeries(on, 3600, 7200), [[3600, 5], [7200, 6.1]], "bornes incluses");
  assert.deepEqual(outsideSeries(on, 50000, 60000), []);
  assert.deepEqual(outsideSeries(null, 0, 99999), []);
  assert.deepEqual(outsideSeries(undefined, 0, 99999), []);
  assert.deepEqual(outsideSeries({ ...on, enabled: false }, 0, 99999), [], "extension éteinte");
  assert.deepEqual(outsideSeries({ enabled: true, place: "Lyon", reading }, 0, 99999), [], "sans hourly (serveur plus ancien)");
  assert.deepEqual(outsideSeries({ ...on, hourly: "nope" }, 0, 99999), []);
  assert.deepEqual(outsideSeries({ ...on, hourly: [] }, 0, 99999), []);
}
// La valeur de la rangée « Extensions » de Réglages.
assert.equal(activeValue(null), "");
assert.equal(activeValue([]), "Aucune active");
assert.equal(activeValue([{ enabled: false }, { enabled: false }]), "Aucune active");
assert.equal(activeValue([{ enabled: true }, { enabled: false }]), "1 active");
assert.equal(activeValue([{ enabled: true }, { enabled: true }, { enabled: false }]), "2 actives");

// La rangée « À l'extérieur » de Températures : seulement avec une température ; sinon rien.
{
  const on = { enabled: true, place: "Lyon", reading, failing: false };
  const row = outsideRow(on);
  assert.equal(row.temperature, 7.4);
  assert.match(row.sub, /^82\s%\s·\s1\s?014\shPa$/);
  assert.equal(row.stale, false);
  assert.match(row.aria, /^À l'extérieur : 7,4/);
  assert.equal(outsideRow(null), null);
  assert.equal(outsideRow({ enabled: false, reading }), null);
  assert.equal(outsideRow({ enabled: true, reading: { humidity: 55, at } }), null, "sans température : aucune rangée");
  assert.match(outsideRow({ ...on, failing: true }).sub, /Dernier relevé à \d\d:\d\d/);
}
