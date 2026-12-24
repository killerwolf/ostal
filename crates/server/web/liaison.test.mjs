// La liaison avec le serveur et le suivi des ordres (api.js) : silence, délais, ordre non confirmé.
//   node --test crates/server/web/liaison.test.mjs
import { beforeEach, mock, test } from "node:test";
import assert from "node:assert/strict";

const sockets = [];
globalThis.location = { protocol: "https:", host: "maison.test", hostname: "maison.test" };
globalThis.localStorage = {
  data: new Map([["ostal.session", JSON.stringify({ token: "t", account: "a" })]]),
  getItem(k) { return this.data.get(k) ?? null; }, setItem(k, v) { this.data.set(k, v); }, removeItem(k) { this.data.delete(k); },
};
globalThis.WebSocket = class {
  constructor(url) { this.url = url; this.readyState = 1; sockets.push(this); }
  close() { this.readyState = 2; } // un réseau figé : `onclose` ne vient pas
  say(message) { this.onmessage?.({ data: JSON.stringify(message) }); }
};
const api = await import("./api.js");
/** Le temps passe seconde par seconde, comme dans une page à l'écran. */
const pass = (ms) => { for (let left = ms; left > 0; left -= 1000) mock.timers.tick(Math.min(left, 1000)); };
const flush = async () => { for (let i = 0; i < 10; i++) await Promise.resolve(); };

beforeEach(() => {
  mock.timers.reset();
  mock.timers.enable({ apis: ["setTimeout", "setInterval", "Date"], now: 1_800_000_000_000 });
  sockets.length = 0;
  // L'heure du serveur est connue et sûre (décalage nul) : un premier état arrivé tout de suite.
  const { events } = link();
  sockets[0].say({ type: "snapshot", seq: 1, server_time: Date.now() / 1000 });
  events.close();
  sockets.length = 0;
});

function link() {
  const seen = { status: [], snapshots: 0 };
  const events = api.connectEvents({ onStatus: (s) => seen.status.push(s), onSnapshot: () => { seen.snapshots += 1; }, onEvent: () => {} });
  return { events, seen };
}

test("un silence de 45 s : liaison perdue, puis une connexion neuve, sans attendre la fermeture", () => {
  const { events, seen } = link();
  assert.match(sockets[0].url, /alive=1/);
  sockets[0].say({ type: "snapshot", seq: 1 });
  sockets[0].say({ type: "alive" });
  pass(40_000);
  sockets[0].say({ type: "alive" });
  pass(40_000);
  assert.deepEqual(seen.status, ["connecting", "connected"], "un signe de vie suffit");
  pass(6000);
  assert.equal(seen.status[2], "lost");
  pass(1000);
  assert.equal(sockets.length, 2);
  sockets[0].say({ type: "snapshot", seq: 9 });
  assert.equal(seen.snapshots, 1, "l'ancienne connexion ne compte plus");
  sockets[1].say({ type: "snapshot", seq: 3 });
  assert.equal(seen.status.at(-1), "connected");
  events.close();
});

test("un serveur qui ne donne pas de signe de vie n'est jamais coupé pour son silence", () => {
  const { events, seen } = link();
  sockets[0].say({ type: "snapshot", seq: 1 });
  pass(600_000);
  assert.deepEqual(seen.status, ["connecting", "connected"]);
  events.close();
});

test("une page suspendue une minute ne prend pas ce silence pour une coupure", () => {
  const { events, seen } = link();
  sockets[0].say({ type: "snapshot", seq: 1 });
  sockets[0].say({ type: "alive" });
  mock.timers.setTime(Date.now() + 60_000);
  pass(1000);
  assert.deepEqual(seen.status, ["connecting", "connected"]);
  events.close();
});

test("une connexion qui ne donne pas le premier état est reprise", () => {
  const { events, seen } = link();
  pass(10_000);
  assert.equal(seen.status.at(-1), "lost");
  pass(1000);
  assert.equal(sockets.length, 2);
  // Une liaison lente : on patiente deux fois plus au deuxième essai.
  pass(15_000);
  assert.equal(seen.status.at(-1), "connecting");
  sockets[1].say({ type: "snapshot", seq: 1 });
  assert.equal(seen.status.at(-1), "connected");
  events.close();
});

test("une requête sans réponse finit par un « timeout »", async () => {
  globalThis.fetch = (path, { signal }) => new Promise((_, reject) => signal.addEventListener("abort", () => reject(new Error("coupée"))));
  const failed = api.request("GET", "/api/x", undefined, { timeout: 5000 }).catch((e) => e);
  pass(5000);
  const error = await failed;
  assert.equal(error.status, 0);
  assert.equal(error.code, "timeout");
});

/** Une maison d'une prise (éteinte), et ce que l'app dit. */
function house(answer) {
  const h = { on: false, posts: [], told: [] };
  h.orders = api.createOrders({
    post: (id, kind, body) => { h.posts.push(body); return answer(); },
    matches: (id, o) => (o.on == null || h.on === o.on) && (o.motion == null || h.motion === o.motion),
    changed: () => {},
    tell: (what, id, detail, retry) => { h.told.push([what, detail]); h.retry = retry; },
  });
  return h;
}
const refused = (status, detail) => Promise.reject(Object.assign(new Error("x"), { status, detail }));

test("aucune réponse : « non confirmé », jamais renvoyé tout seul", async () => {
  const h = house(() => refused(0));
  h.orders.send("1", "on-off", "On", { on: true });
  assert.equal(h.orders.of("1").on, true);
  await flush();
  assert.deepEqual(h.told, [["unconfirmed", undefined]]);
  assert.equal(h.orders.of("1"), null);
  pass(600_000);
  assert.equal(h.posts.length, 1, "un seul envoi");
  h.retry();
  assert.equal(h.posts.length, 2, "seule la personne le refait");
  await flush();
});

test("l'ordre porte une date limite, à l'heure du serveur", async () => {
  const h = house(() => Promise.resolve({ accepted: true, command: "5" }));
  h.orders.send("1", "on-off", "On", { on: true });
  await flush();
  assert.equal(h.posts[0].valid_until, api.serverNow() + api.ORDER_VALID_S);
});

test("accepté puis refusé par l'appareil : la personne le sait", async () => {
  const h = house(() => Promise.resolve({ accepted: true, command: "5" }));
  h.orders.send("1", "on-off", "On", { on: true });
  await flush();
  assert.equal(h.orders.of("1").done, false, "en attente de l'appareil");
  pass(20_000);
  assert.equal(h.orders.of("1").on, true, "pas de retour en arrière muet");
  h.orders.result({ command: "5", node_id: "1", ok: false, detail: "ne répond pas" });
  assert.deepEqual(h.told, [["failed", "ne répond pas"]]);
  assert.equal(h.orders.of("1"), null);
});

test("la fin arrivée avant le « 202 » compte aussi ; celle d'une autre app, non", async () => {
  let accept;
  const h = house(() => new Promise((resolve) => { accept = resolve; }));
  h.orders.send("1", "on-off", "On", { on: true });
  h.orders.result({ command: "4", node_id: "1", ok: false });
  h.orders.result({ command: "5", node_id: "1", ok: false, detail: "ne répond pas" });
  accept({ accepted: true, command: "5" });
  await flush();
  assert.deepEqual(h.told, [["failed", "ne répond pas"]]);
});

test("ni résultat ni nouvel état : « non confirmé » ; l'état attendu suffit à se taire", async () => {
  for (const [on, told] of [[false, [["unconfirmed", undefined]]], [true, []]]) {
    const h = house(() => Promise.resolve({ accepted: true, command: "5" }));
    h.orders.send("1", "on-off", "On", { on: true });
    await flush();
    h.on = on;
    h.orders.settleAll();
    pass(100_000);
    assert.deepEqual(h.told, told);
    assert.equal(h.orders.of("1"), null);
  }
});

test("un volet sans retour d'état : un échec tardif est dit", async () => {
  const h = house(() => Promise.resolve({ accepted: true, command: "5" }));
  h.orders.send("1", "cover", "Close", {});
  await flush();
  assert.equal(h.orders.of("1"), null);
  pass(60_000);
  h.orders.result({ command: "5", node_id: "1", ok: false, detail: "Somfy ne répond pas" });
  assert.deepEqual(h.told, [["failed", "Somfy ne répond pas"]]);
});

test("un ordre plus récent remplace l'ancien : l'échec du premier ne dit rien", async () => {
  let n = 0;
  const h = house(() => Promise.resolve({ accepted: true, command: String(++n) }));
  h.orders.send("1", "cover", "Open", { motion: "opening" });
  await flush();
  pass(500);
  h.orders.send("1", "cover", "Stop", { motion: "stopped" });
  await flush();
  h.orders.result({ command: "1", node_id: "1", ok: false });
  assert.deepEqual(h.told, []);
  h.orders.result({ command: "2", node_id: "1", ok: false });
  assert.equal(h.told.length, 1);
});

test("pas de réponse à temps : « non confirmé », pas « non exécuté »", async () => {
  const h = house(() => Promise.resolve({ accepted: true, command: "5" }));
  h.orders.send("1", "on-off", "On", { on: true });
  await flush();
  pass(30_000);
  h.orders.result({ command: "5", node_id: "1", ok: false, unknown: true, detail: "ne répond pas" });
  assert.deepEqual(h.told, [["unconfirmed", "ne répond pas"]]);
});

test("l'état attendu est déjà arrivé : la réponse perdue ne dit rien", async () => {
  const h = house(() => Promise.resolve({ accepted: true, command: "5" }));
  h.orders.send("1", "on-off", "On", { on: true });
  await flush();
  pass(1000);
  h.on = true;
  h.orders.settle("1");
  pass(29_000);
  h.orders.result({ command: "5", node_id: "1", ok: false, unknown: true, detail: "ne répond pas" });
  assert.deepEqual(h.told, []);
});

test("le « 202 » se perd mais l'état attendu est là : rien à dire", async () => {
  for (const order of [["on-off", "On", { on: true }], ["cover", "Open", { motion: "opening" }]]) {
    let lose;
    const h = house(() => new Promise((_, reject) => { lose = () => reject(Object.assign(new Error("x"), { status: 0 })); }));
    h.orders.send("1", ...order);
    h.on = true;
    h.motion = "opening";
    h.orders.settle("1");
    h.motion = "stopped"; // le volet est déjà arrivé
    lose();
    await flush();
    assert.deepEqual(h.told, []);
    assert.equal(h.orders.of("1"), null);
  }
});

test("le volet a bougé puis s'est arrêté avant le « 202 » : la tuile n'attend plus", async () => {
  let accept;
  const h = house(() => new Promise((resolve) => { accept = resolve; }));
  h.orders.send("1", "cover", "Open", { motion: "opening" });
  h.motion = "opening";
  h.orders.settle("1");
  h.motion = "stopped";
  accept({ accepted: true, command: "5" });
  await flush();
  assert.equal(h.orders.of("1"), null);
});

test("la fin de l'ordre d'une autre personne ne sert jamais à un ordre suivant, même au même numéro", async () => {
  const accept = [];
  const h = house(() => new Promise((resolve) => { accept.push(resolve); }));
  h.orders.send("1", "on-off", "On", { on: true });
  h.orders.result({ command: "3", node_id: "1", ok: false }); // celui d'une autre personne
  accept[0]({ accepted: true, command: "4" });
  await flush();
  h.orders.result({ command: "4", node_id: "1", ok: true });
  pass(40_000);
  // Le serveur a redémarré et rend le numéro 3, pour un autre appareil puis pour le même.
  h.orders.send("2", "on-off", "On", { on: true });
  accept[1]({ accepted: true, command: "3" });
  await flush();
  assert.equal(h.orders.of("2").done, false, "toujours en attente");
  h.orders.send("1", "on-off", "On", { on: true });
  accept[2]({ accepted: true, command: "3" });
  await flush();
  assert.deepEqual(h.told, []);
});

/** Le premier état arrive `late` ms après avoir été écrit ; `/api/version` répond `version`. L'horloge du serveur est en
 *  avance de `ahead` secondes. Sur une liaison lente, c'est le troisième essai, le plus patient. */
async function lateState(late, ahead, version) {
  const { events } = link();
  if (late > 10_000) { pass(33_000); assert.equal(sockets.length, 3); }
  const current = sockets.at(-1);
  const written = Date.now() / 1000 + ahead;
  pass(late);
  assert.equal(sockets.at(-1), current, "la même connexion");
  current.say({ type: "snapshot", seq: 1, server_time: written });
  const asked = [];
  globalThis.fetch = async (path) => { asked.push(path); return version(); };
  const h = house(() => Promise.resolve({ accepted: true, command: "9" }));
  const tapped = Date.now() / 1000;
  h.orders.send("1", "on-off", "On", { on: true });
  for (let i = 0; i < 5; i++) await flush();
  events.close();
  return { h, asked, left: h.posts[0] && h.posts[0].valid_until - (tapped + ahead) };
}
const time = (ahead) => async () => new Response(JSON.stringify({ protocol_version: 4, server_version: "x", server_time: Date.now() / 1000 + ahead }), { status: 200, headers: { "Content-Type": "application/json" } });

test("un premier état livré avec 21 s de retard n'est pas un décalage d'horloge : l'ordre est valable", async () => {
  for (const ahead of [0, 120, -120]) {
    const { left, asked } = await lateState(21_000, ahead, time(ahead));
    // Décalage nul : l'état tardif confirme la mesure d'avant, rien à redemander.
    assert.deepEqual(asked, ahead ? ["/api/version"] : [], "l'heure est redemandée avant l'ordre");
    assert.ok(Math.abs(left - api.ORDER_VALID_S) < 0.01, `décalage ${ahead} : ${left}`);
    sockets.length = 0;
  }
});

test("un état arrivé vite suffit : rien n'est redemandé, et l'ordre n'est jamais valable plus longtemps", async () => {
  const { left, asked } = await lateState(1000, 50, time(50));
  assert.deepEqual(asked, []);
  assert.ok(left <= api.ORDER_VALID_S && left >= api.ORDER_VALID_S - 1.01, String(left));
});

test("l'horloge de l'appareil change : l'heure du serveur est redemandée, la date limite reste juste", async () => {
  const { events } = link();
  const server = () => 1_800_000_000 + elapsed;
  let elapsed = 0;
  sockets[0].say({ type: "snapshot", seq: 1, server_time: server() });
  mock.timers.setTime(Date.now() + 3_600_000); // une heure d'avance d'un coup
  pass(1000);
  elapsed = 1;
  globalThis.fetch = async () => new Response(JSON.stringify({ server_time: server() }), { status: 200, headers: { "Content-Type": "application/json" } });
  const h = house(() => Promise.resolve({ accepted: true, command: "9" }));
  h.orders.send("1", "on-off", "On", { on: true });
  for (let i = 0; i < 5; i++) await flush();
  assert.ok(Math.abs(h.posts[0].valid_until - (server() + api.ORDER_VALID_S)) < 0.01);
  events.close();
});

test("l'heure du serveur ne vient pas : l'ordre ne part pas, et on le dit", async () => {
  const { h } = await lateState(21_000, 120, async () => { throw new TypeError("réseau"); });
  assert.equal(h.posts.length, 0);
  assert.equal(h.told[0][0], "refused");
});
