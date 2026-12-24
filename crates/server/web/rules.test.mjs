// Automatismes en lecture seule : les phrases, la dernière exécution, ce qui bloque en ce moment.
//   node --test crates/server/web/rules.test.mjs
import assert from "node:assert/strict";
import fs from "node:fs";
import { test } from "node:test";
import { blockers, daysText, lastRun, namesOf, ruleRow, ruleSentence, rulesValue, runOutcome } from "./rules.js";

const dev = (id, name, latest = {}, state = "online") => [id, { id, info: { name }, status: { state }, latest: Object.fromEntries(Object.entries(latest).map(([k, value]) => [k, { value, at: 0 }])) }];
const devices = new Map([dev("1", "Plafonnier", { on_off: 1 }), dev("3", "Volet"), dev("6", "Porte", { open: 0 }), dev("7", "Thermomètre", { temperature: 19.3 }), dev("8", "Capteur du garage", {}, "unreachable")]);
const cameras = [{ id: "18446744039349813249", name: "Entrée" }];
const names = namesOf(devices, cameras);
const house = { devices, cameras, mode: "present" };
const all = Array(7).fill(true);
const rule = (trigger, actions = [], conditions = [], extra = {}) => ({ id: "1", name: "R", enabled: true, trigger, actions, conditions, ...extra });
const onOpen = { type: "Contact", node_id: "6", open: true };

test("une phrase par règle, avec les noms de la maison", () => {
  assert.equal(
    ruleSentence(rule(onOpen, [{ type: "SetOnOff", node_id: "1", command: "On" }, { type: "Delay", seconds: 600 }, { type: "Notify", title: "", message: "" }], [{ type: "TimeBetween", from: [22, 0], to: [7, 0] }, { type: "Mode", is: ["absent", "vacances"] }]), names),
    "Quand «\u00a0Porte\u00a0» s'ouvre, entre 22:00 et 07:00, en mode Absent ou Vacances : allumer «\u00a0Plafonnier\u00a0», attendre 10 min, envoyer une notification.",
  );
  assert.equal(ruleSentence(rule({ type: "Time", hour: 7, minute: 5, days: all }, [{ type: "SetCover", node_id: "3", command: "Open" }, { type: "SetCover", node_id: "3", command: { Position: 20 } }]), names), "À 07:05, tous les jours : ouvrir «\u00a0Volet\u00a0», ouvrir «\u00a0Volet\u00a0» à 20 %.");
  assert.equal(ruleSentence(rule({ type: "Threshold", node_id: "7", measure: "Temperature", above: false, value: 17.5, for_s: 7200 }, [{ type: "SetMode", mode: "nuit" }]), names), "Quand la température passe sous 17,5 °C («\u00a0Thermomètre\u00a0») pendant 2 h : passer en mode Nuit.");
  assert.equal(ruleSentence(rule({ type: "Detection", camera_id: "18446744039349813249", classes: ["personne", "chien"] }), names), "Quand «\u00a0Entrée\u00a0» voit une personne ou un chien : ne rien faire.");
  assert.equal(ruleSentence(rule({ type: "Detection", classes: [], faces: { type: "unknown" } }), names), "Quand une caméra voit quelqu'un d'inconnu : ne rien faire.");
  assert.equal(ruleSentence(rule({ type: "Unreachable", node_id: "99", for_s: 3600 }), names), "Quand un appareil qui n'existe plus ne répond plus depuis 1 h : ne rien faire.");
  assert.match(ruleSentence(rule({ type: "Unknown" }, [{ type: "Unknown" }], [{ type: "Unknown" }]), names), /^Déclencheur inconnu/);
});

test("l'adresse d'un appel web (souvent une clé) n'est jamais montrée", () => {
  const r = rule(onOpen, [{ type: "Webhook", url: "https://example.org/cle-secrete", body: "corps" }]);
  const run = { rule_id: "1", at: 0, ok: false, detail: "échec : webhook: curl: (6) Could not resolve host: cle-secrete.example.org" };
  const row = JSON.stringify(ruleRow(r, [run], house));
  assert.ok(!/cle-secrete|corps|curl/.test(row), row);
  assert.match(row, /l'adresse web n'a pas répondu/);
});

test("les jours en mots", () => {
  assert.equal(daysText(all), "tous les jours");
  assert.equal(daysText([true, true, true, true, true, false, false]), "du lundi au vendredi");
  assert.equal(daysText([false, false, false, false, false, true, true]), "le samedi et le dimanche");
});

test("le résultat d'une exécution : une règle arrêtée pendant son attente n'est pas « réussie »", () => {
  assert.deepEqual(runOutcome({ ok: true, detail: "Volet : fermer" }), { outcome: "ok", why: "" });
  assert.deepEqual(runOutcome({ ok: true, detail: "attente 60 s ; arrêtée : la règle a été modifiée pendant l'attente" }), { outcome: "stopped", why: "l'automatisme a été modifié pendant l'attente" });
  assert.deepEqual(runOutcome({ ok: true, detail: "attente 60 s ; arrêtée : la maison a changé de mode" }), { outcome: "stopped", why: "la maison a changé de mode" });
  assert.deepEqual(runOutcome({ ok: false, detail: "Lampe : allumer ; échec : Volet : fermer : injoignable" }), { outcome: "failed", why: "Volet : fermer : ne répond plus" });
  assert.deepEqual(runOutcome({ ok: false, detail: "échec : webhook: réponse HTTP 500" }), { outcome: "failed", why: "l'adresse web a refusé (code 500)" });
});

test("la dernière exécution est la plus récente de cette règle", () => {
  const runs = [{ rule_id: "1", at: 1 }, { rule_id: "2", at: 2 }, { rule_id: "1", at: 3 }, { rule_id: "2", at: 4 }];
  assert.equal(lastRun("1", runs).at, 3);
  assert.equal(lastRun("9", runs), null);
  assert.equal(ruleRow(rule(onOpen), [], house).last, "Aucune exécution connue depuis le démarrage du serveur");
});

test("ce qui bloque en ce moment : seulement ce qui se prouve", () => {
  const b = (...a) => { const r = blockers(rule(...a), house); return [r.broken, r.waiting]; };
  assert.deepEqual(b(onOpen, [{ type: "SetOnOff", node_id: "1", command: "On" }]), [[], []]);
  assert.deepEqual(b(onOpen, [], [{ type: "Mode", is: ["absent"] }]), [[], ["la maison est en mode Présent"]]);
  assert.deepEqual(b(onOpen, [], [{ type: "Switch", node_id: "1", on: false }]), [[], ["condition non remplie (si «\u00a0Plafonnier\u00a0» est éteint)"]]);
  assert.deepEqual(b(onOpen, [], [{ type: "Switch", node_id: "1", on: true }]), [[], []]);
  assert.deepEqual(b({ type: "Contact", node_id: "8", open: true }), [["«\u00a0Capteur du garage\u00a0» ne répond plus"], []]);
  assert.deepEqual(b({ type: "Unreachable", node_id: "8", for_s: 60 }), [[], []], "un appareil muet est justement ce qu'elle attend");
  assert.deepEqual(b(onOpen, [{ type: "SetOnOff", node_id: "99", command: "On" }]), [["un de ses appareils n'existe plus"], []]);
  assert.deepEqual(b({ type: "Time", hour: 7, minute: 0, days: Array(7).fill(false) }), [["aucun jour choisi"], []]);
  assert.deepEqual(b(onOpen, [], [{ type: "TimeBetween", from: [1, 0], to: [1, 0] }]), [[], []], "l'heure est celle du Mac : on ne la devine pas depuis un téléphone");
  assert.deepEqual(blockers(rule({ type: "Contact", node_id: "99", open: true }, [], [], { enabled: false }), house), { broken: [], waiting: [] }, "inactif : le mot « Inactif » suffit");
});

test("la valeur de la rangée de Réglages", () => {
  assert.equal(rulesValue(null), "");
  assert.equal(rulesValue([]), "Aucun");
  assert.equal(rulesValue([{ enabled: true }, { enabled: false }]), "1 actif");
  assert.equal(rulesValue([{ enabled: false }]), "Aucun actif");
});

test("le module n'emploie ni « injoignable » à l'écran ni la route qui écrit les règles", () => {
  const app = fs.readFileSync(new URL("./app.js", import.meta.url), "utf8");
  assert.ok(!/request\(\s*"(PUT|POST|DELETE)",\s*[`"]\/api\/rules/.test(app), "la page Automatismes est en lecture seule");
});
