// node --test crates/server/web/faces.test.mjs
import { test } from "node:test";
import assert from "node:assert/strict";

import {
  ON_THE_MAC, assignMenu, contactBody, contactFormReady, disabledOf, contactLine, contactsOf, correctionLabels, questionView, eventTitle, faceNames, groupCaption, mergeTargets, namesFrom,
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

test("le menu « C'est… » propose les contacts, marqués « sans compte »", () => {
  const menu = assignMenu({
    consenting: [{ person: "u1", display_name: "Hamdi" }, { person: "c-0123456789abcdef", display_name: "Marie", contact: true }],
  });
  assert.deepEqual(menu.map((m) => [m.label, m.enabled, m.note]), [["Hamdi", true, ""], ["Marie", true, "sans compte"]]);
  assert.deepEqual(namesFrom({ consenting: [{ person: "c-0123456789abcdef", display_name: "Marie", contact: true }] }), { "c-0123456789abcdef": "Marie" });
});

test("les contacts : l'accord attesté, jamais sans accord ni sans nom", () => {
  assert.equal(contactLine({ agreed_by: "Anna", child: false }), "Accord attesté par Anna");
  assert.equal(contactLine({ agreed_by: "Anna", child: true }), "Accord attesté par Anna · enfant : accord d'un parent");
  assert.equal(contactFormReady({ name: "Marie", agreed: true }), true);
  assert.equal(contactFormReady({ name: "Marie", agreed: false }), false);
  assert.equal(contactFormReady({ name: "Marie" }), false);
  assert.equal(contactFormReady({ name: "   ", agreed: true }), false);
  assert.equal(contactFormReady({ name: "x".repeat(41), agreed: true }), false);
  assert.deepEqual(contactBody({ name: " Marie ", agreed: true }), { display_name: "Marie", agreed: true, child: false, counts_as_house: true });
  assert.deepEqual(contactBody({ name: "Léo", agreed: true, child: true, house: false }), { display_name: "Léo", agreed: true, child: true, counts_as_house: false });
  assert.deepEqual(contactsOf({ contacts: [{ display_name: "Zoé" }, { display_name: "Marie" }] }).map((c) => c.display_name), ["Marie", "Zoé"]);
  assert.deepEqual(contactsOf(null), []);
});

test("la question « Est-ce bien vous ? » : ce qu'elle propose, et ce qu'elle dit quand elle est périmée", () => {
  const now = Date.UTC(2026, 11, 12, 13, 0);
  const event = (faces) => ({ id: "1-1", camera_name: "Entrée", start: now / 1000 - 60, faces });
  // Absent : on peut passer en Présent ; mon visage est au rang 1.
  const live = questionView(event([{ person: null }, { person: "u2" }]), { me: "u2", mode: "absent", now });
  assert.equal(live.canPresent, true);
  assert.equal(live.mineSlot, 1);
  assert.equal(live.gone, false);
  assert.match(live.intro, /reconnu votre visage : Entrée/);
  assert.equal(live.warning, "Une personne inconnue était aussi là.");
  assert.match(live.note, /Rien ne change tant que vous n'appuyez pas/);
  // Vacances aussi ; sans inconnu, pas d'avertissement.
  const holiday = questionView(event([{ person: "u2" }]), { me: "u2", mode: "vacances", now });
  assert.equal(holiday.canPresent, true);
  assert.equal(holiday.warning, "");
  // Périmée : la maison est déjà en Présent (ou en Nuit) : rien n'est proposé.
  for (const mode of ["present", "nuit"]) {
    const stale = questionView(event([{ person: "u2" }]), { me: "u2", mode, now });
    assert.equal(stale.canPresent, false, mode);
    assert.match(stale.note, /la question ne se pose plus/);
  }
  // L'événement a été effacé : l'écran le dit, aucun bouton.
  const gone = questionView(null, { me: "u2", mode: "absent", now });
  assert.equal(gone.gone, true);
  assert.equal(gone.canPresent, false);
  assert.equal(gone.mineSlot, null);
  assert.match(gone.intro, /n'existe plus/);
  // Mon visage n'y est plus (déjà corrigé) : pas de « Ce n'est pas moi ».
  const corrected = questionView(event([{ person: null }]), { me: "u2", mode: "absent", now });
  assert.equal(corrected.mineSlot, null);
  assert.match(corrected.intro, /n'est plus sur ce passage/);
  // Sans compte connu (serveur ancien) : aucun visage n'est « le mien ».
  assert.equal(questionView(event([{ person: "u2" }]), { me: "", mode: "absent", now }).mineSlot, null);
});

test("les comptes désactivés : triés par nom, vides sans la liste", () => {
  assert.deepEqual(disabledOf({ disabled: [{ display_name: "Zoé" }, { display_name: "Léo" }] }).map((p) => p.display_name), ["Léo", "Zoé"]);
  assert.deepEqual(disabledOf(null), []);
  assert.deepEqual(disabledOf({}), []);
});
