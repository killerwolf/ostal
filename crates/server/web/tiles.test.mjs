// Essai à la main (non embarqué dans le serveur) : node crates/server/web/tiles.test.mjs
// La phrase d'état : jumelle de protocol::status (crates/protocol/src/status.rs), mêmes cas, mêmes
// textes, mot pour mot. L'unité de compte est la catégorie, jamais l'appareil.
import assert from "node:assert/strict";
import { ROOMS_KEY, applyRoomOrder, differsFromPlan, loadRoomOrder, moveItem, orderGroups, positionText, saveRoomOrder, ASSUMED_NOTE, NOT_RESPONDING, NETWORK_CAUSE, SERVICE_CAUSE, alertLine, bridgeRows, cutConfirmation, kindOf, needsCutConfirmation, roomModel, sheetModel, sparkline, wholeOutage, droppedTogether, allReachable, clockText, headline, isAssumedCover, isExtensionDevice, roomOf, tileOf, unreachableSince, checkVerdict, nextCheck, statusSummary, summarize, unreachablePhrase } from "./tiles.js";

const names = (...list) => list;
const devices = (...p) => ({ kind: "devices", names: p });
const cameras = (...p) => ({ kind: "cameras", names: p });
const other = (text) => ({ kind: "other", text });

// Aucun point : la maison va bien.
{
  assert.equal(headline(0), "La maison va bien.");
  assert.equal(summarize([], 10).count, 0);
  assert.equal(summarize([], 10).detail, "10 appareils, tous répondent.");
  assert.equal(allReachable(10), "10 appareils, tous répondent.");
  assert.equal(allReachable(1), "1 appareil, il répond.");
  assert.equal(allReachable(0), "Aucun appareil.");
}

// Un point, un appareil.
{
  const s = summarize([devices("Lampe d'Adam")], 10);
  assert.equal(s.title, "Une chose à regarder");
  assert.equal(s.detail, "« Lampe d'Adam » ne répond plus.");
}

// Un point, deux appareils.
{
  const s = summarize([devices("Lampe d'Adam", "Prise TV")], 10);
  assert.equal(s.title, "Une chose à regarder");
  assert.equal(s.detail, "« Lampe d'Adam » et « Prise TV » ne répondent plus.");
}

// Un point, trois appareils ou plus : « et 1 autre », « et 2 autres ».
{
  assert.equal(summarize([devices("Lampe d'Adam", "Prise TV", "Frigo")], 10).detail, "« Lampe d'Adam », « Prise TV » et 1 autre ne répondent plus.");
  const four = summarize([devices("A", "B", "C", "D")], 10);
  assert.equal(four.title, "Une chose à regarder");
  assert.equal(four.detail, "« A », « B » et 2 autres ne répondent plus.");
}

// Un point, des caméras.
{
  const one = summarize([cameras("Jardin")], 10);
  assert.equal(one.title, "Une chose à regarder");
  assert.equal(one.detail, "La caméra « Jardin » ne répond plus.");
  assert.equal(summarize([cameras("Entrée", "Jardin")], 10).detail, "Les caméras « Entrée » et « Jardin » ne répondent plus.");
  assert.equal(summarize([cameras("A", "B", "C")], 10).detail, "Les caméras « A », « B » et 1 autre ne répondent plus.");
}

// Deux points (appareils et caméras) : « Deux choses à regarder », et le détail commence par les
// appareils même quand les caméras sont données avant.
{
  const s = summarize([cameras("Jardin"), devices("Lampe d'Adam", "Prise TV")], 10);
  assert.equal(s.title, "Deux choses à regarder");
  assert.equal(s.detail, "« Lampe d'Adam » et « Prise TV » ne répondent plus.");
}

// Trois points ou plus : le nombre en chiffres, la phrase du premier point (les caméras avant les autres).
{
  const s = summarize([other("L'accès à distance est coupé."), cameras("Jardin"), other("La détection est suspendue par la chaleur.")], 10);
  assert.equal(s.title, "3 choses à regarder");
  assert.equal(s.detail, "La caméra « Jardin » ne répond plus.");
  assert.equal(headline(4), "4 choses à regarder");
  assert.equal(summarize([other("A."), other("B."), other("C.")], 10).detail, "A.");
}

// L'unité de compte est la catégorie : cinq appareils injoignables font un seul point.
{
  const s = summarize([devices("L1", "L2", "P1", "P2", "P3")], 10);
  assert.equal(s.count, 1);
  assert.equal(s.title, "Une chose à regarder");
}

// Un point vide ne compte pas.
{
  const s = summarize([devices(), cameras(), other("  ")], 10);
  assert.equal(s.count, 0);
  assert.equal(s.title, "La maison va bien.");
  assert.equal(s.detail, "10 appareils, tous répondent.");
}
assert.equal(unreachablePhrase([]), "");

// statusSummary : à partir des appareils de l'app (Map) et des caméras du serveur.
{
  const device = (id, name, state, extra = {}) => [id, { id, info: { name, caps: {}, device_types: [], ...extra }, status: { state }, latest: {} }];
  const home = new Map([
    device("1", "Lampe canapé", "online"),
    device("2", "Lampe d'Adam", "unreachable"),
    device("3", "Prise TV", "online"),
    // Un appareil qui se connecte encore n'est pas à regarder.
    device("4", "Sonde salon", "connecting"),
    // Un pont n'entre ni dans le compte ni dans les noms, même injoignable.
    device("9", "Passerelle TaHoma", "unreachable", { device_types: ["Passerelle"] }),
  ]);
  const s = statusSummary(home, []);
  assert.equal(s.title, "Une chose à regarder");
  assert.equal(s.detail, "« Lampe d'Adam » ne répond plus.");
  assert.equal(s.ok, false);
  assert.equal(s.count, 1);

  const fine = new Map([device("1", "Lampe canapé", "online"), device("2", "Prise TV", "online"), device("9", "Passerelle TaHoma", "online", { device_types: ["Passerelle"] })]);
  const ok = statusSummary(fine, [{ name: "Entrée", status: { state: "online" } }]);
  assert.equal(ok.title, "La maison va bien.");
  assert.equal(ok.detail, "2 appareils, tous répondent.", "le pont n'est pas compté");
  assert.equal(ok.ok, true);

  const two = statusSummary(home, [{ name: "Jardin", status: { state: "unreachable" } }, { name: "Entrée", status: { state: "online" } }]);
  assert.equal(two.title, "Deux choses à regarder");
  assert.equal(two.detail, "« Lampe d'Adam » ne répond plus.");
  assert.equal(statusSummary(new Map(), [{ name: "Jardin", status: { state: "unreachable" } }]).detail, "La caméra « Jardin » ne répond plus.");
  assert.equal(statusSummary(new Map(), undefined).detail, "Aucun appareil.");
}

// Panne d'ensemble : tous (ou ≥ 80 % et au moins 3) injoignables en même temps.
{
  const device = (id, name, state, extra = {}) => [id, { id, info: { name, caps: {}, device_types: [], ...extra }, status: { state }, latest: {} }];
  const all = statusSummary(new Map([device("1", "A", "unreachable"), device("2", "B", "unreachable"), device("3", "C", "unreachable")]), []);
  assert.equal(all.title, "Une chose à regarder");
  assert.equal(all.detail, "Tous les appareils ont décroché en même temps : le Mac n'est sans doute plus sur le réseau de la maison (Wi-Fi, IPv6). Vérifiez le Wi-Fi du Mac.");
  assert.equal(all.count, 1);
  const most = new Map(["1", "2", "3", "4"].map((i) => device(i, `L${i}`, "unreachable")));
  most.set("5", device("5", "L5", "online")[1]);
  assert.match(statusSummary(most, []).detail, /^La plupart des appareils ont décroché en même temps/);
  // Deux appareils sur deux : trop peu pour parler du réseau du Mac.
  assert.equal(statusSummary(new Map([device("1", "A", "unreachable"), device("2", "B", "unreachable")]), []).detail, "« A » et « B » ne répondent plus.");
  // 3 sur 5 : sous le seuil, les noms.
  const some = new Map([device("1", "A", "unreachable"), device("2", "B", "unreachable"), device("3", "C", "unreachable"), device("4", "D", "online"), device("5", "E", "online")]);
  assert.equal(statusSummary(some, []).detail, "« A », « B » et 1 autre ne répondent plus.");
  assert.equal(droppedTogether(4, 5), true);
  assert.equal(droppedTogether(3, 5), false);
  assert.equal(droppedTogether(2, 2), false);
  assert.equal(summarize([{ kind: "together", all: true }, cameras("Jardin")], 3).count, 2);
}

// L'heure, sur deux chiffres.
assert.equal(clockText(new Date(2026, 10, 22, 8, 5).getTime()), "08:05");
assert.equal(clockText(new Date(2026, 10, 22, 18, 42).getTime()), "18:42");


// « depuis HH:MM » : d'après last_seen (secondes) ; rien quand le serveur ne sait pas.
{
  const at = new Date(2026, 10, 22, 18, 2).getTime() / 1000;
  assert.equal(unreachableSince({ last_seen: at }, (at + 600) * 1000), "depuis 18:02");
  assert.equal(unreachableSince({ last_seen: null }), null);
  assert.equal(unreachableSince({}), null);
}

// Un volet qui équipe une ouverture est dans la pièce de cette ouverture.
{
  const plan = {
    floors: [{ id: 1, rooms: [{ id: 2, name: "Salon", x: 0, y: 0, w: 4, h: 3 }], items: [{ id: "7", kind: { type: "Decor", symbol: "Window", label: "Baie" }, x: 1, y: 1 }] }],
    shutters: [{ id: "7", node_id: "18446744000695107585" }],
  };
  assert.equal(roomOf(plan, "18446744000695107585").room.name, "Salon");
  assert.equal(roomOf({ ...plan, shutters: [] }, "18446744000695107585"), null);
  assert.equal(roomOf(plan, "42"), null);
}

// La ligne d'alerte de Maison : un appareil, plusieurs, aucun ; les ponts ne comptent pas.
{
  const device = (id, name, state, extra = {}) => [id, { id, info: { name, caps: {}, device_types: [], ...extra }, status: { state }, latest: {} }];
  const none = new Map([device("1", "Salon", "online"), device("2", "Garage", "connecting")]);
  assert.equal(alertLine(none), null, "tout répond : rien (un appareil qui se connecte n'est pas à regarder)");
  const one = new Map([device("1", "Salon", "online"), device("2", "Volet de la chambre", "unreachable")]);
  assert.deepEqual(alertLine(one), { count: 1, ids: ["2"], text: "Volet de la chambre ne répond plus" });
  const two = new Map([device("1", "Garage", "unreachable"), device("2", "Cave", "unreachable"), device("3", "Salon", "online")]);
  const many = alertLine(two);
  assert.equal(many.text, "2 appareils ne répondent plus");
  assert.deepEqual(many.ids, ["2", "1"], "par nom : le premier ouvre sa fiche");
  const bridge = new Map([
    device("9", "Pont", "unreachable", { device_types: ["Passerelle"] }),
    device("1", "Salon", "online"),
  ]);
  assert.equal(alertLine(bridge), null, "un pont n'entre pas dans le compte (comme statusSummary)");
  assert.equal(alertLine(new Map()), null);
  // Un nom qui n'est pas unique dans la maison est précédé de sa pièce.
  const plan = { floors: [{ id: 1, rooms: [{ id: 1, name: "Salon", x: 0, y: 0, w: 4, h: 3 }, { id: 2, name: "Chambre", x: 5, y: 0, w: 4, h: 3 }],
    items: [{ id: "a", kind: { type: "Device", node_id: "1" }, x: 1, y: 1 }, { id: "b", kind: { type: "Device", node_id: "2" }, x: 6, y: 1 }] }] };
  const twins = new Map([device("1", "Volet", "online"), device("2", "Volet", "unreachable")]);
  assert.equal(alertLine(twins, plan).text, "Chambre · Volet ne répond plus");
  assert.equal(alertLine(twins).text, "Volet ne répond plus", "sans plan : pas de pièce à nommer");
  assert.equal(alertLine(new Map([device("1", "Volet", "unreachable")]), plan).text, "Volet ne répond plus", "nom unique : sans pièce");
}

// ---------------------------------------------------------------------------
// Maison (refonte mobile) : la tuile de pièce et la fiche d'appareil.
// ---------------------------------------------------------------------------
const reading = (value) => ({ value });
const mk = (id, name, caps, latest = {}, extra = {}) => [id, {
  id, info: { name, caps, device_types: [], ...(extra.info ?? {}) }, status: { state: extra.state ?? "online" }, last_seen: extra.last_seen ?? null, latest, cover_motion: extra.motion ?? null,
}];
const lamp = (id, name, on) => mk(id, name, { on_off: true }, { on_off: reading(on ? 1 : 0), ...(on ? { power: reading(9) } : {}) }, { info: { device_types: ["Lampe"] } });
const plug = (id, name, on) => mk(id, name, { on_off: true, power: true }, { on_off: reading(on ? 1 : 0), ...(on ? { power: reading(86) } : {}) }, { info: { device_types: ["Prise"] } });
const shutter = (id, name, position, extra) => mk(id, name, { cover: true, cover_position: true }, { position: reading(position) }, extra);
const thermo = (id, name, t, h, extra = {}) => mk(id, name, { temperature: true }, { temperature: reading(t), ...(h != null ? { humidity: reading(h) } : {}), ...(extra.low ? { battery_low: reading(1) } : {}) }, extra);
const door = (id, name, open, extra) => mk(id, name, { contact: true }, { open: reading(open ? 1 : 0) }, extra);
const home = (...list) => new Map(list);

// Le lexique : jamais « injoignable » sur une tuile ; « Ne répond plus » à la place de la valeur.
{
  const d = home(shutter("1", "Volet", 100, { state: "unreachable" })).get("1");
  const t = tileOf(d);
  assert.equal(t.small.text, NOT_RESPONDING);
  assert.equal(NOT_RESPONDING, "Ne répond plus");
  assert.equal(tileOf(home(shutter("1", "Volet", 100, { state: "connecting" })).get("1")).small.text, "Connexion…");
}

// Le rôle d'un appareil.
{
  const h = home(lamp("1", "L", true), plug("2", "P", true), shutter("3", "V", 100), thermo("4", "T", 20), door("5", "D", false), mk("6", "X", {}));
  assert.deepEqual(["1", "2", "3", "4", "5", "6"].map((i) => kindOf(h.get(i))), ["light", "plug", "cover", "thermo", "door", "info"]);
}

// Le Salon de démo : lampe allumée, thermomètre 21,8 °C · 46 %, volet ouvert → fond Lueur, une pastille d'humidité,
// la température teintée, deux rangées (lampe d'abord) ; aucun chevron, le contrôle est à droite.
{
  const h = home(shutter("3", "Volet", 100), lamp("1", "Plafonnier", true), thermo("2", "Thermomètre", 21.8, 46));
  const m = roomModel(["3", "1", "2"], h, { average: 21.8 });
  assert.equal(m.lit, true);
  assert.equal(m.alert, false);
  assert.deepEqual(m.temp, { text: "21,8\u00a0°C", tone: "t22", value: 21.8 });
  assert.deepEqual(m.pills.map((p) => [p.kind, p.text]), [["humidity", "46\u00a0%"]]);
  assert.deepEqual(m.rows.map((r) => [r.name, r.kind, r.value]), [["Plafonnier", "light", ""], ["Volet", "cover", "Ouvert"]]);
  assert.deepEqual(m.rows[0].control, { type: "switch", on: true, tone: "lueur", label: "Plafonnier : allumé" });
  assert.equal(m.rows[1].control.action, "cover-close");
  assert.equal(m.rows[1].control.icon, "arrowDown", "ouvert : la flèche du bas ferme");
  assert.equal(m.rows[0].label, "Plafonnier, allumé : ouvrir la fiche");
}

// Le nom dit aux lecteurs d'écran porte la pièce quand on la connaît (deux « Volet » dans deux pièces).
{
  const m = roomModel(["1"], home(shutter("1", "Volet", 100)), { room: "Cuisine" });
  assert.equal(m.rows[0].label, "Volet (Cuisine), ouvert : ouvrir la fiche");
  assert.equal(m.rows[0].control.label, "Fermer Volet (Cuisine)");
}

// Cuisine : une prise (valeur en W + interrupteur ok) et un volet à 35 % ; ni capteur ni température.
{
  const h = home(plug("1", "Frigo", true), shutter("2", "Volet", 35));
  const m = roomModel(["1", "2"], h);
  assert.equal(m.temp, null);
  assert.deepEqual(m.pills, []);
  assert.equal(m.lit, false);
  // lampes, prises, volets (la Cuisine de la maquette : Frigo, puis Volet)
  assert.deepEqual(m.rows.map((r) => r.name), ["Frigo", "Volet"]);
  assert.equal(m.rows[0].value, "86 W");
  assert.equal(m.rows[0].control.tone, "ok");
  assert.equal(m.rows[1].value, "35 %");
  assert.equal(m.rows[1].control.icon, "arrowDown", "ouvert à 35 % : fermer");
  assert.equal(roomModel(["2"], home(shutter("2", "Volet", 0))).rows[0].control.icon, "arrowUp", "fermé : ouvrir");
  const off = roomModel(["1"], home(plug("1", "Frigo", false))).rows[0];
  assert.equal(off.value, "");
  assert.equal(off.control.on, false);
}

// Entrée : une porte fermée dans l'en-tête, rien à commander.
{
  const m = roomModel(["1"], home(door("1", "Porte d'entrée", false)));
  assert.deepEqual(m.pills.map((p) => [p.kind, p.text, p.warn]), [["door", "Fermée", false]]);
  assert.deepEqual(m.rows, []);
  assert.equal(m.temp, null);
  // deux portes : chacune porte son nom ; une ouverte est en warn
  const two = roomModel(["1", "2"], home(door("1", "Porte", false), door("2", "Fenêtre", true)));
  assert.deepEqual(two.pills.map((p) => [p.who, p.text, p.warn]), [["Fenêtre", "Ouverte", true], ["Porte", "Fermée", false]]);
}

// Chambre : pile faible puis température ; l'humidité cède la place au mot ; pas de bord warn.
{
  const h = home(thermo("1", "Thermomètre", 19.3, 52, { low: true }), shutter("2", "Volet", 100));
  const m = roomModel(["1", "2"], h, { average: 19.3 });
  assert.deepEqual(m.pills.map((p) => [p.kind, p.text, p.warn]), [["battery", "Pile faible", true]]);
  assert.equal(m.temp.tone, "t20");
  assert.equal(m.alert, false);
}

// Plusieurs thermomètres : un relevé nommé chacun ; sans pièce : pas de moyenne.
{
  const h = home(thermo("1", "Bureau", 21.4, 46), thermo("2", "Salon", 22, null));
  const m = roomModel(["1", "2"], h, { average: 21.7 });
  assert.deepEqual(m.pills.map((p) => [p.who, p.text]), [["Bureau", "21,4\u00a0°C · 46\u00a0%"], ["Salon", "22,0\u00a0°C"]]);
  assert.equal(m.temp.text, "21,7\u00a0°C");
  const loose = roomModel(["1"], home(thermo("1", "Bureau", 21.4, 46)), { named: true });
  assert.equal(loose.temp, null);
  // Sans pièce : pas de bande de lectures, le capteur est une rangée (« 21,4 °C · 46 % »), après les appareils commandables.
  assert.deepEqual(loose.pills, []);
  assert.deepEqual(loose.rows.map((r) => [r.name, r.kind, r.value, r.valueTail, r.control]), [["Bureau", "thermo", "21,4\u00a0°C", { text: "46\u00a0%", warn: false }, null]]);
  assert.equal(loose.rows[0].label, "Bureau, 21,4 °C, 46 % : ouvrir la fiche");
  const mixed = roomModel(["1", "2", "3", "4"], home(thermo("1", "Thermomètre", 19.3, 52, { low: true }), door("2", "Porte d'entrée", false), lamp("3", "Plafonnier", true), shutter("4", "Volet", 100)), { named: true });
  assert.deepEqual(mixed.rows.map((r) => r.kind), ["light", "cover", "thermo", "door"]);
  assert.deepEqual(mixed.rows[2].valueTail, { text: "Pile faible", warn: true });
  assert.deepEqual([mixed.rows[3].value, mixed.rows[3].valueWarn, mixed.rows[3].icon], ["Fermée", false, "rowDoor"]);
}

// Ne répond plus : « Ne répond plus » en warn sans contrôle, bord warn de la tuile ; une lampe allumée la teinte.
{
  const h = home(shutter("1", "Volet", 100, { state: "unreachable" }), lamp("2", "Plafonnier", true), thermo("3", "Thermomètre", 20, 40, { state: "unreachable" }));
  const m = roomModel(["1", "2", "3"], h);
  const v = m.rows.find((r) => r.name === "Volet");
  assert.deepEqual([v.value, v.valueWarn, v.control], ["Ne répond plus", true, null]);
  assert.equal(v.label, "Volet, ne répond plus : ouvrir la fiche");
  assert.equal(m.alert, true);
  assert.equal(m.lit, true, "le bord warn l'emporte à l'écran, mais la teinte reste calculée");
  assert.deepEqual(m.pills.map((p) => [p.kind, p.who, p.text]), [["stale", "", "Ne répond plus"]], "un seul capteur : son nom n'apprend rien");
  assert.equal(m.pills[0].label, "Thermomètre : ne répond plus", "le lecteur d'écran, lui, dit le nom");
  const two = home(thermo("3", "Thermomètre", 20, 40, { state: "unreachable" }), door("4", "Porte", false));
  assert.deepEqual(roomModel(["3", "4"], two).pills.map((p) => [p.who, p.text]), [["Thermomètre", "Ne répond plus"], ["", "Fermée"]], "plusieurs capteurs : on dit lequel");
  assert.equal(m.temp, null, "pas de moyenne : roomAverages ignore les capteurs muets");
  assert.ok(!JSON.stringify(m).includes("injoignable"));
}

// Un ordre en cours : l'interrupteur montre l'effet attendu, la ligne est « en attente ».
{
  const h = home(lamp("1", "Plafonnier", false));
  const m = roomModel(["1"], h, { expectOf: () => ({ on: true, at: 0, acked: false }) });
  assert.equal(m.rows[0].control.on, true);
  assert.equal(m.rows[0].pending, true);
  assert.equal(m.lit, true);
}

// Les ponts : une rangée par pont, sans contrôle.
{
  const h = home(mk("9", "Passerelle", {}, {}, { info: { device_types: ["Passerelle"] } }), mk("1", "Volet", { cover: true }, {}, { info: { bridge: { node_id: "9" } } }), mk("2", "Lampe", { on_off: true }, {}, { info: { bridge: { node_id: "9" } } }));
  const rows = bridgeRows(["9"], h);
  assert.deepEqual(rows.map((r) => [r.name, r.value, r.control]), [["Passerelle", "2 appareils", null]]);
}

// Couper une prise demande confirmation ; allumer, une lampe ou un volet, non.
{
  const h = home(plug("1", "Frigo", true), lamp("2", "Lampe", true), shutter("3", "Volet", 100));
  assert.equal(needsCutConfirmation(h.get("1"), false), true);
  assert.equal(needsCutConfirmation(h.get("1"), true), false);
  assert.equal(needsCutConfirmation(h.get("2"), false), false);
  assert.equal(needsCutConfirmation(h.get("3"), false), false);
  assert.deepEqual(cutConfirmation("Frigo"), { title: "Couper Frigo ?", text: "Ce qui est branché dessus s'arrêtera.", action: "Couper" });
}

// Les fiches.
{
  const h = home(lamp("1", "Plafonnier", true));
  const m = sheetModel(h.get("1"), { room: "Salon" });
  assert.deepEqual([m.head.text, m.head.lit], ["Allumé", true]);
  assert.equal(m.switch.tone, "lueur");
  assert.equal(m.sub, "Salon · 9,0\u00a0W", "la puissance garde la règle du Mac (une décimale sous 10 W)");
  assert.equal(sheetModel(lamp("1", "L", false)[1], { room: "Salon" }).head.text, "Éteint");

  const p = sheetModel(plug("2", "Frigo", true)[1], { room: "Cuisine" });
  assert.deepEqual([p.head.text, p.sub, p.card.label, p.card.tone], ["86\u00a0W", "Cuisine · Prise", "Allumée", "ok"]);

  const v = sheetModel(shutter("3", "Volet", 35)[1], { room: "Cuisine" });
  assert.deepEqual([v.head.text, v.sub], ["35\u00a0%", "Cuisine · Ouvert en partie"]);
  assert.deepEqual(v.buttons.map((b) => b.label), ["Ouvrir", "Arrêter", "Fermer"]);
  const t = sheetModel(thermo("4", "Thermomètre", 19.3, 52, { low: true })[1], { room: "Chambre" });
  assert.deepEqual([t.head.text, t.sub, t.pill.text, t.chart, t.link], ["19,3\u00a0°C", "Chambre · Humidité 52\u00a0%", "Pile faible", true, true]);

  const dr = sheetModel(door("5", "Porte", true)[1], { room: "Entrée" });
  assert.deepEqual([dr.head.text, dr.head.warn, dr.chart], ["Ouverte", true, false]);
}

// Un volet extension (RTS) : ouvrir et fermer seulement, avec la note sur le dernier ordre.
{
  const rts = mk("18446744000695107585", "Volet RTS", { cover: true }, { position: reading(100) }, { info: { device_types: [] } })[1];
  assert.equal(isAssumedCover(rts), true);
  const m = sheetModel(rts, { room: "Salon" });
  assert.deepEqual(m.buttons.map((b) => b.label), ["Ouvrir", "Fermer"]);
  assert.equal(m.note, `Position ${ASSUMED_NOTE}.`);
  // Muet : c'est son service, et le serveur refuserait une vérification.
  const mute = sheetModel({ ...rts, status: { state: "unreachable" } }, { room: "Salon" });
  assert.deepEqual([mute.cause, mute.button], [SERVICE_CAUSE, null]);
}

// Ne répond plus : « depuis HH:MM », la cause, l'action ; la panne d'ensemble accuse le Mac.
{
  const at = Math.floor(new Date(2026, 10, 28, 18, 2).getTime() / 1000);
  const d = shutter("1", "Volet", 100, { state: "unreachable", last_seen: at })[1];
  const m = sheetModel(d, { room: "Chambre", now: (at + 60) * 1000 });
  assert.deepEqual([m.head.text, m.head.warn, m.head.icon], ["Ne répond plus", true, "alert"]);
  assert.equal(m.sub, "Chambre · depuis 18:02");
  // Pas aujourd'hui : le jour est écrit (« depuis 18:02 » trois jours après trompait).
  assert.equal(unreachableSince(d, (at + 86400) * 1000), "depuis hier 18:02");
  assert.equal(unreachableSince(d, (at + 3 * 86400) * 1000), "depuis le 28 nov. 18:02");
  // « Vérifier maintenant » : la cause reste pendant l'essai, puis le résultat est dit.
  const asked = { phase: "asked", at };
  assert.equal(nextCheck(asked, "unreachable").phase, "asked", "le résultat d'un essai plus ancien ne compte pas");
  assert.equal(nextCheck(asked, "connecting").phase, "asked", "le serveur n'annonce pas l'essai d'un appareil muet : rien à en attendre");
  const trying = { ...asked, phase: "trying" }; // le serveur a dit oui
  const during = sheetModel(d, { check: trying });
  assert.deepEqual([during.cause !== null, during.button, during.verdict], [true, { label: "Vérification…", busy: true }, null]);
  const failed = nextCheck(trying, "unreachable", new Date(2026, 10, 28, 19, 5).getTime());
  const after = sheetModel(d, { check: failed });
  assert.deepEqual([after.button, after.verdict], [{ label: "Vérifier maintenant", busy: false }, "Vérifié à 19:05 : ne répond toujours pas."]);
  assert.match(checkVerdict(nextCheck(trying, "online")), /répond de nouveau/);
  const back = nextCheck(trying, "online");
  assert.equal(nextCheck(back, "online"), back);
  assert.equal(nextCheck(back, "connecting"), back);
  assert.equal(nextCheck(back, "unreachable"), null, "de nouveau muet, fiche ouverte : « répond de nouveau » disparaît");
  assert.equal(nextCheck({ phase: "slow", at }, "unreachable").phase, "failed", "un résultat tardif compte encore");
  assert.equal(checkVerdict({ phase: "slow", at: new Date(2026, 10, 28, 19, 5).getTime() }), "À 19:05, toujours pas de réponse. Le Mac continue d'essayer.");
  assert.equal(nextCheck(null, "online"), null);
  assert.equal(m.cause, "Le volet n'envoie plus rien : il est peut-être éteint ou trop loin du Mac.");
  assert.equal(m.button.label, "Vérifier maintenant");
  assert.equal(m.buttons, null);
  assert.equal(sheetModel(d, { whole: true }).cause, NETWORK_CAUSE);
  assert.ok(!NETWORK_CAUSE.includes("IPv6") && !NETWORK_CAUSE.includes("injoignable"));
  assert.equal(sheetModel(shutter("2", "Volet", 100, { state: "unreachable" })[1], { room: "Salon" }).sub, "Salon", "last_seen inconnu : pas d'heure inventée");
  assert.ok(!JSON.stringify(m).includes("injoignable"));
  const thermoCause = sheetModel(thermo("3", "T", 20, null, { state: "unreachable" })[1], {}).cause;
  assert.ok(thermoCause.startsWith("Le thermomètre n'envoie plus rien : sa pile"));
  // les informations techniques n'écrivent plus « joignable / injoignable »
  assert.ok(m.tech.some(([k, v]) => k === "État" && v === "Ne répond plus"));
  assert.ok(!m.tech.some(([k]) => k === "Liaison"));
}

// La panne d'ensemble : au moins 3 appareils, 80 % muets ; un pont ne compte pas.
{
  const down = (i) => shutter(String(i), `V${i}`, 100, { state: "unreachable" });
  assert.equal(wholeOutage(home(down(1), down(2), down(3))), true);
  assert.equal(wholeOutage(home(down(1), down(2), shutter("3", "V3", 100))), false);
  assert.equal(wholeOutage(home(down(1), down(2))), false);
}

// La courbe de la fiche : le plus haut en haut (34), le plus bas à 96, le dernier point ; rien sous deux points.
{
  const pts = [{ at: 0, value: 16 }, { at: 50, value: 20 }, { at: 100, value: 18 }];
  const s = sparkline(pts, 0, 100);
  assert.deepEqual([s.lo, s.hi, s.top, s.bottom], [16, 20, 34, 96]);
  assert.equal(s.d, "M16 96 L196.5 34 L377 65");
  assert.deepEqual(s.last, { x: 377, y: 65 });
  assert.equal(sparkline([{ at: 5, value: 1 }], 0, 100), null);
  assert.equal(sparkline([], 0, 100), null);
  const flat = sparkline([{ at: 0, value: 19 }, { at: 100, value: 19 }], 0, 100);
  assert.equal(flat.last.y, 65, "courbe plate : au milieu");
  assert.equal(sparkline([{ at: 0, value: 19 }, { at: 500, value: 20 }], 0, 100), null, "hors de la fenêtre : écartés");
}

// L'ordre des pièces (mode Modifier) : l'ordre du plan par défaut, l'ordre enregistré appliqué à la liste du plan.
{
  const plan = ["rdc/salon", "rdc/cuisine", "rdc/entree", "etage/chambre"];
  assert.deepEqual(applyRoomOrder(plan, null), plan, "rien d'enregistré : l'ordre du plan");
  assert.deepEqual(applyRoomOrder(plan, []), plan);
  assert.deepEqual(applyRoomOrder(plan, "n'importe quoi"), plan, "contenu invalide : l'ordre du plan");
  assert.deepEqual(applyRoomOrder(plan, ["etage/chambre", "rdc/salon", "rdc/cuisine", "rdc/entree"]), ["etage/chambre", "rdc/salon", "rdc/cuisine", "rdc/entree"]);
  assert.deepEqual(applyRoomOrder(plan, ["rdc/entree", "rdc/disparue", "rdc/salon"]), ["rdc/entree", "rdc/salon", "rdc/cuisine", "etage/chambre"], "un identifiant disparu est ignoré, les pièces nouvelles suivent dans l'ordre du plan");
  assert.deepEqual(applyRoomOrder(plan, ["rdc/salon", "rdc/salon", 3, null]), plan, "doublons et non-textes ignorés");
  assert.deepEqual(applyRoomOrder([], ["rdc/salon"]), []);
  assert.deepEqual(plan.length, 4, "la liste du plan n'est pas modifiée");

  const groups_ = [{ key: "rdc/salon", title: "Salon" }, { key: "rdc/cuisine", title: "Cuisine" }, { key: "loose", title: "Sans pièce" }];
  assert.deepEqual(orderGroups(groups_, ["rdc/cuisine", "rdc/salon"]).map((g) => g.key), ["rdc/cuisine", "rdc/salon", "loose"], "« Sans pièce » reste à la fin");
  assert.deepEqual(orderGroups(groups_, null).map((g) => g.key), ["rdc/salon", "rdc/cuisine", "loose"]);

  assert.deepEqual(moveItem(["a", "b", "c", "d"], 3, 1), ["a", "d", "b", "c"]);
  assert.deepEqual(moveItem(["a", "b", "c", "d"], 0, 2), ["b", "c", "a", "d"]);
  assert.deepEqual(moveItem(["a", "b", "c"], 1, 1), ["a", "b", "c"]);
  assert.deepEqual(moveItem(["a", "b", "c"], 0, -5), ["a", "b", "c"], "borné en haut");
  assert.deepEqual(moveItem(["a", "b", "c"], 0, 99), ["b", "c", "a"], "borné en bas");
  assert.deepEqual(moveItem(["a", "b"], 7, 0), ["a", "b"], "indice inconnu : rien ne bouge");

  assert.equal(differsFromPlan(plan, plan), false);
  assert.equal(differsFromPlan(moveItem(plan, 0, 1), plan), true);
  assert.equal(differsFromPlan(moveItem(moveItem(plan, 0, 1), 1, 0), plan), false, "remis comme le plan : plus de « Rétablir »");
  assert.equal(differsFromPlan(["a"], ["a", "b"]), true);
  assert.equal(positionText("Salon", 1, 4), "Salon, position 2 sur 4");
}

// Le stockage de l'ordre : la clé `ostal.rooms`, un tableau de textes ; « Rétablir » la supprime ; un stockage refusé ne casse rien.
{
  const memory = () => {
    const m = new Map();
    return { getItem: (k) => (m.has(k) ? m.get(k) : null), setItem: (k, v) => { m.set(k, String(v)); }, removeItem: (k) => { m.delete(k); }, m };
  };
  const s = memory();
  assert.equal(ROOMS_KEY, "ostal.rooms");
  assert.equal(loadRoomOrder(s), null, "rien d'enregistré");
  assert.equal(saveRoomOrder(s, ["rdc/cuisine", "rdc/salon"]), true);
  assert.equal(s.m.get("ostal.rooms"), `["rdc/cuisine","rdc/salon"]`);
  assert.deepEqual(loadRoomOrder(s), ["rdc/cuisine", "rdc/salon"]);
  assert.equal(saveRoomOrder(s, null), true, "Rétablir : la clé disparaît");
  assert.equal(s.m.has("ostal.rooms"), false);
  assert.equal(loadRoomOrder(s), null);
  s.m.set("ostal.rooms", "pas du json");
  assert.equal(loadRoomOrder(s), null, "contenu illisible : l'ordre du plan");
  s.m.set("ostal.rooms", `{"a":1}`);
  assert.equal(loadRoomOrder(s), null, "pas un tableau");
  s.m.set("ostal.rooms", `["a", 3, "b"]`);
  assert.deepEqual(loadRoomOrder(s), ["a", "b"], "seuls les textes sont gardés");
  const refused = { getItem() { throw new Error("SecurityError"); }, setItem() { throw new Error("QuotaExceededError"); }, removeItem() { throw new Error("SecurityError"); } };
  assert.equal(loadRoomOrder(refused), null, "lecture refusée : sans erreur");
  assert.equal(saveRoomOrder(refused, ["a"]), false, "écriture refusée : on le dit, sans exception");
  assert.equal(saveRoomOrder(refused, null), false);
  assert.equal(loadRoomOrder(undefined), null, "pas de stockage du tout");
}

console.log("tiles.test.mjs : ok");

// Un volet qui n'a jamais dit où il est : pas de « ▲ ▼ », deux boutons, et la fiche dit « Position inconnue ».
{
  const blind = mk("1", "Volet", { cover: true }, {})[1];
  const row = roomModel(["1"], new Map([["1", blind]])).rows[0];
  assert.deepEqual([row.value, row.control.action, row.control.also.action], ["", "cover-close", "cover-open"]);
  assert.match(row.label, /position inconnue/);
  assert.equal(sheetModel(blind).head.text, "Position\u00a0inconnue");
  const moving = roomModel(["1"], new Map([["1", blind]]), { expectOf: () => ({ motion: "closing" }) }).rows[0];
  assert.deepEqual([moving.value, moving.control.action, moving.control.also], ["Se ferme", "cover-stop", undefined]);
  const known = roomModel(["2"], new Map([shutter("2", "Volet", 0)])).rows[0];
  assert.deepEqual([known.control.action, known.control.also], ["cover-open", undefined], "une position connue : un seul bouton, comme avant");
}
