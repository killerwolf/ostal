// Essai à la main (non embarqué dans le serveur) : node crates/server/web/charts.test.mjs
// Les repères d'axe au changement d'heure (offset injecté, comme Europe/Paris).
import assert from "node:assert/strict";
import { awayOpacity, axisRange, barChart, barScale, comboChart, dayBands, labelEvery, lineChart, roundMarks, tempChart, valueOnCurve, yLabel } from "./charts.js";

const sec = (iso) => Date.parse(iso) / 1000;
const fall = sec("2026-10-25T01:00:00Z"); // 3 h d'été -> 2 h d'hiver
const spring = sec("2026-03-29T01:00:00Z"); // 2 h d'hiver -> 3 h d'été
const paris = (change, before, after) => (t) => (t < change ? before : after);

// Heure d'hiver : l'heure locale 2 h existe deux fois, les deux instants sont des repères.
{
  const offset = paris(fall, 7200, 3600);
  const { marks, step } = roundMarks(sec("2026-10-24T22:00:00Z"), sec("2026-10-25T08:00:00Z"), offset);
  assert.equal(step, 3600);
  assert.equal(new Set(marks).size, marks.length, "instants distincts");
  assert.deepEqual([...marks].sort((a, b) => a - b), marks, "dans l'ordre");
  const twoAm = marks.filter((t) => (t + offset(t)) % 86400 === 7200);
  assert.equal(twoAm.length, 2, "2 h locale en double");
  assert.equal(twoAm[1] - twoAm[0], 3600);
  assert.equal(marks.length, 11); // 00 h à 09 h locales, 2 h comptée deux fois
}

// Heure d'été : l'heure locale 2 h n'existe pas, pas de repère pour elle.
{
  const offset = paris(spring, 3600, 7200);
  const { marks } = roundMarks(sec("2026-03-28T22:00:00Z"), sec("2026-03-29T06:00:00Z"), offset);
  assert.equal(marks.filter((t) => (t + offset(t)) % 86400 === 7200).length, 0);
  assert.equal(new Set(marks).size, marks.length);
}

// Courbe : interpolation dans un segment, rien dans un trou.
{
  const segments = [[{ at: 0, value: 10 }, { at: 100, value: 20 }], [{ at: 500, value: 30 }]];
  assert.equal(valueOnCurve(segments, 50), 15);
  assert.equal(valueOnCurve(segments, 300), null);
  assert.equal(valueOnCurve(segments, 500, 1), 30);
}
console.log("ok");

// Axe vertical (charte v2) : pas de 2 °C si la plage tient en 10 °C, sinon 4 °C ; des nombres seuls (C-06).
{
  assert.deepEqual(axisRange(16.1, 23.1).marks, [16, 18, 20, 22, 24], "la planche sans l'extérieur : 24, 22, 20, 18, 16");
  assert.deepEqual(axisRange(3.1, 23.1).marks, [0, 4, 8, 12, 16, 20, 24], "la planche avec l'extérieur : 0 à 24 par pas de 4");
  assert.equal(axisRange(3.1, 23.1).step, 4);
  assert.equal(axisRange(18.2, 23.1).min, 18);
  const flat = axisRange(20.1, 20.2);
  assert.ok(flat.max - flat.min >= 2 * flat.step, "une courbe plate garde deux intervalles");
  assert.ok(flat.min <= 20.1 && flat.max >= 20.2);
  for (const [lo, hi] of [[-5, 31], [0, 0.2], [12.3, 12.4], [3, 80], [-12, 24]]) {
    const a = axisRange(lo, hi);
    assert.ok(a.min <= lo && a.max >= hi, `contient ${lo}…${hi}`);
    assert.ok((a.max - a.min) / a.step <= 10, "dix intervalles au plus");
    assert.ok([2, 4, 10].includes(a.step));
  }
  assert.equal(yLabel(24, 2), "24");
  assert.ok(!yLabel(22, 2).includes("°"), "pas d'unité sur l'axe");
}

// Étiquettes d'une semaine : un jour par étiquette, centrée sur le jour ; les journées partielles trop courtes n'en ont pas.
{
  const day = 86400;
  const start = sec("2026-11-02T00:00:00Z");
  const marks = [1, 2, 3, 4, 5, 6].map((k) => start + k * day);
  const full = dayBands(start, start + 7 * day, marks);
  assert.equal(full.length, 7);
  assert.ok(Math.abs(full[0].fraction - 1 / 14) < 1e-9, "centrée sur son jour");
  const partial = dayBands(start - 3600, start + 6 * day + 3600, marks.slice(0, 6));
  assert.ok(partial.length <= 7 && partial.length >= 6);
  assert.ok(partial.every((d) => d.fraction >= 0.09 / 2), "pas d'étiquette dans une journée de quelques minutes");
}

// Le graphe (DOM minimal) : tirets pour l'extérieur, marqueurs carrés 8 × 8, axe selon les courbes affichées.
{
  const elements = [];
  globalThis.document = {
    createElementNS: (ns, name) => {
      const node = { name, attrs: {}, children: [], textContent: "", setAttribute(k, v) { this.attrs[k] = String(v); }, getAttribute(k) { return this.attrs[k]; }, appendChild(c) { this.children.push(c); return c; }, append(...cs) { this.children.push(...cs); }, replaceChildren(...cs) { this.children = cs; } };
      elements.push(node);
      return node;
    },
  };
  const walk = (n) => [n, ...n.children.flatMap(walk)];
  const t0 = sec("2026-11-02T00:00:00Z");
  const t1 = t0 + 86400;
  const curve = (v0, v1) => [[{ at: t0, value: v0 }, { at: (t0 + t1) / 2, value: (v0 + v1) / 2 }, { at: t1, value: v1 }]];
  const withOutside = tempChart([{ colorIndex: 0, dashed: true, segments: curve(3.1, 9.6) }, { colorIndex: 1, segments: curve(18.2, 23.1) }], t0, t1, { width: 393, height: 300 });
  const nodes = walk(withOutside.svg);
  const outsideLine = nodes.find((n) => n.name === "path" && n.attrs.class === "line s0 dash");
  assert.ok(outsideLine, "la courbe extérieure est en tirets (classe .dash, couleur s0)");
  assert.ok(!nodes.some((n) => n.name === "path" && n.attrs.class === "line s1 dash"), "une pièce n'est pas en tirets");
  const ends = nodes.filter((n) => n.name === "circle" && n.attrs.class?.startsWith("dot"));
  assert.equal(ends.length, 2, "un marqueur de fin par courbe");
  assert.ok(ends.every((n) => n.attrs.r === "4"), "ronds de 8 de diamètre");
  const labels = nodes.filter((n) => n.name === "text" && /^\d+$/.test(n.textContent)).map((n) => n.textContent);
  assert.deepEqual(labels, ["0", "4", "8", "12", "16", "20", "24"], "avec l'extérieur : 0 à 24 par pas de 4");
  assert.ok(nodes.filter((n) => n.name === "text" && /^\d+$/.test(n.textContent)).every((n) => n.attrs.x === "16"), "repères à 16 px du bord");
  const without = tempChart([{ colorIndex: 1, segments: curve(18.2, 23.1) }, { colorIndex: 2, segments: curve(16.1, 20.4) }], t0, t1, { width: 393, height: 300 });
  const labels2 = walk(without.svg).filter((n) => n.name === "text" && /^\d+$/.test(n.textContent)).map((n) => n.textContent);
  assert.deepEqual(labels2, ["16", "18", "20", "22", "24"], "sans l'extérieur : 16 à 24 par pas de 2");
  // Le curseur : un rond par courbe sous le doigt.
  withOutside.cursor.show((t0 + t1) / 2, [{ colorIndex: 0, value: 6 }, { colorIndex: 1, value: 20 }, { colorIndex: 2, value: null }]);
  const cursorDots = walk(withOutside.svg).filter((n) => n.name === "circle" && n.attrs.class?.startsWith("dot")).length;
  assert.equal(cursorDots, 4, "2 marqueurs de fin + 2 ronds du curseur (la valeur nulle n'en a pas)");
}
// L'histogramme de Consommation : axe de 0 à un maximum rond, une barre par valeur relevée, rien pour un trou.
{
  assert.deepEqual(barScale(13.2), { max: 15, step: 5, marks: [0, 5, 10, 15] });
  assert.deepEqual(barScale(0).marks, [0, 0.5, 1]);
  assert.ok(barScale(412).max >= 412 && barScale(412).marks.length <= 6);
  assert.equal(labelEvery(30, 333), 3, "30 jours : une étiquette sur trois");
  assert.equal(labelEvery(12, 333), 2, "12 mois : une sur deux");
  const walk = (n) => [n, ...n.children.flatMap(walk)];
  const bars = [{ label: "1", title: "lun. 1 déc.", value: 10 }, { label: "2", value: null }, { label: "3", value: 12.4 }];
  const svg = barChart(bars, { width: 393, height: 220 });
  const nodes = walk(svg);
  const rects = nodes.filter((n) => n.name === "rect" && n.attrs.class === "bar s1");
  assert.equal(rects.length, 2, "pas de barre pour un jour sans relevé");
  assert.ok(Number(rects[1].attrs.height) > Number(rects[0].attrs.height));
  assert.ok(rects.every((r) => r.attrs.rx === undefined), "coins droits");
  assert.equal(rects[0].children[0].textContent, "lun. 1 déc. : 10 kWh");
  assert.ok(nodes.some((n) => n.name === "text" && n.textContent === "15"), "le repère du haut");
  const empty = walk(barChart([{ label: "1", value: null }]));
  assert.ok(empty.some((n) => n.textContent === "Aucun relevé sur cette période"));
  const line = lineChart([], 0, 86400, { ariaLabel: "Puissance d'hier" });
  assert.equal(line.attrs["aria-label"], "Puissance d'hier");
}
// Le graphique combiné de Consommation : barres côte à côte, fond des jours vides, température sur l'axe de droite.
{
  const walk = (n) => [n, ...n.children.flatMap(walk)];
  const entries = [
    { key: "a", label: "1", title: "lun. 1 déc.", electricity: 10, gas: 60, away: 0, temp: { mean: 4.2 } },
    { key: "b", label: "2", title: "mar. 2 déc.", electricity: 6, gas: null, away: 1, temp: null },
    { key: "c", label: "3", title: "mer. 3 déc.", electricity: null, gas: 40, away: null, temp: { mean: 9.8 } },
    { key: "d", label: "4", title: "jeu. 4 déc.", electricity: 8, gas: 45, away: 0.5, temp: { mean: 7.1 } },
  ];
  const all = { electricity: true, gas: true, away: true, temp: true };
  const c = comboChart(entries, all, { width: 393, height: 240 });
  assert.ok(c.hasData);
  const nodes = walk(c.svg);
  const elec = nodes.filter((n) => n.name === "rect" && n.attrs.class === "bar s1");
  const gasBars = nodes.filter((n) => n.name === "rect" && n.attrs.class === "bar s2");
  assert.equal(elec.length, 3, "pas de barre pour un jour inconnu");
  assert.equal(gasBars.length, 3);
  assert.ok(Number(gasBars[0].attrs.y) > Number(elec[0].attrs.y) + Number(elec[0].attrs.height), "deux bandes : le gaz sous l'électricité");
  assert.equal(gasBars[0].attrs.x, elec[0].attrs.x, "alignées sur le même jour");
  assert.equal(elec[0].children[0].textContent, "lun. 1 déc. : 10 kWh (électricité)");
  const bands = nodes.filter((n) => n.name === "rect" && n.attrs.class === "away");
  assert.equal(bands.length, 2, "un fond seulement pour une part > 0 (ni pour 0, ni pour un jour inconnu)");
  assert.ok(Number(bands[0].attrs["fill-opacity"]) > Number(bands[1].attrs["fill-opacity"]), "opacité proportionnelle à la part");
  assert.equal(awayOpacity(0), 0);
  assert.equal(awayOpacity(null), 0);
  assert.equal(awayOpacity(1), 0.36);
  const temp = nodes.find((n) => n.name === "path" && n.attrs.class === "line s0 dash");
  assert.equal((temp.attrs.d.match(/M/g) ?? []).length, 2, "la courbe est coupée sur le jour sans température");
  assert.ok(nodes.some((n) => n.name === "text" && n.attrs.class === "taxis"), "l'axe des °C à droite");
  assert.equal(nodes.filter((n) => n.name === "circle").length, 1, "un point seul (jour isolé) est un rond");
  // Masquer : le gaz seul garde des barres pleines largeur ; sans la température, pas d'axe de droite.
  const gasOnly = walk(comboChart(entries, { gas: true }, {}).svg);
  assert.equal(gasOnly.filter((n) => n.attrs?.class === "bar s1").length, 0);
  assert.ok(!gasOnly.some((n) => n.attrs?.class === "taxis"));
  assert.ok(!gasOnly.some((n) => n.attrs?.class === "away"));
  const h1 = Number(gasOnly.find((n) => n.attrs?.class === "bar s2").attrs.height);
  assert.ok(h1 > Number(gasBars[0].attrs.height) * 1.8, "une seule série : toute la hauteur");
  // Rien d'affiché, ou rien du tout.
  assert.ok(walk(comboChart(entries, {}, {}).svg).some((n) => n.textContent === "Aucune série affichée"));
  const none = comboChart([{ key: "x", label: "1", electricity: null, gas: null, away: null, temp: null }], all, {});
  assert.ok(!none.hasData && walk(none.svg).some((n) => n.textContent === "Aucun relevé sur cette période"));
  // Le doigt : l'index du jour sous une abscisse, un cadre et un rond sur la température.
  assert.equal(c.indexAt(0), 0);
  assert.equal(c.indexAt(10_000), 3);
  c.cursor.show(3);
  const pick = walk(c.svg).find((n) => n.attrs?.class === "pick");
  assert.equal(pick.attrs.visibility, "visible");
  assert.equal(walk(c.svg).filter((n) => n.name === "circle").length, 2);
  c.cursor.hide();
  assert.equal(pick.attrs.visibility, "hidden");
}
console.log("charts ok");
