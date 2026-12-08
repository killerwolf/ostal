// Courbes et barres en SVG dessiné à la main, sans bibliothèque. Les couleurs viennent des
// classes CSS (.s1 à .s8, variables --color-series-*), donc elles suivent le thème.
// `lineChart` sert la fiche d'un appareil ; `tempChart` (toutes les courbes sur un graphique, avec
// curseur) sert la page Températures. Les règles de `tempChart` sont celles du client de bureau
// (crates/client/src/temperatures.rs) : heures rondes en heure locale, courbe coupée sur les
// vrais trous, virgule décimale. `barChart` : une barre par jour ou par mois. `comboChart` sert la page
// Consommation (électricité, gaz, maison vide et température dehors sur un graphique).
const NS = "http://www.w3.org/2000/svg";
const el = (name, attrs = {}, text) => {
  const node = document.createElementNS(NS, name);
  for (const [k, v] of Object.entries(attrs)) node.setAttribute(k, String(v));
  if (text !== undefined) node.textContent = text;
  return node;
};

/** Un pas « rond » (1, 2, 5 × 10^n) pour quelques repères sur l'axe vertical. */
export function niceStep(range, ticks = 4) {
  const raw = Math.max(range, 0.5) / ticks;
  const pow = 10 ** Math.floor(Math.log10(raw));
  const f = raw / pow;
  return (f <= 1 ? 1 : f <= 2 ? 2 : f <= 5 ? 5 : 10) * pow;
}

export const hourLabel = (seconds) => new Date(seconds * 1000).toLocaleTimeString("fr-FR", { hour: "2-digit", minute: "2-digit" });

/** Minimum et maximum d'un ensemble de séries ; null s'il n'y a aucun point. */
export function rangeOf(series) {
  let lo = Infinity;
  let hi = -Infinity;
  for (const s of series) for (const p of s.points) { lo = Math.min(lo, p.value); hi = Math.max(hi, p.value); }
  return lo === Infinity ? null : { lo, hi };
}

/**
 * series : [{ colorIndex (1 à 8), points: [{at, value}] }] ; start/end en secondes Unix.
 * Rend un <svg> adaptatif (viewBox), avec des repères horaires toutes les 6 h.
 */
export function lineChart(series, start, end, { width = 340, height = 150, ariaLabel = "Courbe de température sur 24 heures" } = {}) {
  const pad = { l: 34, r: 8, t: 8, b: 20 };
  const svg = el("svg", { viewBox: `0 0 ${width} ${height}`, class: "chart", role: "img", "aria-label": ariaLabel });
  const range = rangeOf(series);
  if (!range) {
    svg.appendChild(el("text", { x: width / 2, y: height / 2, "text-anchor": "middle" }, "Aucune mesure sur cette période"));
    return svg;
  }
  const step = niceStep(range.hi - range.lo);
  const yMin = Math.floor((range.lo - 0.01) / step) * step;
  const yMax = Math.max(Math.ceil((range.hi + 0.01) / step) * step, yMin + step);
  const x = (t) => pad.l + ((t - start) / (end - start)) * (width - pad.l - pad.r);
  const y = (v) => pad.t + (1 - (v - yMin) / (yMax - yMin)) * (height - pad.t - pad.b);
  for (let v = yMin; v <= yMax + 1e-9; v += step) {
    svg.appendChild(el("line", { class: "grid", x1: pad.l, x2: width - pad.r, y1: y(v), y2: y(v) }));
    svg.appendChild(el("text", { x: pad.l - 4, y: y(v) + 3, "text-anchor": "end" }, `${Math.round(v * 10) / 10}`.replace(".", ",")));
  }
  // Repères horaires : toutes les 6 h, sur des heures rondes locales.
  const first = new Date(start * 1000);
  first.setMinutes(0, 0, 0);
  for (let t = first.getTime() / 1000; t <= end; t += 3600) {
    if (t < start) continue;
    if (new Date(t * 1000).getHours() % 6 !== 0) continue;
    svg.appendChild(el("line", { class: "grid", x1: x(t), x2: x(t), y1: pad.t, y2: height - pad.b }));
    svg.appendChild(el("text", { x: x(t), y: height - 5, "text-anchor": "middle" }, `${new Date(t * 1000).getHours()} h`));
  }
  for (const s of series) {
    const pts = s.points.filter((p) => p.at >= start && p.at <= end);
    if (!pts.length) continue;
    // Un trou de données reste un trou : on coupe la ligne au-delà de 90 min sans mesure.
    let d = "";
    let prev = null;
    for (const p of pts) {
      d += prev === null || p.at - prev > 5400 ? `M${x(p.at).toFixed(1)} ${y(p.value).toFixed(1)}` : `L${x(p.at).toFixed(1)} ${y(p.value).toFixed(1)}`;
      prev = p.at;
    }
    svg.appendChild(el("path", { class: `line s${s.colorIndex}`, d }));
    if (pts.length === 1) {
      // Une seule mesure : un point bien visible (la couleur vient de la classe de la série).
      svg.appendChild(el("circle", { class: `dot s${s.colorIndex}`, cx: x(pts[0].at).toFixed(1), cy: y(pts[0].value).toFixed(1), r: 4 }));
    }
  }
  return svg;
}

// ---------------------------------------------------------------------------
// Page Températures : toutes les courbes sur un graphique
// ---------------------------------------------------------------------------

/** Plus petit trou de données (secondes) qui coupe une courbe. */
export const MIN_GAP_S = 20 * 60;

/** Trou au-delà duquel deux mesures ne sont plus reliées : le plus grand de 20 minutes, de
 *  2,5 fois l'intervalle de rapport de l'appareil et de 3 tranches du graphique. */
export function gapThreshold(mode, windowS, buckets) {
  const report = mode?.mode === "subscription" ? mode.max_interval_s : mode?.mode === "polling" ? mode.every_s : 0;
  return Math.max(MIN_GAP_S, 2.5 * (report || 0), 3 * (windowS / buckets));
}

/**
 * La ligne d'une courbe : un point par tranche d'environ trois pixels (moyenne des mesures de la
 * tranche), coupée seulement sur une plage de tranches vides plus longue que `gapS`.
 * Rend des segments `[[{at, value}, …], …]`.
 */
export function lineSegments(points, start, end, buckets, gapS) {
  const n = Math.max(1, Math.floor(buckets / 3));
  const span = end - start;
  if (!(span > 0)) return [];
  const width = span / n;
  const cells = Array.from({ length: n }, () => ({ t: 0, v: 0, count: 0 }));
  for (const p of points) {
    if (!Number.isFinite(p.value) || p.at < start) continue;
    const i = Math.min(n - 1, Math.max(0, Math.floor(((p.at - start) / span) * n)));
    const c = cells[i];
    c.t += p.at;
    c.v += p.value;
    c.count += 1;
  }
  const segments = [];
  let emptyRun = 0;
  for (const c of cells) {
    if (c.count === 0) { emptyRun += 1; continue; }
    if (!segments.length || emptyRun * width > gapS) segments.push([]);
    emptyRun = 0;
    segments[segments.length - 1].push({ at: c.t / c.count, value: c.v / c.count });
  }
  return segments;
}

/** Valeur de la courbe à l'instant `t` : la dernière mesure avant `t`, tant qu'elle date de
 *  moins de `gapS` secondes ; `null` avant la première mesure ou dans un trou. */
export function valueAt(points, t, gapS) {
  let lo = 0;
  let hi = points.length;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (points[mid].at <= t) lo = mid + 1;
    else hi = mid;
  }
  if (lo === 0) return null;
  const p = points[lo - 1];
  return t - p.at <= gapS ? p.value : null;
}

/** Plus bas et plus haut d'une liste de points (valeurs finies) ; `null` sans point. */
export function periodRange(points) {
  let lo = Infinity;
  let hi = -Infinity;
  for (const p of points) if (Number.isFinite(p.value)) { lo = Math.min(lo, p.value); hi = Math.max(hi, p.value); }
  return lo === Infinity ? null : { lo, hi };
}

/** Écart (s) entre les repères de l'axe du temps : des heures rondes, et peu de repères. */
export function axisStep(spanS) {
  if (spanS <= 2 * 3600) return 15 * 60;
  if (spanS <= 12 * 3600) return 3600;
  if (spanS <= 36 * 3600) return 6 * 3600;
  return 86400;
}

/** Écart du fuseau local à UTC (secondes) à l'instant `t`. */
export const offsetAt = (t) => -new Date(t * 1000).getTimezoneOffset() * 60;

/** Repères de l'axe entre `start` et `end` : multiples du pas à l'heure locale. `offset(t)`
 *  est relu pour chaque repère, de sorte qu'un changement d'heure tombe juste : l'heure
 *  doublée du passage à l'heure d'hiver donne deux repères (deux instants distincts), l'heure
 *  qui n'existe pas (heure d'été) n'en donne aucun. */
export function roundMarks(start, end, offset = offsetAt) {
  const step = axisStep(end - start);
  const firstOffset = offset(start);
  let k = Math.ceil((start + firstOffset) / step);
  const marks = [];
  for (let guard = 0; guard < 400; guard++, k++) {
    const local = k * step;
    const around = local - firstOffset;
    const found = [...new Set([offset(around - 86400), offset(around), offset(around + 86400)].map((o) => local - o))]
      .filter((t) => t + offset(t) === local)
      .sort((a, b) => a - b);
    if (!found.length) {
      if (around - 86400 > end) break;
      continue;
    }
    if (found[0] > end) break;
    for (const t of found) if (t >= start && t <= end) marks.push(t);
  }
  return { marks, step };
}

/** Valeur de la courbe dessinée à l'instant `t` : interpolée entre deux points d'un même
 *  segment ; `null` hors de toute courbe (trou, avant ou après les mesures). `tol` : écart
 *  accepté autour d'un point isolé. */
export function valueOnCurve(segments, t, tol = 0) {
  for (const seg of segments) {
    const first = seg[0];
    const last = seg[seg.length - 1];
    if (seg.length === 1) {
      if (Math.abs(t - first.at) <= tol) return first.value;
      continue;
    }
    if (t < first.at || t > last.at) continue;
    let lo = 0;
    let hi = seg.length - 1;
    while (hi - lo > 1) {
      const mid = (lo + hi) >> 1;
      if (seg[mid].at <= t) lo = mid;
      else hi = mid;
    }
    const p = seg[lo];
    const q = seg[hi];
    return q.at === p.at ? p.value : p.value + ((q.value - p.value) * (t - p.at)) / (q.at - p.at);
  }
  return null;
}

const DAYS = ["dim.", "lun.", "mar.", "mer.", "jeu.", "ven.", "sam."];
const pad2 = (n) => String(n).padStart(2, "0");

/** « 18 h » ; « 14:15 » pour un pas de quinze minutes ; « lun. 04/11 » pour un pas d'un jour. */
export function axisLabel(t, step) {
  const d = new Date(t * 1000);
  if (step >= 86400) return `${DAYS[d.getDay()]} ${pad2(d.getDate())}/${pad2(d.getMonth() + 1)}`;
  if (step >= 3600) return `${d.getHours()} h`;
  return `${pad2(d.getHours())}:${pad2(d.getMinutes())}`;
}

/** Heure du curseur : « 14:35 », précédée du jour quand la période dépasse une journée et demie. */
export function cursorLabel(t, spanS) {
  const d = new Date(t * 1000);
  const hm = `${pad2(d.getHours())}:${pad2(d.getMinutes())}`;
  return spanS > 36 * 3600 ? `${DAYS[d.getDay()]} ${pad2(d.getDate())}/${pad2(d.getMonth() + 1)} ${hm}` : hm;
}

/** L'axe vertical (charte v2, § 6 A) : les bornes rondes de la plage des courbes affichées, un repère tous
 *  les 2 °C quand la plage tient en 10 °C, sinon tous les 4 °C (16 à 24 sans l'extérieur, 0 à 24 avec lui) ;
 *  au moins deux intervalles. Au-delà de dix intervalles (plage démesurée), le pas passe à 10. Les repères
 *  sont des nombres seuls : l'unité est dans la liste (C-06). */
export function axisRange(lo, hi) {
  let step = hi - lo <= 10 ? 2 : 4;
  const bounds = (st) => {
    const min = Math.floor((lo + 1e-9) / st) * st;
    let max = Math.ceil((hi - 1e-9) / st) * st;
    if (max - min < 2 * st) max = min + 2 * st;
    return { min, max };
  };
  let { min, max } = bounds(step);
  if ((max - min) / step > 10) {
    step = 10;
    ({ min, max } = bounds(step));
  }
  const marks = [];
  for (let v = min; v <= max + 1e-9; v += step) marks.push(Math.round(v * 100) / 100);
  return { min, max, step, marks };
}

/** « 21 », ou « 20,5 » quand le pas des repères est inférieur à un degré : un nombre seul, sans « °C ». */
export const yLabel = (v, step) => (step < 1 ? v.toFixed(1).replace(".", ",") : v.toFixed(0));

/** Pour l'axe d'une semaine : une étiquette par jour, centrée sur le jour (entre deux minuits repères) ;
 *  `[{ t, fraction }]` : `t` le milieu de la journée, `fraction` sa place (0 à 1) dans la période.
 *  Les journées partielles trop courtes (moins de `minFraction`) n'ont pas d'étiquette. */
export function dayBands(start, end, marks, minFraction = 0.09) {
  const edges = [start, ...marks.filter((t) => t > start && t < end), end];
  const out = [];
  for (let i = 0; i + 1 < edges.length; i++) {
    const mid = (edges[i] + edges[i + 1]) / 2;
    if ((edges[i + 1] - edges[i]) / (end - start) < minFraction) continue;
    out.push({ t: mid, fraction: (mid - start) / (end - start) });
  }
  return out;
}

/** « lun. » : le jour de semaine seul, pour l'axe d'une semaine. */
export const weekdayLabel = (t) => DAYS[new Date(t * 1000).getDay()];

/** Un rond de diamètre `size` centré en (cx, cy) : le marqueur de fin de courbe (8) et du curseur (rond comme avant la charte v2). */
const dot = (cls, cx, cy, size = 8) => el("circle", { class: cls, cx: Number(cx).toFixed(1), cy: Number(cy).toFixed(1), r: size / 2 });

/**
 * series : [{ colorIndex (0 : « À l'extérieur » ; 1 à 8 : les pièces), dashed, segments: [[{at, value}, …], …] }] ;
 * start/end en secondes Unix. Rend { svg, tAt(px), xOf(t), hasData, cursor: { show(t, items), hide() } } ;
 * `items` : [{ colorIndex, value, dashed }] (les ronds posés sur le curseur).
 * Cotes de la planche v2 (393 × 300) : pleine largeur ; le fond du tracé va de 44 px au bord droit ; les
 * valeurs s'étalent de 12 px du haut à 8 px (pas de 4 °C) ou 16 px (pas de 2 °C) du bas du fond ; les repères
 * de l'axe vertical sont à 16 px du bord gauche ; le temps s'arrête 16 px avant le bord droit.
 */
export function tempChart(series, start, end, { width = 393, height = 300 } = {}) {
  const pad = { l: 44, r: 16, t: 12, b: 16 };
  const svg = el("svg", { viewBox: `0 0 ${width} ${height}`, class: "chart tchart", role: "img", "aria-label": "Courbes de température" });
  const plotW = width - pad.l - pad.r;
  const plotH = height - pad.b;
  const x = (t) => pad.l + ((t - start) / (end - start)) * plotW;
  const range = periodRange(series.flatMap((s) => s.segments.flat()));
  const api = {
    svg,
    xOf: x,
    tAt: (px) => start + ((Math.min(Math.max(px, pad.l), width - pad.r) - pad.l) / plotW) * (end - start),
    cursor: { show() {}, hide() {} },
    hasData: range !== null,
  };
  if (!range) {
    svg.appendChild(el("text", { x: width / 2, y: height / 2, "text-anchor": "middle" }, series.length ? "Aucune mesure sur cette période" : "Aucune courbe affichée"));
    return api;
  }
  svg.appendChild(el("rect", { class: "plotbg", x: pad.l, y: 0, width: width - pad.l, height: plotH }));
  const axis = axisRange(range.lo, range.hi);
  const top = pad.t;
  const bottom = plotH - (axis.step >= 4 ? 8 : 16);
  const y = (v) => top + (1 - (v - axis.min) / (axis.max - axis.min)) * (bottom - top);
  for (const v of axis.marks) {
    svg.appendChild(el("line", { class: "grid", x1: pad.l, x2: width, y1: y(v).toFixed(1), y2: y(v).toFixed(1) }));
    svg.appendChild(el("text", { x: 16, y: (y(v) + 4).toFixed(1), "text-anchor": "start" }, yLabel(v, axis.step)));
  }
  const { marks: xm, step } = roundMarks(start, end);
  for (const t of xm) svg.appendChild(el("line", { class: "grid", x1: x(t).toFixed(1), x2: x(t).toFixed(1), y1: 0, y2: plotH }));
  if (step >= 86400) {
    // Une semaine : le jour de semaine, centré sur son jour.
    for (const d of dayBands(start, end, xm)) svg.appendChild(el("text", { x: (pad.l + d.fraction * plotW).toFixed(1), y: height - 2, "text-anchor": "middle" }, weekdayLabel(d.t)));
  } else {
    // Pas assez de place pour tous les repères : un sur deux, un sur trois…
    const labelW = step >= 3600 ? 34 : 40;
    const every = Math.max(1, Math.ceil((labelW + 6) / Math.max(1, (plotW * step) / (end - start))));
    xm.forEach((t, i) => {
      if (i % every !== 0) return;
      // Un repère trop près du bord droit s'aligne sur ce bord plutôt que de déborder.
      const over = x(t) + labelW / 2 > width;
      svg.appendChild(el("text", { x: (over ? width : x(t)).toFixed(1), y: height - 2, "text-anchor": over ? "end" : "middle" }, axisLabel(t, step)));
    });
  }
  const lineClass = (s) => `line s${s.colorIndex}${s.dashed ? " dash" : ""}`;
  for (const s of series) {
    let d = "";
    for (const seg of s.segments) {
      if (seg.length === 1) {
        svg.appendChild(dot(`dot s${s.colorIndex}`, x(seg[0].at), y(seg[0].value), 5));
        continue;
      }
      d += seg.map((p, i) => `${i ? "L" : "M"}${x(p.at).toFixed(1)} ${y(p.value).toFixed(1)}`).join("");
    }
    if (d) svg.appendChild(el("path", { class: lineClass(s), d }));
    // Le marqueur de fin, rond plein de 8 : la valeur d'« maintenant ».
    const lastSeg = s.segments[s.segments.length - 1];
    const last = lastSeg?.[lastSeg.length - 1];
    if (last && lastSeg.length > 1) svg.appendChild(dot(`dot s${s.colorIndex}`, x(last.at), y(last.value)));
  }
  const line = el("line", { class: "cursor", y1: 0, y2: plotH, x1: 0, x2: 0, visibility: "hidden" });
  const dots = el("g", {});
  svg.append(line, dots);
  api.cursor = {
    show(t, items) {
      const cx = x(t);
      line.setAttribute("x1", cx.toFixed(1));
      line.setAttribute("x2", cx.toFixed(1));
      line.setAttribute("visibility", "visible");
      dots.replaceChildren(...items.filter((i) => i.value !== null).map((i) => dot(`dot s${i.colorIndex}`, cx, y(i.value))));
    },
    hide() {
      line.setAttribute("visibility", "hidden");
      dots.replaceChildren();
    },
  };
  return api;
}

// ---------------------------------------------------------------------------
// Page Consommation : une barre par jour ou par mois
// ---------------------------------------------------------------------------

/** L'axe vertical d'un histogramme : de 0 à un maximum rond, trois ou quatre repères. `max` ≤ 0 : 0 à 1. */
export function barScale(max) {
  const top = Math.max(max, 0) || 1;
  const step = niceStep(top, 4);
  const yMax = Math.ceil((top - 1e-9) / step) * step;
  const marks = [];
  for (let v = 0; v <= yMax + 1e-9; v += step) marks.push(Math.round(v * 1000) / 1000);
  return { max: yMax, step, marks };
}

/** Une étiquette sur `every` sous l'axe : assez de place pour chacune (environ 28 px), la dernière toujours. */
export const labelEvery = (count, plotW, labelW = 28) => Math.max(1, Math.ceil((labelW * count) / Math.max(1, plotW)));

/**
 * bars : [{ label, title, value (nombre ou null : pas de relevé) }] ; rend un <svg> adaptatif, pleine largeur,
 * à coins droits (charte v2) : fond de tracé `surface`, traits de repère `line`, barres de la couleur de série 1.
 * Les repères sont des nombres seuls (l'unité est dans le titre). Chaque barre a un <title> (« sam. 6 déc. : 12,3 kWh »).
 */
export function barChart(bars, { width = 393, height = 220, unit = "kWh", ariaLabel = "Consommation" } = {}) {
  const pad = { l: 44, r: 16, t: 12, b: 24 };
  const svg = el("svg", { viewBox: `0 0 ${width} ${height}`, class: "chart bars", role: "img", "aria-label": ariaLabel });
  const known = bars.filter((b) => Number.isFinite(b.value));
  if (!known.length) {
    svg.appendChild(el("text", { x: width / 2, y: height / 2, "text-anchor": "middle" }, "Aucun relevé sur cette période"));
    return svg;
  }
  const plotW = width - pad.l - pad.r;
  const plotH = height - pad.b;
  svg.appendChild(el("rect", { class: "plotbg", x: pad.l, y: 0, width: width - pad.l, height: plotH }));
  const scale = barScale(Math.max(...known.map((b) => b.value)));
  const y = (v) => pad.t + (1 - v / scale.max) * (plotH - pad.t);
  const fmt = (v) => (scale.step < 1 ? v.toFixed(1).replace(".", ",") : v.toFixed(0));
  for (const v of scale.marks) {
    svg.appendChild(el("line", { class: "grid", x1: pad.l, x2: width, y1: y(v).toFixed(1), y2: y(v).toFixed(1) }));
    svg.appendChild(el("text", { x: 16, y: (y(v) + 4).toFixed(1), "text-anchor": "start" }, fmt(v)));
  }
  const slot = plotW / bars.length;
  const barW = Math.max(1, slot * 0.7);
  const every = labelEvery(bars.length, plotW);
  bars.forEach((b, i) => {
    const cx = pad.l + slot * (i + 0.5);
    if (Number.isFinite(b.value)) {
      const top = y(b.value);
      const rect = el("rect", { class: "bar s1", x: (cx - barW / 2).toFixed(1), y: top.toFixed(1), width: barW.toFixed(1), height: Math.max(0, y(0) - top).toFixed(1) });
      const text = `${b.value.toLocaleString("fr-FR", { maximumFractionDigits: 1 })} ${unit}`;
      rect.appendChild(el("title", {}, b.title ? `${b.title} : ${text}` : text));
      svg.appendChild(rect);
    }
    if ((bars.length - 1 - i) % every === 0) svg.appendChild(el("text", { x: cx.toFixed(1), y: height - 6, "text-anchor": "middle" }, b.label));
  });
  return svg;
}

// ---------------------------------------------------------------------------
// Page Consommation : électricité, gaz, maison vide et température dehors sur un graphique
// ---------------------------------------------------------------------------

/** L'opacité du fond d'un jour selon la part du temps où la maison était vide (0 : aucun fond). */
export const awayOpacity = (share) => (Number.isFinite(share) && share > 0 ? Math.round((0.06 + 0.3 * Math.min(1, share)) * 1000) / 1000 : 0);

/**
 * entries : [{ key, label, title, electricity, gas (kWh ou null), away (0 à 1 ou null), temp: { mean } | null }] ;
 * show : { electricity, gas, away, temp } (séries cochées). Rend { svg, hasData, indexAt(px), cursor: { show(i), hide() } }.
 * Barres à coins droits (électricité `s1`, gaz `s2` ; les deux cochées : deux bandes, chacune avec son axe des kWh à
 * gauche, repères à 16 px du bord), fond par jour d'opacité proportionnelle à la part du temps vide (`.away`), température
 * moyenne en tirets (`s0`, comme « À l'extérieur » de Températures) sur un axe en °C à droite. Un jour inconnu n'a
 * rien : ni barre, ni fond, ni point (la courbe est coupée).
 */
export function comboChart(entries, show, { width = 393, height = 260, ariaLabel = "Consommation" } = {}) {
  const fin = Number.isFinite;
  const tempOn = show.temp && entries.some((d) => d.temp && fin(d.temp.mean));
  const pad = { l: 44, r: tempOn ? 40 : 16, t: 12, b: 24 };
  const svg = el("svg", { viewBox: `0 0 ${width} ${height}`, class: "chart combo", role: "img", "aria-label": ariaLabel });
  const plotW = width - pad.l - pad.r;
  const plotH = height - pad.b;
  const slot = plotW / Math.max(1, entries.length);
  const cx = (i) => pad.l + slot * (i + 0.5);
  const api = {
    svg,
    hasData: false,
    indexAt: (px) => Math.min(entries.length - 1, Math.max(0, Math.floor((px - pad.l) / slot))),
    cursor: { show() {}, hide() {} },
  };
  const fluids = ["electricity", "gas"].filter((f) => show[f] && entries.some((d) => fin(d[f])));
  const awayOn = show.away && entries.some((d) => awayOpacity(d.away) > 0);
  if (!fluids.length && !tempOn && !awayOn) {
    svg.appendChild(el("text", { x: width / 2, y: height / 2, "text-anchor": "middle" }, entries.some((d) => fin(d.electricity) || fin(d.gas) || d.temp || fin(d.away)) ? "Aucune série affichée" : "Aucun relevé sur cette période"));
    return api;
  }
  api.hasData = true;
  svg.appendChild(el("rect", { class: "plotbg", x: pad.l, y: 0, width: width - pad.l, height: plotH }));
  // Le fond des jours vides, sous tout le reste.
  if (awayOn) {
    entries.forEach((d, i) => {
      const o = awayOpacity(d.away);
      if (o > 0) svg.appendChild(el("rect", { class: "away", x: (pad.l + slot * i).toFixed(1), y: 0, width: slot.toFixed(2), height: plotH, "fill-opacity": o }));
    });
  }
  // Les barres : une bande par fluide, chacune avec son axe des kWh (le gaz pèse souvent dix fois l'électricité :
  // sur un axe commun, l'électricité serait illisible). Deux fluides : l'électricité en haut, le gaz en bas.
  const barW = Math.max(1, slot * 0.7);
  const half = (plotH - pad.t) / 2;
  const bands = fluids.length === 2 ? [[fluids[0], pad.t, pad.t + half - 8], [fluids[1], pad.t + half + 12, plotH]] : fluids.map((f) => [f, pad.t, plotH]);
  for (const [f, top, bottom] of bands) {
    const scale = barScale(Math.max(0, ...entries.map((d) => (fin(d[f]) ? d[f] : 0))));
    const y = (v) => top + (1 - v / scale.max) * (bottom - top);
    const fmt = (v) => (scale.step < 1 ? v.toFixed(1).replace(".", ",") : v.toFixed(0));
    // Dans une bande étroite, un repère sur deux (le zéro et le haut toujours).
    const marks = bands.length > 1 && scale.marks.length > 3 ? scale.marks.filter((_, i, all) => i === 0 || i === all.length - 1 || i % 2 === 0) : scale.marks;
    for (const v of marks) {
      svg.appendChild(el("line", { class: "grid", x1: pad.l, x2: width - pad.r, y1: y(v).toFixed(1), y2: y(v).toFixed(1) }));
      svg.appendChild(el("text", { x: 16, y: (y(v) + 4).toFixed(1), "text-anchor": "start" }, fmt(v)));
    }
    entries.forEach((d, i) => {
      if (!fin(d[f])) return;
      const yv = y(d[f]);
      const rect = el("rect", { class: `bar ${f === "gas" ? "s2" : "s1"}`, x: (cx(i) - barW / 2).toFixed(1), y: yv.toFixed(1), width: barW.toFixed(2), height: Math.max(0, y(0) - yv).toFixed(1) });
      rect.appendChild(el("title", {}, `${d.title ?? d.label} : ${d[f].toLocaleString("fr-FR", { maximumFractionDigits: 1 })} kWh (${f === "gas" ? "gaz" : "électricité"})`));
      svg.appendChild(rect);
    });
  }
  // La température : son axe à droite (°C), une ligne coupée sur les jours inconnus.
  let yt = null;
  if (tempOn) {
    const temps = entries.filter((d) => d.temp && fin(d.temp.mean)).map((d) => d.temp.mean);
    const axis = axisRange(Math.min(...temps), Math.max(...temps));
    yt = (v) => pad.t + (1 - (v - axis.min) / (axis.max - axis.min)) * (plotH - pad.t - 8);
    for (const v of axis.marks) svg.appendChild(el("text", { class: "taxis", x: width - 4, y: (yt(v) + 4).toFixed(1), "text-anchor": "end" }, yLabel(v, axis.step)));
    let path = "";
    let prev = false;
    entries.forEach((d, i) => {
      if (!d.temp || !fin(d.temp.mean)) { prev = false; return; }
      const alone = !(entries[i - 1]?.temp && fin(entries[i - 1].temp.mean)) && !(entries[i + 1]?.temp && fin(entries[i + 1].temp.mean));
      if (alone) svg.appendChild(dot("dot s0", cx(i), yt(d.temp.mean), 5));
      path += `${prev ? "L" : "M"}${cx(i).toFixed(1)} ${yt(d.temp.mean).toFixed(1)}`;
      prev = true;
    });
    if (path) svg.appendChild(el("path", { class: "line s0 dash", d: path }));
  }
  // Les étiquettes des jours (ou des mois), la dernière toujours.
  const every = labelEvery(entries.length, plotW);
  entries.forEach((d, i) => {
    if ((entries.length - 1 - i) % every === 0) svg.appendChild(el("text", { x: cx(i).toFixed(1), y: height - 6, "text-anchor": "middle" }, d.label));
  });
  // Le curseur : le jour sous le doigt, encadré, et un rond sur la température.
  const band = el("rect", { class: "pick", x: 0, y: 0, width: slot.toFixed(2), height: plotH, visibility: "hidden" });
  const marks = el("g", {});
  svg.append(band, marks);
  api.cursor = {
    show(i) {
      const d = entries[i];
      if (!d) return;
      band.setAttribute("x", (pad.l + slot * i).toFixed(1));
      band.setAttribute("visibility", "visible");
      marks.replaceChildren(...(yt && d.temp && fin(d.temp.mean) ? [dot("dot s0", cx(i), yt(d.temp.mean))] : []));
    },
    hide() {
      band.setAttribute("visibility", "hidden");
      marks.replaceChildren();
    },
  };
  return api;
}
