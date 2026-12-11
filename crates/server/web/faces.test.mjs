// node --test crates/server/web/faces.test.mjs
import { test } from "node:test";
import assert from "node:assert/strict";

import {
  ON_THE_MAC, assignMenu, correctionLabels, eventTitle, faceNames, groupCaption, mergeTargets, namesFrom,
  personCaption, photosText, splitGroups, statusNote, statusValue,
} from "./faces.js";

const names = { u1: "Hamdi", u2: "Anna" };

test("l'état : éteinte, moteur indisponible, active, et où se règle l'interrupteur", () => {
  assert.equal(statusValue(null), "");
  assert.equal(statusValue({ enabled: false }), "Éteinte");
  assert.equal(statusValue({ enabled: true, available: false }), "Moteur indisponible");
  assert.equal(statusValue({ enabled: true, available: true }), "Active");
  assert.match(statusNote({ enabled: false }), /éteinte.*Ostal Server, sur le Mac\.$/);
  assert.match(statusNote({ enabled: true, available: false, engine: "moteur indisponible" }), /pas prêt : rien ne tourne\. La reconnaissance/);
  assert.match(
    statusNote({ enabled: true, available: false, engine: "moteur indisponible : face-detector.onnx refusé" }),
    /\(face-detector\.onnx refusé\)/,
  );
  assert.match(statusNote({ enabled: true, available: true, engine: "YuNet + SFace, CPU" }), /active \(YuNet \+ SFace, CPU\)/);
  assert.ok(statusNote({ enabled: false }).includes(ON_THE_MAC));
});

test("les photos au singulier et au pluriel", () => {
  assert.equal(photosText(0), "0 photo");
  assert.equal(photosText(1), "1 photo");
  assert.equal(photosText(14), "14 photos");
  assert.equal(personCaption({ count: 3 }), "3 photos");
  assert.equal(personCaption({}), "0 photo");
});

test("les groupes à nommer : les plus récents d'abord, les ignorés à part", () => {
  const groups = [
    { id: "a", count: 3, last_seen: 100, ignored: false },
    { id: "b", count: 9, last_seen: 300, ignored: false },
    { id: "c", count: 5, last_seen: 300, ignored: false },
    { id: "d", count: 2, last_seen: 400, ignored: true },
  ];
  const { pending, ignored } = splitGroups(groups);
  assert.deepEqual(pending.map((g) => g.id), ["b", "c", "a"], "même date : le plus fourni d'abord");
  assert.deepEqual(ignored.map((g) => g.id), ["d"]);
  assert.deepEqual(splitGroups(undefined), { pending: [], ignored: [] });
  assert.equal(groups[0].id, "a", "la liste d'origine n'est pas modifiée");
  assert.deepEqual(mergeTargets(groups, "b").map((g) => g.id), ["c", "a"], "ni lui-même ni un ignoré");
});

test("la ligne d'un groupe : photos, caméras, dernière vue", () => {
  const now = new Date(2026, 11, 9, 15, 0).getTime();
  const seen = new Date(2026, 11, 8, 9, 12).getTime() / 1000;
  const camera = (id) => ({ 7: "Entrée", 8: "Garage" })[id] ?? null;
  assert.equal(groupCaption({ count: 14, cameras: ["7", "8"], last_seen: seen }, camera, now), "14 photos · Entrée, Garage · vu hier 09:12");
  assert.equal(groupCaption({ count: 1, cameras: ["99"], last_seen: seen }, camera, now), "1 photo · vu hier 09:12", "caméra inconnue : omise");
  assert.equal(groupCaption({ count: 2 }, camera, now), "2 photos");
});

test("le menu « C'est… » : les comptes qui ont accepté, puis les autres grisés", () => {
  const menu = assignMenu({
    consenting: [{ person: "u2", display_name: "Anna" }, { person: "u1", display_name: "Hamdi" }],
    without_consent: [{ person: "u3", display_name: "Léa" }],
  });
  assert.deepEqual(menu.map((m) => [m.label, m.enabled, m.note]), [
    ["Anna", true, ""],
    ["Hamdi", true, ""],
    ["Léa", false, "pas d'accord donné"],
  ]);
  assert.deepEqual(assignMenu(null), []);
  assert.deepEqual(assignMenu({}), []);
});

test("les noms des comptes, d'où qu'ils viennent", () => {
  const found = namesFrom({
    people: [{ person: "u1", display_name: "Hamdi" }],
    consenting: [{ person: "u2", display_name: "Anna" }],
    without_consent: [{ person: "u3", display_name: "Léa" }],
  });
  assert.deepEqual(found, { u1: "Hamdi", u2: "Anna", u3: "Léa" });
  assert.deepEqual(namesFrom(null), {});
});

test("le titre d'un événement avec des visages", () => {
  const ev = (faces) => ({ classes: ["personne"], faces });
  assert.equal(eventTitle(ev([{ person: "u2", score: 0.6 }]), names), "Personne · Anna");
  assert.equal(eventTitle(ev([{ person: "u1", score: 0.6 }, { person: null, score: 0.1 }]), names), "Personnes · Hamdi, Inconnu");
  assert.equal(eventTitle(ev([{ person: null, score: 0.1 }]), names), "Personne · Inconnu");
  assert.equal(eventTitle(ev([{ person: "u1" }, { person: "u1" }]), names), "Personne · Hamdi", "un même nom une seule fois");
  assert.equal(eventTitle(ev([]), names), null);
  assert.equal(eventTitle({ classes: ["personne"] }, names), null);
  assert.equal(eventTitle(ev([{ person: "zz", score: 1 }]), names), "Personne · Quelqu'un", "compte inconnu ou effacé");
  assert.deepEqual(faceNames(ev([{ person: "u1" }, { person: null }]), names), ["Hamdi", "Inconnu"]);
});

test("les boutons de correction d'un visage", () => {
  assert.deepEqual(correctionLabels({ person: "u2" }, names), { not: "Ce n'est pas Anna", pick: "C'est…" });
  assert.deepEqual(correctionLabels({ person: null }, names), { not: null, pick: "C'est…" });
});
