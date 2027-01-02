// Une réponse demandée par un compte et arrivée après un changement de compte ne doit rien laisser au suivant.
// app.js ne s'importe pas sans navigateur : ses fonctions sont lues dans le fichier et jouées avec de faux voisins.
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const source = readFileSync(new URL("./app.js", import.meta.url), "utf8");

/** Joue la fonction `name` d'app.js ; un nom absent de `world` devient une fonction sans effet. */
function play(name, world) {
  const found = source.match(new RegExp(`^(?:async )?function ${name}\\(.*?^}$`, "ms"));
  assert.ok(found, `${name} est dans app.js`);
  const scope = new Proxy(world, {
    has: (_, key) => typeof key === "string",
    get: (w, key) => (key === Symbol.unscopables ? undefined : key in w ? w[key] : key in globalThis ? globalThis[key] : () => {}),
  });
  return new Function("scope", `with (scope) { return (${found[0]}); }`)(scope);
}

/** Un monde où la réponse n'arrive que sur ordre, et où la session peut changer entre-temps. */
function makeWorld() {
  const w = { session: 1, waiting: [] };
  const ask = () => new Promise((resolve, reject) => w.waiting.push({ resolve, reject }));
  Object.assign(w, {
    api: { request: ask, sessionNumber: () => w.session, hasToken: () => true, rememberPublicOrigin: (o) => { w.origin = o; } },
    state: { requests: [], tokens: null, presence: null, weather: null, energy: null, phones: null },
    requestUi: { busy: new Set(), error: new Map(), timer: null, guard: { held: () => false, hold() {} } },
    connUi: { list: null, error: "" }, extUi: { list: null, error: "" }, energyUi: {}, energyAt: 0,
    pick: { phones: null, error: "", choice: "a", busy: false },
    pushUi: { status: null, mine: null, error: "", message: "", busy: false },
    widgetsUi: { tokens: null, links: null, error: "", message: "", busy: "", open: true },
    agents: { requestCards: (v) => v, refreshDelay: () => 0, isMissingRoute: () => true, decisionError: () => "refus" },
    presence: { isMissingRoute: () => true, listWithMine: () => ["a"], chooseError: () => "refus" },
    en: { isMissingRoute: () => true }, ext: { isMissingRoute: () => true, errorText: () => "panne" },
    push: { pushSupport: () => ({ ok: false }) },
    prepareShortcuts: ask, reasonOf: () => "panne", askConfirm: async () => true, tokenHere: () => false,
    document: { hidden: false }, location: { origin: "https://maison.test" },
    clearTimeout() {}, setTimeout: () => { w.timers = (w.timers ?? 0) + 1; return 1; },
  });
  return w;
}
const seen = (w) => JSON.stringify([w.state, w.connUi, w.extUi, w.pick.phones, w.pick.error, w.pushUi.status, w.pushUi.mine, w.pushUi.error,
  w.widgetsUi.tokens, w.widgetsUi.links, w.widgetsUi.error, [...w.requestUi.error], w.origin ?? null, w.timers ?? 0]);
const settle = () => new Promise((done) => setImmediate(done));

const view = { connections: ["X"], extensions: ["X"], public_origin: "X", subscriptions: [] };
const LOADERS = {
  loadRequests: [], loadConnections: [], loadPushState: [], loadTokens: [], refreshTokens: [], loadPresence: [], loadWeather: [],
  loadEnergy: [true], loadPhones: [], loadExtensions: [], confirmPhonePick: [], installShortcuts: [], decideRequest: ["7", "approve"],
};

for (const [name, args] of Object.entries(LOADERS)) {
  test(`${name} : la réponse d'une session fermée est ignorée, réussie ou refusée`, async () => {
    for (const end of ["resolve", "reject"]) {
      const w = makeWorld();
      const done = play(name, w)(...args);
      await settle();
      assert.equal(w.waiting.length, 1, "la demande est partie");
      w.session = 2;
      const before = seen(w);
      w.waiting[0][end](end === "resolve" ? view : { status: 404 });
      await done;
      assert.equal(seen(w), before, end);
    }
  });
}

test("dans la même session, les réponses sont bien gardées", async () => {
  for (const name of ["loadRequests", "loadConnections", "loadPushState", "loadTokens", "refreshTokens", "loadPresence", "loadWeather", "loadEnergy", "loadPhones", "loadExtensions", "confirmPhonePick"]) {
    const w = makeWorld();
    const done = play(name, w)(...LOADERS[name]);
    await settle();
    const before = seen(w);
    w.waiting[0].resolve(view);
    await done;
    assert.notEqual(seen(w), before, name);
  }
});

test("l'écran de connexion oublie les automatismes du compte précédent", () => {
  const body = source.match(/^function showLogin\(.*?^}$/ms)[0];
  assert.match(body, /state\.rules = null;/);
  assert.match(body, /state\.ruleRuns = \[\];/);
});
