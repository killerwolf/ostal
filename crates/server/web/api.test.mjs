import assert from "node:assert/strict";
import * as api from "./api.js";
import { COLD_START_MS, HOUSE_HINT, HOUSE_HINT_LOCAL, HOUSE_HINT_OFFLINE, HOUSE_SILENT, LOST_TITLE, coldStartPhase, houseHint, loadAdmin, rememberPublicOrigin } from "./api.js";

// « La maison ne répond pas » : deux pistes selon l'adresse par laquelle on joint le Mac.
assert.equal(houseHint("192.168.1.20"), HOUSE_HINT_LOCAL);
assert.equal(houseHint("mac-mini.local"), HOUSE_HINT_LOCAL);
assert.equal(houseHint("localhost"), HOUSE_HINT_LOCAL);
assert.equal(houseHint("mac-mini.exemple.ts.net"), HOUSE_HINT);
assert.equal(houseHint("100.101.102.103"), HOUSE_HINT);
assert.equal(houseHint("100.200.1.1"), HOUSE_HINT_LOCAL, "hors de 100.64.0.0/10");
assert.match(HOUSE_HINT_LOCAL, /n'est plus sur le Wi-Fi de la maison/);
assert.match(HOUSE_HINT, /accès à distance/);
assert.equal(houseHint("mac-mini.exemple.ts.net", false), HOUSE_HINT_OFFLINE, "aucun réseau : c'est cet appareil");

// L'adresse publique réglée sur le serveur est une adresse de loin : la piste est l'accès à distance.
assert.equal(houseHint("maison.exemple.fr"), HOUSE_HINT_LOCAL);
rememberPublicOrigin("https://maison.exemple.fr");
assert.equal(houseHint("maison.exemple.fr"), HOUSE_HINT);
assert.equal(houseHint("evilmaison.exemple.fr"), HOUSE_HINT_LOCAL);
assert.equal(houseHint("192.168.1.20"), HOUSE_HINT_LOCAL);
rememberPublicOrigin(undefined);
assert.equal(houseHint("maison.exemple.fr"), HOUSE_HINT_LOCAL);

// Liaison perdue : les mots du lexique validé, sans « Tailscale ».
assert.equal(LOST_TITLE, "Plus de connexion à la maison");
assert.ok(!/tailscale/i.test([LOST_TITLE, HOUSE_SILENT, HOUSE_HINT, HOUSE_HINT_LOCAL, HOUSE_HINT_OFFLINE].join(" ")));

// Démarrage à froid : des squelettes pendant 3 s, puis l'écran « Plus de connexion à la maison ».
assert.equal(COLD_START_MS, 3000);
assert.equal(coldStartPhase(false, 1000, 1000), "skeleton");
assert.equal(coldStartPhase(false, 1000, 3999), "skeleton");
assert.equal(coldStartPhase(false, 1000, 4000), "failed");
assert.equal(coldStartPhase(false, 1000, 60_000), "failed");
assert.equal(coldStartPhase(true, 1000, 60_000), "ready", "le premier état est arrivé : rien d'autre à dire");
assert.equal(coldStartPhase(false, null, 1000), "failed", "sans départ connu, on ne fait pas attendre");

// Les droits : la réponse du serveur, un serveur d'avant la route, une coupure (on garde ce qu'on savait).
const fails = (status) => async () => { throw Object.assign(new Error("x"), { status }); };
assert.equal(await loadAdmin(true, async () => ({ name: "Sam", admin: false })), false);
assert.equal(await loadAdmin(false, async () => ({ name: "Sam", admin: true })), true);
assert.equal(await loadAdmin(false, fails(404)), true);
for (const known of [true, false]) assert.equal(await loadAdmin(known, fails(0), async () => {}), known);
let asked = 0;
assert.equal(await loadAdmin(true, async () => { if (!asked++) throw new Error("coupure"); return { admin: false }; }, async () => {}), false);
// Un refus ne se redemande pas ; une déconnexion pendant l'attente arrête tout (le second essai partirait sans jeton).
let calls = 0;
const failing = (status) => async () => { calls += 1; throw Object.assign(new Error("x"), { status }); };
await loadAdmin(true, failing(401), async () => {});
assert.equal(calls, 1);
let number = 1;
await loadAdmin(true, failing(0), async () => { number += 1; }, () => number);
assert.equal(calls, 2);
await loadAdmin(true, failing(503), async () => {}, () => number);
assert.equal(calls, 4);
// Le refus tardif d'une session fermée ne déconnecte pas le compte ouvert entre-temps.
{
  const before = globalThis.fetch;
  const reply = (status, body) => ({ ok: status < 400, status, json: async () => body, text: async () => JSON.stringify(body), headers: new Headers({ "content-type": "application/json" }) });
  let late;
  globalThis.fetch = async (path) => {
    if (path === "/api/login") return reply(200, { token: "factice" });
    if (path === "/api/logout") return reply(200, {});
    return new Promise((done) => { late = () => done(reply(401, { error: { code: "unauthorized" } })); });
  };
  await api.login("anna", "factice");
  const old = api.request("GET", "/api/faces/status").catch((error) => error.status);
  await api.logout();
  await api.login("lea", "factice");
  late();
  assert.equal(await old, 401);
  assert.equal(api.hasToken(), true);
  const current = api.request("GET", "/api/faces/status").catch((error) => error.status);
  late();
  assert.equal(await current, 401);
  assert.equal(api.hasToken(), false, "le refus de la session ouverte, lui, la ferme");
  globalThis.fetch = before;
}
