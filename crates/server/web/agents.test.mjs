// node --test crates/server/web/agents.test.mjs
import { test } from "node:test";
import assert from "node:assert/strict";

import { GUARD_MS, createGuard, decisionError, expiryText, isMissingRoute, ofAgent, refreshDelay, remainingText, requestCards, rulesText, titleOf } from "./agents.js";

const ID = "0123456789abcdef0123456789abcdef";
const card = (extra = {}) => ({ id: ID, agent: "Claude Code", text: "Mettre la maison en mode Vacances.", details: ["Le mode Vacances dit que la maison est vide."], rules: [], created: 100, expires: 400, ...extra });

test("le temps qui reste, en toutes lettres", () => {
  assert.equal(remainingText(400, 100), "5 min");
  assert.equal(remainingText(400, 148), "4 min 12 s");
  assert.equal(remainingText(400, 355), "45 s");
  assert.equal(remainingText(400, 399.2), "1 s");
  assert.equal(remainingText(400, 400), "expirée");
  assert.equal(remainingText(400, 500), "expirée");
  assert.equal(remainingText(undefined, 0), "expirée");
  assert.equal(remainingText("n'importe quoi", 0), "expirée");
});

test("le délai porte son libellé", () => {
  assert.equal(expiryText(400, 124), "Expire dans 4 min 36 s");
  assert.equal(expiryText(400, 400), "Expirée");
});

/** La garde, et une horloge qu'on avance. `y` : la place des cartes ; `scrolls` : [position, position la plus basse]. */
function guarded(ids, scrolls = [[0, 0]]) {
  const g = { t: 0, scrolls, cards: ids.map((id, i) => [id, 300 + 200 * i]) };
  const guard = createGuard(() => g.t);
  g.held = () => guard.held();
  g.hold = () => guard.hold();
  g.place = () => guard.place({ key: g.cards.map(([id]) => id).join(), cards: g.cards, scrolls: g.scrolls });
  return g;
}

test("une carte arrive, part ou est décidée : toutes sont gardées 1 s", () => {
  const g = guarded(["a", "b", "c"]);
  assert.equal(g.held(), true, "jamais posées");
  assert.equal(g.place(), GUARD_MS);
  g.t = 1000;
  assert.equal(g.held(), false);
  g.hold(); // « b » est autorisée
  assert.equal(g.held(), true, "dès la décision");
  g.t = 1900;
  g.cards = [["a", 300], ["c", 500]]; // « a » n'a pas bougé dans la page : gardée quand même
  assert.equal(g.place(), GUARD_MS);
  g.t = 2400;
  assert.equal(g.place(), 500, "rien n'a changé : la garde ne repart pas de zéro");
  g.t = 2900;
  assert.equal(g.held(), false);
  g.cards = [...g.cards, ["d", 700]];
  g.place();
  assert.equal(g.held(), true, "une nouvelle demande");
});

test("les cartes qui bougent à l'écran sont gardées ; un défilement de la personne ne gêne jamais", () => {
  const g = guarded(["a", "b"], [[400, 400], [0, 900]]);
  g.place();
  g.t = 1000;
  g.scrolls = [[150, 400], [0, 900]];
  assert.equal(g.place(), 0, "la personne remonte");
  g.scrolls = [[400, 400], [0, 900]];
  assert.equal(g.place(), 0, "puis redescend tout en bas");
  g.scrolls = [[250, 250], [0, 900]];
  assert.equal(g.place(), GUARD_MS, "la zone est devenue plus courte : son défilement est ramené");
  g.t = 2000;
  g.scrolls = [[250, 250], [0, 850]];
  assert.equal(g.place(), 0, "autre chose raccourcit, sans rien bouger à l'écran");
  g.cards = g.cards.map(([id, y]) => [id, y + 60]);
  assert.equal(g.place(), GUARD_MS, "une ligne est apparue au-dessus");
});

test("les cartes : seulement des demandes bien formées et vivantes, les plus anciennes d'abord", () => {
  const response = {
    requests: [
      card({ id: "b".repeat(32), created: 300, expires: 700 }),
      card({ created: 200 }),
      card({ id: "pas-un-id" }),
      card({ id: "A".repeat(32) }),
      card({ id: "c".repeat(32), expires: 50 }),
      card({ id: "d".repeat(32), expires: "bientôt" }),
      null,
      "texte",
    ],
  };
  assert.deepEqual(requestCards(response, 100).map((c) => c.id), [ID, "b".repeat(32)]);
  assert.deepEqual(requestCards({}, 0), []);
  assert.deepEqual(requestCards(null, 0), []);
  assert.deepEqual(requestCards({ requests: "x" }, 0), []);
});

test("le texte venu du serveur est ramené à du texte court, jamais interprété", () => {
  const [c] = requestCards({ requests: [card({ agent: "<img src=x onerror=alert(1)>", text: "x".repeat(1000), details: ["ok", 3, null, "<b>"], rules: new Array(20).fill("r") })] }, 0);
  assert.equal(c.agent, "<img src=x onerror=alert(1)>", "gardé tel quel : l'app l'affiche avec textContent");
  assert.equal(c.text, `${"x".repeat(299)}…`, "la coupure se voit");
  assert.deepEqual(c.details, ["ok", "<b>"]);
  assert.equal(c.rules.length, 8);
  assert.equal(c.rulesCount, 20);
  assert.match(rulesText(c.rules, c.rulesCount), /partir 20 automatismes : .* et 12 autres\.$/);
  const [anonymous] = requestCards({ requests: [card({ agent: 5 })] }, 0);
  assert.equal(anonymous.agent, "Un agent d'IA");
  assert.equal(titleOf(anonymous), "Un agent d'IA demande");
  assert.equal(titleOf({ agent: "Claude Code" }), "Claude Code demande");
  assert.equal(ofAgent(anonymous), "d'un agent d'IA");
  assert.equal(ofAgent({ agent: "Claude Code" }), "de Claude Code");
});

test("les automatismes qui partiraient", () => {
  assert.equal(rulesText([]), "");
  assert.equal(rulesText(["Nuit"]), "Elle ferait partir l'automatisme « Nuit ».");
  assert.equal(rulesText(["A", "B"]), "Elle ferait partir 2 automatismes : « A », « B ».");
});

test("les erreurs de réponse", () => {
  assert.match(decisionError({ status: 404 }), /n'existe plus/);
  assert.match(decisionError({ status: 400 }), /n'est plus à valider/);
  assert.match(decisionError({ status: 403 }), /pas le droit/);
  assert.match(decisionError({ status: 0 }), /ne répond pas/);
  assert.match(decisionError({ status: 500 }), /Impossible/);
  assert.match(decisionError(undefined), /Impossible/);
});

test("un serveur plus ancien : pas de route, rien à montrer", () => {
  assert.equal(isMissingRoute({ status: 404 }), true);
  assert.equal(isMissingRoute({ status: 405 }), true);
  assert.equal(isMissingRoute({ status: 500 }), false);
  assert.equal(isMissingRoute(null), false);
});

test("le rythme de relecture", () => {
  assert.equal(refreshDelay([]), 20_000);
  assert.equal(refreshDelay([card()]), 5_000);
});
