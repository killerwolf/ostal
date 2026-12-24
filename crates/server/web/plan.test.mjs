// Essai à la main (non embarqué dans le serveur) : node crates/server/web/plan.test.mjs
// La géométrie de la page Plan : ajustement, bornes de zoom, pincement, étage à montrer d'abord.
import assert from "node:assert/strict";
import { PAD, abnormalText, boundsOf, clampView, firstFilledFloor, fitView, initialView, limitsFor, overlaps, pinchView, planIsEmpty, shutterState, spreadPoints, zoomAt, longerNames } from "./plan.js";

const floor = {
  id: 1,
  rooms: [{ id: 2, name: "Salon", x: 0, y: 0, w: 6, h: 4.5 }, { id: 3, name: "Cuisine", x: 6, y: 0, w: 4, h: 3 }],
  items: [{ id: 10, kind: { type: "Device", node_id: "1" }, x: 9, y: 4.25 }],
};
const near = (a, b, eps = 1e-9) => assert.ok(Math.abs(a - b) < eps, `${a} != ${b}`);

// Bornes : pièces et objets, sans marge (la marge du cadre est celle de l'ajustement) ; un étage vide n'en a pas.
{
  const b = boundsOf(floor);
  assert.deepEqual(b, { x0: 0, y0: 0, x1: 10, y1: 4.5 });
  assert.equal(boundsOf({ rooms: [], items: [] }), null);
  assert.equal(boundsOf(undefined), null);
  // Un objet hors des pièces agrandit les bornes.
  assert.equal(boundsOf({ rooms: floor.rooms, items: [{ x: 14, y: 1 }] }).x1, 14);
}

// Ajustement : sur un cadre large (iPad 820 x 1000, bureau 1280 x 700) tout le plan tient, centré.
for (const [w, h] of [[820, 1000], [1280, 700]]) {
  const b = boundsOf(floor);
  const v = fitView(b, w, h);
  const left = v.tx + b.x0 * v.s;
  const right = v.tx + b.x1 * v.s;
  const top = v.ty + b.y0 * v.s;
  const bottom = v.ty + b.y1 * v.s;
  assert.ok(left >= 0 && right <= w && top >= 0 && bottom <= h, `tient dans ${w}x${h}`);
  near(left, w - right, 1e-6); // centré en largeur
  near(top, h - bottom, 1e-6); // et en hauteur
  assert.ok(v.s <= 90);
}

// Téléphone : le plan s'ajuste à la largeur moins la marge (PAD de chaque côté) et se cale en haut, plus ou moins haut que la vue.
for (const [w, h, plan] of [[375, 640, floor], [393, 600, floor], [393, 500, { rooms: [{ x: 0, y: 0, w: 4, h: 10 }], items: [] }]]) {
  const b = boundsOf(plan);
  const v = fitView(b, w, h);
  near(v.tx + b.x0 * v.s, PAD, 1e-6);
  near(v.tx + b.x1 * v.s, w - PAD, 1e-6);
  near(v.ty + b.y0 * v.s, PAD, 1e-6);
}
{
  const tall = boundsOf({ rooms: [{ x: 0, y: 0, w: 4, h: 10 }], items: [] });
  const v = fitView(tall, 393, 500);
  assert.ok(v.ty + tall.y1 * v.s > 500, "un plan plus haut que la vue déborde en bas : il défile");
  const lim = limitsFor(v);
  assert.deepEqual(clampView(v, tall, 393, 500, lim), v, "la vue d'ouverture est dans les limites");
}

// Marge : sans cadre, le plan garde une marge d'au moins une demi-pastille (18) et quelques px, pour qu'un volet posé sur
// le mur du bord reste entier ; pas plus de 32 px (pas de grand vide autour).
{
  assert.ok(PAD >= 18 + 6 && PAD <= 32, `marge de ${PAD} px`);
  const b = boundsOf(floor);
  const v = fitView(b, 393, 600);
  near(v.tx + b.x0 * v.s, PAD, 1e-6);
  near(393 - (v.tx + b.x1 * v.s), PAD, 1e-6);
  assert.equal(fitView(b, 393, 600, 0).tx, 0, "marge nulle sur demande");
}

// Sous le nom d'une pastille : rien, sauf un état anormal.
{
  assert.equal(abnormalText({ value: "21,8 °C", small: { kind: "", text: "46 %" } }), "");
  assert.equal(abnormalText({ value: "86 W" }), "");
  assert.equal(abnormalText({ small: { kind: "err", text: "Ne répond plus" } }), "Ne répond plus");
  assert.equal(abnormalText({ value: "21,8 °C", lowBattery: true }), "Pile faible");
  assert.equal(abnormalText({ value: "Ouverte", valueWarn: true }), "Ouverte");
}

// Ouverture : toujours le plan entier (l'ajustement complet), en portrait comme en paysage.
{
  const b = boundsOf(floor);
  for (const [w, h] of [[375, 640], [820, 1000], [1280, 700]]) assert.deepEqual(initialView(b, w, h), fitView(b, w, h));
  const tall = { x0: 0, y0: 0, x1: 4, y1: 10 };
  assert.deepEqual(initialView(tall, 375, 640), fitView(tall, 375, 640));
}

// Zoom autour d'un point : le point du plan sous le doigt ne bouge pas.
{
  const v = { s: 30, tx: 20, ty: 40 };
  const z = zoomAt(v, 2, 150, 200);
  near(z.s, 60);
  near((150 - z.tx) / z.s, (150 - v.tx) / v.s);
  near((200 - z.ty) / z.s, (200 - v.ty) / v.s);
}

// Pincement : les deux doigts s'écartent de 1 à 2 fois, le milieu suit.
{
  const start = { s: 30, tx: 20, ty: 40 };
  const p = pinchView(start, 100, { x: 150, y: 200 }, 200, { x: 170, y: 210 });
  near(p.s, 60);
  near((170 - p.tx) / p.s, (150 - start.tx) / start.s); // même point du plan sous le milieu
  near((210 - p.ty) / p.s, (200 - start.ty) / start.s);
  assert.equal(pinchView(start, 0, { x: 0, y: 0 }, 50, { x: 0, y: 0 }).s, 30, "écart nul : pas de division");
}

// Limites : échelle bornée, un bout du plan reste à l'écran.
{
  const b = boundsOf(floor);
  const fit = fitView(b, 375, 640);
  const lim = limitsFor(fit);
  assert.equal(clampView({ ...fit, s: 1e6 }, b, 375, 640, lim).s, lim.max);
  assert.equal(clampView({ ...fit, s: 0.001 }, b, 375, 640, lim).s, lim.min);
  const far = clampView({ s: fit.s, tx: 1e6, ty: -1e6 }, b, 375, 640, lim);
  assert.ok(far.tx + b.x0 * far.s < 375, "le bord gauche reste dans l'écran");
  assert.ok(far.ty + b.y1 * far.s > 0, "le bord bas reste dans l'écran");
  assert.deepEqual(clampView(fit, b, 375, 640, lim), fit, "la vue ajustée est déjà dans les limites");
}

// Étage montré d'abord, plan vide.
{
  const plan = { floors: [{ id: 1, rooms: [], items: [] }, floor] };
  assert.equal(firstFilledFloor(plan), 1);
  assert.equal(firstFilledFloor({ floors: [] }), 0);
  assert.equal(firstFilledFloor(null), 0);
  assert.equal(planIsEmpty(plan), false);
  assert.equal(planIsEmpty({ floors: [{ id: 1, rooms: [], items: [] }] }), true);
  assert.equal(planIsEmpty(null), true);
}

// Pastilles serrées à l'ajustement : elles s'écartent jusqu'à ne plus se toucher (carrés de 40 : 36 + 4 d'écart).
{
  const d = 40;
  // Deux appareils à 30 px : chacun fait la moitié du chemin, le milieu ne bouge pas.
  const two = spreadPoints([{ x: 100, y: 100 }, { x: 130, y: 104 }], d);
  assert.equal(overlaps(two, d).length, 0);
  near(two[1].x - two[0].x, 40, 1e-6);
  near((two[0].x + two[1].x) / 2, 115, 1e-6);
  near(two[0].y, 100, 1e-6);
  // Un objet décoratif (mobilité 3) bouge trois fois plus qu'un appareil (1).
  const deco = spreadPoints([{ x: 100, y: 100, mobility: 1 }, { x: 120, y: 100, mobility: 3 }], d);
  near(deco[0].x, 95, 1e-6);
  near(deco[1].x, 135, 1e-6);
  // Six pastilles au même endroit dans un grand cadre : plus aucun chevauchement, toutes dans le cadre.
  const box = { x0: 20, y0: 20, x1: 373, y1: 300 };
  const pile = spreadPoints(Array.from({ length: 6 }, (_, i) => ({ x: 150 + i * 0.1, y: 150 })), d, { box });
  assert.equal(overlaps(pile, d).length, 0, "la pile s'est défaite");
  assert.ok(pile.every((q) => q.x >= box.x0 && q.x <= box.x1 && q.y >= box.y0 && q.y <= box.y1), "dans le cadre");
  // Un volet posé sur le mur du bord (x = 0) est ramené dans le cadre.
  const wall = spreadPoints([{ x: 0, y: 80 }], d, { box });
  near(wall[0].x, 20, 1e-6);
  // Jamais plus de `maxShift` de sa vraie place.
  const capped = spreadPoints([{ x: 100, y: 100 }, { x: 100.5, y: 100 }, { x: 101, y: 100 }], d, { maxShift: 10 });
  assert.ok(capped.every((q, i) => Math.abs(q.x - (100 + i * 0.5)) <= 10 + 1e-9));
  // Un nom de pièce (obstacle fixe) : la pastille en sort.
  const label = { x0: 10, y0: 10, x1: 120, y1: 30 };
  const out = spreadPoints([{ x: 60, y: 35 }], d, { obstacles: [label] });
  assert.ok(out[0].y - d / 2 >= label.y1 - 1e-6, "sous le nom");
  // Rien ne bouge quand rien ne se touche (zoom avant : chaque pastille à sa vraie place).
  assert.deepEqual(spreadPoints([{ x: 0, y: 0 }, { x: 50, y: 0 }], d), [{ x: 0, y: 0 }, { x: 50, y: 0 }]);
}

console.log("plan.test.mjs : ok");

// Un nom coupé s'allonge s'il a la place : le nom entier d'abord, puis de plus en plus court.
{
  assert.deepEqual(longerNames("Volet"), []);
  assert.deepEqual(longerNames("Volet du séjour"), ["Volet du séjour"], "15 caractères : entier ou à 14, rien entre");
  const long = longerNames("Détecteur de la porte d'entrée");
  assert.equal(long[0], "Détecteur de la porte d'entrée");
  assert.ok(long.length > 2 && long.every((t, i) => i === 0 || (t.endsWith("…") && t.length < long[i - 1].length)));
}
