// Essai à la main (non embarqué dans le serveur) : node crates/server/web/mode.test.mjs
// Le mode de la maison : valeurs, libellés, et caméras éteintes selon le mode.
import assert from "node:assert/strict";
import { CAMERA_WORDS_NOTE, DEFAULT_MODE, LOST_MODE_NOTE, MODES, cameraBehavior, cameraOff, effect, isMode, modeChangeNotice, modeLabel, offText, sourceLabel, whenToUse } from "./mode.js";

// Les quatre modes du serveur, dans l'ordre, avec des libellés français.
assert.deepEqual(MODES.map((m) => m.id), ["present", "absent", "nuit", "vacances"]);
assert.deepEqual(MODES.map((m) => m.label), ["Présent", "Absent", "Nuit", "Vacances"]);
assert.equal(DEFAULT_MODE, "present");
assert.ok(MODES.every((m) => isMode(m.id)));
assert.equal(isMode("dehors"), false);
assert.equal(isMode(undefined), false);

// Un mode inconnu (serveur plus récent) se lit comme « Présent » plutôt que de casser l'écran.
assert.equal(modeLabel("nuit"), "Nuit");
assert.equal(modeLabel("inconnu"), "Présent");
assert.equal(modeLabel(undefined), "Présent");

// Caméras : le tableau du serveur décide ; sans tableau (serveur plus ancien), elle diffuse.
const salon = { id: "1", modes: { present: "eteinte", absent: "surveillance", nuit: "eteinte", vacances: "surveillance" } };
assert.equal(cameraBehavior(salon, "present"), "eteinte");
assert.equal(cameraOff(salon, "present"), true);
assert.equal(cameraOff(salon, "absent"), false);
assert.equal(cameraOff(salon, "nuit"), true);
assert.equal(cameraOff({ id: "2" }, "present"), false);
assert.equal(cameraOff(undefined, "present"), false);
assert.equal(cameraBehavior({ modes: {} }, "present"), "diffusion");
assert.equal(offText("nuit"), "Arrêtée en mode Nuit");

// D'où vient un changement de mode : chaque source a ses mots ; un ancien serveur n'en dit rien.
assert.equal(sourceLabel({ kind: "shortcut" }), "raccourci iPhone");
assert.equal(sourceLabel({ kind: "web" }), "app web");
assert.equal(sourceLabel({ kind: "desktop" }), "app de bureau");
assert.equal(sourceLabel({ kind: "server_app" }), "fenêtre du serveur");
assert.equal(sourceLabel({ kind: "rule", name: "Nuit à 23 h" }), "automatisme « Nuit à 23 h »");
assert.equal(sourceLabel({ kind: "rule" }), "automatisme");
assert.equal(sourceLabel({ kind: "widget" }), "widget iPhone");
assert.equal(sourceLabel({ kind: "presence" }), "présence (Wi-Fi)");
assert.equal(sourceLabel({ kind: "agent" }), "agent d'IA");
assert.equal(modeChangeNotice("vacances", { kind: "agent" }, null), "Mode Vacances · agent d'IA");
assert.equal(sourceLabel({ kind: "other" }), "autre");
assert.equal(sourceLabel({ kind: "montre" }), "");
assert.equal(sourceLabel(undefined), "");
// La notification : brève, et pas pour le changement que cette app vient de demander.
assert.equal(modeChangeNotice("absent", { kind: "shortcut" }, null), "Mode Absent · raccourci iPhone");
assert.equal(modeChangeNotice("nuit", { kind: "rule", name: "Nuit à 23 h" }, null), "Mode Nuit · automatisme « Nuit à 23 h »");
assert.equal(modeChangeNotice("nuit", undefined, null), "Mode Nuit");
assert.equal(modeChangeNotice("nuit", { kind: "web" }, "nuit"), null);
assert.equal(modeChangeNotice("nuit", undefined, "nuit"), null);
assert.equal(modeChangeNotice("nuit", { kind: "web" }, null), "Mode Nuit · app web", "une autre app web");
assert.equal(modeChangeNotice("nuit", { kind: "desktop" }, "nuit"), "Mode Nuit · app de bureau");
assert.equal(modeChangeNotice("dehors", { kind: "web" }, null), null);

// L'effet d'un mode : jumelle de HomeMode::effect (protocol/mode.rs), les mêmes phrases.
assert.equal(effect("present"), "Caméras intérieures arrêtées, extérieures en direct.");
assert.equal(effect("absent"), "Toutes les caméras en surveillance.");
assert.equal(effect("nuit"), "Caméras intérieures arrêtées, extérieures en surveillance.");
assert.equal(effect("vacances"), "Toutes les caméras en surveillance.");
assert.equal(effect("inconnu"), effect("present"), "un mode inconnu se lit comme Présent");

// La feuille dit, avant le choix, à quoi sert chaque mode : Absent et Vacances ne se confondent pas.
assert.equal(new Set(MODES.map((m) => whenToUse(m.id))).size, 4, "quatre phrases différentes");
assert.match(whenToUse("absent"), /journée/);
assert.match(whenToUse("vacances"), /plusieurs jours/);
assert.ok(MODES.every((m) => !/éteinte|diffusion/i.test(effect(m.id))), "les mots du lexique : arrêtée, en direct, en surveillance");
assert.match(CAMERA_WORDS_NOTE, /En direct.*En surveillance/);

console.log("mode.test.mjs : ok");

// Liaison perdue : la feuille du mode se lit, elle ne se change pas.
assert.equal(LOST_MODE_NOTE, "Modifiable quand la maison répond.");
// La phrase de l'effet d'un mode reste la jumelle de HomeMode::effect (protocol/mode.rs) : on ne la change pas d'un seul côté.
assert.equal(effect("present"), "Caméras intérieures arrêtées, extérieures en direct.");
