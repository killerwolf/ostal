// Le service worker (sw.js) avec un faux réseau et de fausses copies : une page vient d'une seule version.
//   node --test crates/server/web/sw.test.mjs
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import vm from "node:vm";

const source = readFileSync(new URL("./sw.js", import.meta.url), "utf8");
const BASE = "https://maison.test/app/";
const answer = (body, ok = true) => ({ body, ok, clone() { return this; }, text: async () => body });
const key = (r) => new URL(typeof r === "string" ? r : r.url, BASE).href;

/** Le navigateur : ses copies, ses pages, son service worker. `net.version` : ce que sert le serveur. */
function browser() {
  const stores = new Map();
  const net = { version: "v1", fetch: null };
  const caches = {
    open: async (name) => {
      if (!stores.has(name)) stores.set(name, new Map());
      const store = stores.get(name);
      return {
        match: async (r) => store.get(key(r)),
        addAll: async (list) => {
          const files = await Promise.all(list.map(async (r) => [key(r), await fetch(r)]));
          if (files.some(([, f]) => !f.ok)) throw new TypeError("fichier absent");
          for (const [k, f] of files) store.set(k, f);
        },
      };
    },
    keys: async () => [...stores.keys()],
    delete: async (name) => stores.delete(name),
  };
  const fetch = async (r, options) => {
    const url = key(r);
    const signal = r.signal ?? options?.signal;
    if (net.fetch) return Promise.race([net.fetch(url), new Promise((_, no) => { signal?.addEventListener("abort", () => no(new Error("coupé"))); })]);
    if (url.endsWith("sw.js")) return answer(`const BUILD = "${net.version}";`);
    return answer(`${net.version} ${url.slice(BASE.length) || "index.html"}`);
  };
  const b = { stores, net, pages: 1 };
  /** Un service worker de la version servie en ce moment (comme `service_worker()`, net/webapp.rs). */
  b.worker = () => {
    const handlers = {};
    const w = { skipped: false };
    const self = {
      location: { origin: "https://maison.test" }, addEventListener: (type, fn) => { handlers[type] = fn; },
      clients: { claim: async () => {}, matchAll: async () => Array(b.pages).fill({}) }, skipWaiting: async () => { w.skipped = true; },
    };
    const script = source.replace('const BUILD = "source";', `const BUILD = "${net.version}";`);
    assert.notEqual(script, source);
    vm.runInNewContext(script, { self, caches, fetch, URL, AbortController, clearTimeout,
      setTimeout: (fn, ms) => setTimeout(fn, ms / 1000), // 60 s deviennent 60 ms
      Response: { error: () => answer("erreur", false) }, Request: class { constructor(url, options) { this.url = key(url); this.signal = options.signal; } } });
    const run = (type, event = {}) => { let done; handlers[type]({ ...event, waitUntil: (p) => { done = p; } }); return done; };
    w.install = () => run("install");
    w.activate = () => run("activate");
    w.takeOver = () => run("message", { data: { type: "take-over" } });
    w.get = async (path, mode = "no-cors") => {
      let reply;
      handlers.fetch({ request: { url: new URL(path, BASE).href, method: "GET", mode }, respondWith: (p) => { reply = p; } });
      return (await reply).body;
    };
    /** La version de chaque morceau d'une page entière. */
    w.page = async () => [await w.get("", "navigate"), await w.get("app.css"), await w.get("app.js"), await w.get("api.js")].map((body) => body.split(" ")[0]);
    return w;
  };
  return b;
}
const never = () => new Promise(() => {});

test("réseau figé ou absent : l'app s'ouvre entière, sans attendre", async () => {
  const b = browser();
  const w = b.worker();
  await w.install();
  await w.activate();
  for (const fetch of [never, async () => { throw new TypeError("réseau"); }]) {
    b.net.fetch = fetch;
    assert.deepEqual(await w.page(), ["v1", "v1", "v1", "v1"]);
  }
});

test("le serveur change de version : une page déjà ouverte, ou qui s'ouvre, reste entière", async () => {
  const b = browser();
  const old = b.worker();
  await old.install();
  await old.activate();
  assert.equal((await old.get("", "navigate")).split(" ")[0], "v1");
  b.net.version = "v2";
  assert.equal((await old.get("app.js")).split(" ")[0], "v1", "la page commencée se finit dans sa version");
  const next = b.worker();
  await next.install();
  assert.equal(next.skipped, false, "la nouvelle version attend");
  assert.deepEqual(await old.page(), ["v1", "v1", "v1", "v1"], "la copie en service n'a pas bougé");
  await next.takeOver(); // demandé par la page, une fois chargée
  assert.equal(next.skipped, true);
  await next.activate();
  assert.deepEqual(await next.page(), ["v2", "v2", "v2", "v2"]);
  assert.deepEqual([...b.stores.keys()], ["ostal-shell-v35-v2"], "l'ancienne copie est jetée");
});

test("une autre page ouverte : la nouvelle version attend la prochaine ouverture", async () => {
  const b = browser();
  b.pages = 2;
  const w = b.worker();
  await w.install();
  await w.takeOver();
  assert.equal(w.skipped, false);
});

test("le réseau se coupe, ou le serveur change, pendant la copie : elle n'existe pas, l'ancienne sert toujours", async () => {
  const b = browser();
  const old = b.worker();
  await old.install();
  await old.activate();
  b.net.version = "v2";
  const next = b.worker();
  b.net.fetch = async (url) => { if (url.endsWith("temps.js")) throw new TypeError("réseau"); return answer("v2 x"); };
  await assert.rejects(next.install());
  b.net.fetch = async (url) => answer(url.endsWith("sw.js") ? 'const BUILD = "v3";' : "v2 x");
  await assert.rejects(next.install(), /version changée/);
  b.net.fetch = never;
  await assert.rejects(next.install(), /coupé/, "un réseau figé ne bloque pas la mise à jour pour toujours");
  assert.deepEqual([...b.stores.keys()], ["ostal-shell-v35-v1"]);
  assert.deepEqual(await old.page(), ["v1", "v1", "v1", "v1"]);
});

test("un ancien client, avec une copie d'une autre forme : la nouvelle copie ne lui prend rien", async () => {
  const b = browser();
  b.stores.set("ostal-shell-v35", new Map([[`${BASE}app.js`, answer("ancien app.js")], [BASE, answer("ancien index")]]));
  b.net.version = "v2";
  const w = b.worker();
  await w.install();
  assert.equal(b.stores.get("ostal-shell-v35").size, 2, "la copie de l'ancien service worker est intacte tant qu'il sert");
  await w.activate();
  b.net.fetch = never;
  assert.deepEqual(await w.page(), ["v2", "v2", "v2", "v2"]);
  assert.deepEqual([...b.stores.keys()], ["ostal-shell-v35-v2"]);
});

test("la copie a été jetée par le navigateur : tout vient du réseau", async () => {
  const b = browser();
  const w = b.worker();
  await w.install();
  b.stores.clear();
  b.net.version = "v2";
  assert.deepEqual(await w.page(), ["v2", "v2", "v2", "v2"]);
});
