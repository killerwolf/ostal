// Essai du serveur de test : node crates/server/web-mock/serveur.test.mjs
import assert from "node:assert/strict";
import { start } from "./serveur.mjs";

const server = await start({ port: 0 });
const base = `http://127.0.0.1:${server.port}`;
const get = (path, token) => fetch(base + path, { headers: token ? { Authorization: `Bearer ${token}` } : {}, redirect: "manual" });
let failed = null;

try {
  await assert.rejects(start({ port: 8443 }), /8443/);

  // Les fichiers de l'app, la politique de sécurité, le jeu de couleurs et les logotypes.
  const page = await get("/app/");
  assert.equal(page.status, 200);
  assert.match(page.headers.get("content-security-policy"), /script-src 'self'; style-src 'self'/);
  assert.match(await page.text(), /<title>Ostal<\/title>/);
  assert.equal((await get("/app/tokens.css")).status, 200);
  assert.equal((await get("/app/logotype-clair.svg")).headers.get("content-type"), "image/svg+xml");
  assert.equal((await get("/app/sw.js")).status, 404, "pas de service worker : il épinglerait une vieille coquille");
  assert.equal((await get("/")).headers.get("location"), "/app/");

  // L'API exige un jeton ; le login en donne un.
  assert.equal((await get("/api/cameras")).status, 401);
  const login = await fetch(`${base}/api/login`, { method: "POST", body: JSON.stringify({ username: "Hamdi", password: "x", protocol_version: 4 }) });
  const { token } = await login.json();
  assert.ok(token);
  const cameras = await (await get("/api/cameras", token)).json();
  assert.deepEqual(cameras.cameras.map((c) => c.name), ["Entrée", "Garage", "Jardin"]);
  assert.equal((await get("/api/inconnu", token)).status, 404);

  // Le WebSocket : sous-protocole rendu, bonjour, état complet, puis l'événement d'une commande.
  const socket = new WebSocket(`ws://127.0.0.1:${server.port}/api/ws?protocol=4`, ["ostal.v1", `bearer.${token}`]);
  const messages = [];
  const waitFor = (test) => new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error("message attendu : " + test)), 4000);
    const check = () => { const hit = messages.find(test); if (hit) { clearTimeout(timer); resolve(hit); } };
    socket.addEventListener("message", check);
    check();
  });
  socket.addEventListener("message", (m) => messages.push(JSON.parse(m.data)));
  await waitFor((m) => m.type === "snapshot");
  assert.equal(socket.protocol, "ostal.v1");
  const snap = messages.find((m) => m.type === "snapshot");
  assert.equal(messages[0].type, "hello");
  assert.equal(snap.devices.length, 8);
  assert.equal(snap.plan.floors[0].rooms.length, 4);
  assert.equal(snap.mode, "present");
  assert.equal(typeof snap.devices[0].device.node_id, "string");

  const off = await fetch(`${base}/api/devices/1/on-off`, { method: "POST", headers: { Authorization: `Bearer ${token}` }, body: JSON.stringify({ command: "Off" }) });
  assert.equal(off.status, 204);
  const reading = await waitFor((m) => m.type === "event" && m.event.type === "reading" && m.event.node_id === "1" && m.event.metric === "on_off");
  assert.equal(reading.event.value, 0);
  assert.equal(reading.seq, snap.seq + 1);

  const mode = await fetch(`${base}/api/mode`, { method: "PUT", headers: { Authorization: `Bearer ${token}` }, body: JSON.stringify({ mode: "absent", source: { kind: "web" } }) });
  assert.equal((await mode.json()).mode, "absent");
  await waitFor((m) => m.type === "event" && m.event.type === "mode_changed" && m.event.mode === "absent");

  // L'historique : les extrêmes des maquettes sont sur la grille.
  const until = Math.floor(Date.now() / 1000);
  const salon = (await (await get(`/api/devices/2/history?since=${until - 86400}&until=${until}&metrics=temperature&buckets=144`, token)).json()).points.map((p) => p.value);
  assert.equal(Math.min(...salon), 18.2);
  assert.equal(Math.max(...salon), 23.1);
  assert.equal(salon.at(-1), 21.8);
  const chambre = (await (await get(`/api/devices/7/history?since=${until - 86400}&until=${until}&metrics=temperature`, token)).json()).points.map((p) => p.value);
  assert.equal(Math.min(...chambre), 16.1);
  assert.equal(Math.max(...chambre), 20.4);

  // Les notifications : aucun abonnement au départ ; un abonnement créé par POST (idempotent) apparaît dans l'état du serveur,
  // sans son adresse de push ; ses cases se changent, il se retire.
  const auth = { Authorization: `Bearer ${token}` };
  assert.deepEqual((await (await get("/api/push", token)).json()).subscriptions, []);
  const abonnement = { endpoint: "https://push.example.test/essai", keys: { p256dh: "a", auth: "b" }, label: "iPhone" };
  const cree = await (await fetch(`${base}/api/push/subscriptions`, { method: "POST", headers: auth, body: JSON.stringify(abonnement) })).json();
  assert.equal(cree.label, "iPhone");
  assert.equal(cree.endpoint, undefined, "l'adresse de push ne ressort jamais");
  assert.equal((await (await fetch(`${base}/api/push/subscriptions`, { method: "POST", headers: auth, body: JSON.stringify(abonnement) })).json()).id, cree.id);
  assert.equal((await (await get("/api/push", token)).json()).subscriptions.length, 1);
  const change = await (await fetch(`${base}/api/push/subscriptions/${cree.id}`, { method: "PUT", headers: auth, body: JSON.stringify({ categories: { battery: false } }) })).json();
  assert.equal(change.categories.battery, false);
  assert.equal(change.categories.detections, true);
  assert.equal((await fetch(`${base}/api/push/subscriptions/${cree.id}`, { method: "DELETE", headers: auth })).status, 204);
  assert.deepEqual((await (await get("/api/push", token)).json()).subscriptions, []);

  // Les scénarios : l'alerte, le plan vide, la coupure (les sockets sont fermés), l'erreur de connexion.
  const closed = new Promise((resolve) => socket.addEventListener("close", resolve));
  assert.equal((await get("/__mock/scenario/alerte")).status, 200);
  await closed;
  const alert = (await (await get("/api/cameras", token)).json());
  assert.equal(alert.cameras.length, 3);
  // La météo : sans scénario « meteo », rien ; avec, une courbe horaire de 7 jours qui finit sur le relevé.
  assert.equal((await (await get("/api/weather", token)).json()).hourly, undefined);
  assert.equal((await get("/__mock/scenario/meteo")).status, 200);
  const meteo = await (await get("/api/weather", token)).json();
  const nowS = Date.now() / 1000;
  assert.equal(meteo.reading.temperature, 8.4);
  assert.equal(meteo.hourly.length, 168);
  assert.ok(meteo.hourly.every(([t, c], i) => Number.isFinite(c) && t <= nowS + 1 && (i === 0 || t > meteo.hourly[i - 1][0])), "triée, sans futur");
  assert.ok(meteo.hourly[0][0] >= nowS - 7 * 86400 - 5);
  assert.equal(meteo.hourly.at(-1)[1], 8.4, "le dernier point est le relevé");
  const dernieres = meteo.hourly.filter(([t]) => t >= meteo.hourly.at(-1)[0] - 86400).map(([, c]) => c);
  assert.equal(Math.min(...dernieres), 3.1);
  assert.equal(Math.max(...dernieres), 9.6);
  assert.ok(meteo.hourly.every(([, c]) => c >= 1.5 && c <= 11.5), "entre 2 et 11 °C environ");
  // L'électricité : éteinte par défaut ; « energie » : 400 jours jusqu'à la veille, la courbe sur 7 jours ; jamais de PRM.
  const elecOff = (await (await get("/api/energy", token)).json()).electricity;
  assert.equal(elecOff.enabled, false);
  assert.deepEqual(elecOff.daily, []);
  await get("/__mock/scenario/energie");
  const energy = await (await get("/api/energy", token)).json();
  const e = energy.electricity;
  assert.equal(e.state, "ok");
  assert.equal(e.daily.length, 400);
  assert.ok(e.daily.every(([d, k], i) => /^\d{4}-\d{2}-\d{2}$/.test(d) && k > 0 && k < 30 && (i === 0 || d > e.daily[i - 1][0])), "jours triés, plausibles");
  assert.equal(e.yesterday.date, e.daily.at(-1)[0]);
  assert.equal(e.curve.length, 7 * 48);
  assert.ok(e.curve.every(([t, kw]) => t <= nowS && kw > 0 && kw < 5));
  assert.ok(!/\d{14}/.test(JSON.stringify(energy)), "jamais de numéro de compteur");
  const linky = (await (await get("/api/extensions", token)).json()).extensions.find((x) => x.id === "linky");
  assert.equal(linky.enabled, true);
  await get("/__mock/scenario/energie-jeton-refuse");
  assert.equal((await (await get("/api/energy", token)).json()).electricity.state, "rejected");
  // Le gaz : éteint par défaut ; « gaz » : 400 jours en kWh et en m³ jusqu'à la veille, à côté de l'électricité ;
  // « gaz-identifiants-refuses » : refusé, la veille manque, le dernier jour relevé reste ; jamais de PCE ni d'identifiant.
  assert.equal(e.enabled, true);
  assert.equal(energy.gas.enabled, false, "pas de gaz dans « energie »");
  await get("/__mock/scenario/gaz");
  const both = await (await get("/api/energy", token)).json();
  const g = both.gas;
  assert.equal(both.electricity.state, "ok");
  assert.equal(g.state, "ok");
  assert.equal(g.daily.length, 400);
  assert.equal(g.volume.length, 400);
  assert.ok(g.daily.every(([d, k], i) => /^\d{4}-\d{2}-\d{2}$/.test(d) && k > 0 && k < 200 && d === g.volume[i][0] && Number.isInteger(g.volume[i][1])), "jours triés, plausibles, kWh et m³ alignés");
  assert.equal(g.yesterday.date, g.daily.at(-1)[0]);
  assert.deepEqual(g.latest, g.yesterday);
  assert.ok(!/\d{14}|@/.test(JSON.stringify(both)), "jamais de PCE ni d'identifiant");
  const gazpar = (await (await get("/api/extensions", token)).json()).extensions.find((x) => x.id === "gazpar");
  assert.equal(gazpar.enabled, true);
  // La page Consommation : la température dehors par jour (`outside`) et le mode de la maison jour par jour (6 mois).
  assert.equal(both.outside.enabled, true);
  assert.equal(both.outside.daily.length, 400);
  assert.ok(both.outside.daily.every(([d, mean, min, max]) => /^\d{4}-\d{2}-\d{2}$/.test(d) && min <= mean && mean <= max && mean > -15 && mean < 35));
  const modes = await (await get("/api/mode/history?since=2000-01-01", token)).json();
  assert.equal(modes.since, modes.oldest, "6 mois au plus");
  assert.equal(modes.daily.length, 184);
  assert.ok(modes.daily.every(([, s]) => s === null || (s >= 0 && s <= 1)));
  assert.equal(modes.daily.filter(([, s]) => s === 1).length, 7, "une semaine de vacances");
  assert.ok(modes.intervals.every(([a, b, m]) => a < b && ["present", "absent", "vacances"].includes(m)));
  assert.ok(!/Hamdi|Léa|user/.test(JSON.stringify(modes)), "jamais qui");
  assert.equal((await get("/api/mode/history?since=hier", token)).status, 400);
  await get("/__mock/scenario/gaz-identifiants-refuses");
  const refused = (await (await get("/api/energy", token)).json()).gas;
  assert.equal(refused.state, "rejected");
  assert.equal(refused.yesterday, null);
  assert.ok(refused.latest.date < g.yesterday.date || refused.latest.date === refused.daily.at(-1)[0]);
  assert.equal((await (await get("/api/energy", token)).json()).electricity.enabled, false, "gaz seul");
  await get("/__mock/scenario/alerte");
  await get("/app/?scenario=sans-plan");
  const probe = new WebSocket(`ws://127.0.0.1:${server.port}/api/ws?protocol=4`, ["ostal.v1", `bearer.${token}`]);
  const plan = await new Promise((resolve) => probe.addEventListener("message", (m) => { const d = JSON.parse(m.data); if (d.type === "snapshot") resolve(d.plan); }));
  assert.equal(plan.floors[0].rooms.length, 0);
  probe.close();
  await get("/__mock/scenario/grande-maison");
  const big = new WebSocket(`ws://127.0.0.1:${server.port}/api/ws?protocol=4`, ["ostal.v1", `bearer.${token}`]);
  const grande = await new Promise((resolve) => big.addEventListener("message", (m) => { const d = JSON.parse(m.data); if (d.type === "snapshot") resolve(d); }));
  assert.equal(grande.plan.floors[0].rooms.length, 10, "dix pièces : Maison dépasse l'écran");
  assert.equal(grande.devices.length, 14);
  big.close();
  await get("/__mock/scenario/erreur-connexion");
  const bad = await fetch(`${base}/api/login`, { method: "POST", body: JSON.stringify({ username: "a", password: "b", protocol_version: 4 }) });
  assert.equal(bad.status, 401);
  assert.equal((await bad.json()).error.code, "invalid_credentials");
  assert.equal((await get("/__mock/scenario/nimporte")).status, 404);

  // « froid » : une requête qui ne reçoit jamais de réponse ; close() doit tout couper.
  await get("/__mock/scenario/froid");
  fetch(`${base}/api/cameras`, { headers: { Authorization: "Bearer x" } }).catch(() => {});
  await new Promise((r) => setTimeout(r, 150));
  console.log("serveur.test.mjs : OK");
} catch (error) {
  failed = error;
} finally {
  await server.close();
}
if (failed) { console.error(failed); process.exit(1); }
