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
});

test("un échec se dit en une phrase simple, jamais avec le texte technique du serveur", () => {
  const why = (detail) => runOutcome({ ok: false, detail }).why;
  const volet = "«\u00a0Volet\u00a0»";
  // Les messages tels que le serveur les écrit (automation.rs, matter/mod.rs, cover_reply.rs, extensions/somfy.rs).
  for (const [detail, text] of [
    ["Lampe : allumer ; échec : Volet : ouvrir à 20 %: appareil non connecté pour l'instant", `${volet} ne répond plus`],
    ["échec : Volet : fermer: pas de réponse à la commande", `${volet} n'a pas répondu`],
    ["échec : Volet : fermer: commande refusée par l'appareil (statut 0x81)", `${volet} a refusé l'ordre`],
    ["échec : 00000000000003E7 : éteindre: appareil inconnu", "un de ses appareils n'existe plus"],
    ["échec : Volet : allumer: cet appareil ne se commande pas (pas de cluster On/Off)", `${volet} ne peut pas faire cela`],
    ["échec : Volet : fermer : Somfy ne répond pas, même au second essai", "Somfy n'a pas répondu"],
    ["échec : Volet : fermer : resté trop longtemps en attente", `l'ordre à ${volet} n'est pas parti`],
    ["échec : Volet : fermer: réponse de commande illisible: tlv 0x15", `l'ordre à ${volet} a échoué`],
    ["échec : 00000000000003E7 : éteindre: tlv 0x15", "l'ordre à un appareil a échoué"],
    ["échec : webhook: réponse HTTP 500", "l'adresse web a refusé (code 500)"],
    ["échec : webhook: adresse invalide (http:// ou https:// attendu, sans espace)", "l'adresse web ou son texte n'est pas valable"],
    ["échec : webhook: caractère interdit dans l'adresse ou le corps", "l'adresse web ou son texte n'est pas valable"],
    ["échec : os error 35", "une action a échoué"],
    // Le second essai (`retry_orders`, `Job::give_up`) : la cause est entre parenthèses.
    ["échec : Volet : fermer (appareil non connecté pour l'instant, même au second essai)", `${volet} ne répond plus`],
    ["Lampe : allumer (au second essai) ; échec : Volet : ouvrir à 20 % (pas de réponse à la commande, même au second essai)", `${volet} n'a pas répondu`],
    ["échec : Volet : fermer (commande refusée par l'appareil (statut 0x81), même au second essai)", `${volet} a refusé l'ordre`],
    ["échec : Volet : fermer (appareil non connecté pour l'instant, pas de nouvel essai : il n'est pas revenu à temps)", `${volet} ne répond plus`],
    ["échec : Volet : fermer (tlv 0x15, pas de nouvel essai : la maison a changé de mode)", `l'ordre à ${volet} a échoué`],
    ["échec : Volet (salon) : fermer (appareil non connecté pour l'instant, même au second essai)", "«\u00a0Volet (salon)\u00a0» ne répond plus"],
    // Un volet Somfy (`extension_cover`, extensions/somfy.rs).
    ["échec : Volet : fermer : Somfy ne répond pas, pas de nouvel essai : un ordre plus récent a été donné", "Somfy n'a pas répondu"],
    ["échec : Volet : fermer : Somfy refuse l'ordre pour ce volet, même au second essai", `Somfy a refusé l'ordre à ${volet}`],
    ["échec : Volet : fermer : Somfy reçoit trop de demandes, même au second essai", "Somfy a reçu trop de demandes"],
    ["échec : Volet : arrêter : ce volet Somfy (RTS) ne sait qu'ouvrir et fermer", `${volet} ne peut pas faire cela`],
    ["échec : Volet : fermer : ordre abandonné, remplacé ou extension arrêtée", `l'ordre à ${volet} n'est pas parti`],
    ["échec : Volet : fermer : pas de réponse de l'extension à temps", "Somfy n'a pas répondu"],
    ["échec : mode Absent non changé : pas de réponse à temps", "la maison n'est pas passée en mode Absent"],
    ["échec : action inconnue de ce serveur", "le serveur ne connaît pas une de ses actions"],
    ["attente 60 s ; suite abandonnée : Ostal Server s'est arrêté pendant ses dernières actions", "le Mac ou Ostal Server s'est arrêté avant la fin"],
    ["attente 60 s (prolongée) ; suite abandonnée : le Mac ou Ostal Server était arrêté, et l'heure est passée depuis 42 min", "le Mac ou Ostal Server s'est arrêté avant la fin"],
    ["refusé : une règle déclenchée par un visage ne peut pas changer le mode de la maison", "un automatisme déclenché par un visage n'a pas le droit de faire cela"],
    // Le nom d'un appareil n'est pas une cause.
    ["échec : Lampe en attente : allumer: tlv 0x15", "l'ordre à «\u00a0Lampe en attente\u00a0» a échoué"],
  ]) assert.equal(why(detail), text, detail);
  assert.equal(runOutcome({ ok: true, detail: "arrêtée : xyz 0x12" }).why, "la suite n'était plus voulue");
});

test("une règle manquée, relancée ou refaite au second essai (automation/runs.rs)", () => {
  const out = (ok, detail) => { const { outcome, why } = runOutcome({ ok, detail }); return [outcome, why]; };
  assert.deepEqual(out(false, "pas exécutée à 07:05 : le Mac ou Ostal Server était arrêté"), ["missed", "le Mac ou Ostal Server était arrêté à cette heure-là"]);
  assert.deepEqual(out(false, "ignorée : la règle est encore occupée par ses exécutions d'avant"), ["missed", "il n'avait pas fini ses exécutions d'avant"]);
  assert.deepEqual(out(true, "Lampe : allumer ; relancée pendant l'attente : le minuteur repart de zéro"), ["restarted", ""]);
  assert.deepEqual(out(true, "remplacée par un déclenchement plus récent"), ["restarted", ""]);
  assert.deepEqual(out(true, "horaire de 07:05 rattrapé ; Volet : fermer (au second essai) ; Lampe : inverser (déjà fait) ; Prise : éteindre (déjà dans cet état)"), ["ok", ""]);
  assert.deepEqual(out(true, "aucune action"), ["ok", ""]);
  const row = (ok, detail) => { const r = ruleRow(rule(onOpen), [{ rule_id: "1", at: 0, ok, detail }], house); return [r.last.replace(/^.*?\d\d:\d\d, /, ""), r.lastTone]; };
  assert.deepEqual(row(false, "pas exécutée à 07:05 : le Mac ou Ostal Server était arrêté"), ["manquée : le Mac ou Ostal Server était arrêté à cette heure-là", "error"]);
  assert.deepEqual(row(true, "relancée pendant l'attente : le minuteur repart de zéro"), ["remplacée par un départ plus récent", ""]);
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

test("la caméra d'une règle : muette, arrêtée ou seulement en direct, elle ne déclenche rien", () => {
  const cam = (id, name, present, state = "online") => ({ id, name, status: { state }, modes: { present, absent: "surveillance" } });
  const b = (camera_id, list, mode = "present") => { const r = blockers(rule({ type: "Detection", camera_id }), { devices, cameras: list, mode }); return [r.broken, r.waiting]; };
  const entree = "«\u00a0Entrée\u00a0»";
  assert.deepEqual(b("a", [cam("a", "Entrée", "surveillance")]), [[], []]);
  assert.deepEqual(b("a", [cam("a", "Entrée", "surveillance", "unreachable")]), [[`${entree} ne répond plus`], []]);
  assert.deepEqual(b("a", [cam("a", "Entrée", "eteinte")]), [[], [`${entree} est arrêtée en mode Présent`]]);
  assert.deepEqual(b("a", [cam("a", "Entrée", "diffusion")]), [[], [`${entree} n'est pas en surveillance en mode Présent`]]);
  assert.deepEqual(b("a", [cam("a", "Entrée", "eteinte")], "absent"), [[], []]);
  const both = blockers(rule({ type: "Detection", camera_id: "a" }, [], [{ type: "Mode", is: ["absent"] }]), { devices, cameras: [cam("a", "Entrée", "eteinte")], mode: "present" });
  assert.deepEqual(both.waiting, ["la maison est en mode Présent", `${entree} est arrêtée dans ce mode`]);
  assert.deepEqual(b("a", []), [["sa caméra n'existe plus"], []]);
  // « Une caméra » : il suffit d'une seule en surveillance qui répond.
  assert.deepEqual(b(null, [cam("a", "Entrée", "eteinte"), cam("b", "Jardin", "surveillance")]), [[], []]);
  assert.deepEqual(b(null, [cam("a", "Entrée", "eteinte"), cam("b", "Jardin", "diffusion")]), [[], ["aucune caméra n'est en surveillance en mode Présent"]]);
  assert.deepEqual(b(null, [cam("a", "Entrée", "surveillance", "unreachable"), cam("b", "Jardin", "diffusion")]), [[`${entree} ne répond plus`], []]);
  assert.deepEqual(b("a", [{ id: "a", name: "Entrée", status: { state: "online" } }]), [[], []], "un ancien serveur ne dit pas les modes : on se tait");
});

test("une condition que le déclencheur remplit lui-même ne bloque pas", () => {
  const b = (...a) => { const r = blockers(rule(...a), house); return [r.broken, r.waiting]; };
  const temp = (above, value) => ({ type: "Threshold", node_id: "7", measure: "Temperature", above, value });
  assert.deepEqual(b({ type: "Mode", to: "nuit" }, [], [{ type: "Mode", is: ["nuit"] }]), [[], []]);
  assert.deepEqual(b(onOpen, [], [{ type: "Contact", node_id: "6", open: true }]), [[], []]);
  assert.deepEqual(b({ type: "Switch", node_id: "1", on: false }, [], [{ type: "Switch", node_id: "1", on: false }]), [[], []]);
  assert.deepEqual(b(temp(true, 26), [], [temp(true, 20)]), [[], []], "au-dessus de 26, on est au-dessus de 20");
  assert.deepEqual(b(temp(true, 26), [], [temp(true, 28)]), [[], []], "la valeur de maintenant ne dit rien de celle du départ");
  assert.deepEqual(b({ type: "Unreachable", node_id: "8", for_s: 60 }, [], [{ type: "Contact", node_id: "8", open: true }]), [[], []]);
  // Jamais remplie : c'est à corriger, pas à attendre.
  assert.deepEqual(b({ type: "Mode", to: "nuit" }, [], [{ type: "Mode", is: ["absent"] }]), [["son déclencheur et sa condition se contredisent (en mode Absent)"], []]);
  assert.equal(b(temp(true, 26), [], [temp(false, 20)])[0].length, 1);
  // Un autre appareil : la condition compte toujours.
  assert.equal(b({ type: "Mode", to: "nuit" }, [], [{ type: "Contact", node_id: "6", open: true }])[1].length, 1);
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
