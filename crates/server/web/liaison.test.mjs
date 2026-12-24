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
    matches: (id, o) => o.on == null || h.on === o.on,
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
