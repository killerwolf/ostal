// Le service worker au lancement (sw.js), avec un faux réseau et un faux cache.
//   node --test crates/server/web/sw.test.mjs
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import vm from "node:vm";

const source = readFileSync(new URL("./sw.js", import.meta.url), "utf8");
const BASE = "https://maison.test/app/";
const answer = (body, ok = true) => ({ body, ok, clone() { return this; } });

function worker(network) {
  const store = new Map([["", "ancien index"], ["index.html", "ancien index"], ["app.js", "ancien app"]].map(([k, v]) => [new URL(k, BASE).href, answer(v)]));
  const handlers = {};
  const waits = [];
  const key = (r) => new URL(typeof r === "string" ? r : r.url, BASE).href;
  const caches = {
    open: async () => ({ put: async (r, v) => { store.set(key(r), v); } }),
    match: async (r) => store.get(key(r)),
  };
  const self = { location: { origin: "https://maison.test" }, addEventListener: (type, fn) => { handlers[type] = fn; } };
  // Les délais du service worker passent tout de suite : 2 s et 10 s deviennent 20 et 100 ms.
  vm.runInNewContext(source, { self, caches, fetch: (r) => network(key(r)), URL, setTimeout: (fn, ms) => setTimeout(fn, ms / 100), Response: { error: () => answer("erreur", false) } });
  return {
    store, settled: () => Promise.all(waits),
    get(path, { mode = "no-cors", clientId = "", resultingClientId = "" } = {}) {
      let reply;
      handlers.fetch({ request: { url: new URL(path, BASE).href, method: "GET", mode }, clientId, resultingClientId, respondWith: (p) => { reply = p; }, waitUntil: (p) => waits.push(p) });
      return reply;
    },
  };
}
const never = () => new Promise(() => {});

test("réseau présent : la version du serveur, gardée pour la suite", async () => {
  const w = worker(async () => answer("neuf"));
  assert.equal((await w.get("", { mode: "navigate" })).body, "neuf");
  await w.settled();
  assert.equal(w.store.get(BASE).body, "neuf");
});

test("réseau figé : la page et ses fichiers viennent de la copie", async () => {
  const w = worker(never);
  assert.equal((await w.get("", { mode: "navigate", resultingClientId: "p" })).body, "ancien index");
  const started = Date.now();
  assert.equal((await w.get("app.js", { clientId: "p" })).body, "ancien app");
  assert.ok(Date.now() - started < 50, "sans attendre de nouveau");
});

test("réseau figé, sans identifiant de page : les fichiers viennent aussi de la copie, sans attendre", async () => {
  const w = worker(never);
  assert.equal((await w.get("", { mode: "navigate" })).body, "ancien index");
  const started = Date.now();
  assert.equal((await w.get("app.js")).body, "ancien app");
  assert.ok(Date.now() - started < 50);
});

test("une page venue du réseau ne reçoit pas un vieux fichier au bout de 2 s", async () => {
  const w = worker(() => new Promise((resolve) => { setTimeout(() => resolve(answer("neuf")), 50); }));
  assert.equal((await w.get("app.js", { clientId: "p" })).body, "neuf");
});

test("réseau lent : la copie sert une fois, puis elle est refaite en entier", async () => {
  let slow = true;
  const w = worker((url) => {
    if (!slow) return Promise.resolve(answer(`neuf ${url}`));
    slow = false;
    return new Promise((resolve) => { setTimeout(() => resolve(answer("neuf")), 60); });
  });
  assert.equal((await w.get("", { mode: "navigate", resultingClientId: "p" })).body, "ancien index");
  await w.settled();
  await new Promise((resolve) => { setTimeout(resolve, 10); });
  assert.match(w.store.get(`${BASE}app.js`).body, /^neuf/);
});

test("une copie incomplète n'est jamais gardée", async () => {
  let first = true;
  const w = worker((url) => {
    if (first) { first = false; return new Promise((resolve) => { setTimeout(() => resolve(answer("neuf")), 60); }); }
    return Promise.resolve(answer("neuf", !url.endsWith("temps.js")));
  });
  await w.get("", { mode: "navigate" });
  await w.settled();
  assert.equal(w.store.get(`${BASE}app.js`).body, "ancien app");
});
