// Page Plan (lecture seule) : les pièces dessinées en SVG plein cadre, teintées par palier de température,
// les appareils posés dessus (une pastille de 36 pt et le nom seul dessous ; une valeur seulement quand
// l'état est anormal), zoom au pincement (ou à la molette), déplacement au doigt, double toucher pour
// recentrer (pointer events). Le segment d'étages n'existe qu'à partir de deux étages.
// Tout est construit par le DOM (createElementNS, textContent, setAttribute) : aucune donnée de la
// maison n'est jamais passée à innerHTML (seuls les pictogrammes, des chaînes fixes, le sont).
// Les pièces sont dessinées dans un groupe à l'échelle du plan (mètres) ; les objets et les noms
// restent à taille d'écran constante, posés au bon endroit : ils restent lisibles et touchables.
import { ICONS, shutterIcon } from "./icons.js";
import { ASSUMED_NOTE, formatTemperature, isStale, position, roomAverages, symbolOf, tempClass, tileOf } from "./tiles.js";

const NS = "http://www.w3.org/2000/svg";
export const EMPTY_TITLE = "Aucun plan";
export const EMPTY_TEXT = "Dessinez-le sur le Mac.";

const R = 18; // rayon d'une pastille d'appareil (ronde, 36 pt ; la cible tactile, invisible, en fait 48)
const HIT = 24; // rayon de la cible tactile
// Marge autour du plan à l'ajustement (px) : le plan, sans cadre, va presque d'un bord à l'autre ; une pastille posée sur
// un mur du bord (volet, fenêtre) et son nom restent entiers à l'écran.
export const PAD = R + 8;
const EDGE = R + 2; // une pastille garde au moins 2 px entre son bord et le bord du cadre
const GAP = 4; // écart minimal entre deux pastilles voisines (px)
const MAX_SHIFT = 3 * R; // une pastille n'est jamais écartée de plus de 54 px de sa vraie place
const MARGIN_M = 0; // les pièces vont jusqu'à la marge du cadre (PAD)
const PHONE_W = 700; // au plus : cadre de téléphone (le plan est ajusté à la largeur, aligné en haut)
const MAX_FIT = 90; // pas plus de 90 px par mètre à l'ajustement
const ZOOM_OUT = 0.6; // jusqu'à 0,6 fois l'ajustement
const ZOOM_IN = 14; // jusqu'à 14 fois l'ajustement
const KEEP_PX = 56; // une part du plan reste toujours à l'écran
const TAP_SLOP = 8; // en dessous, un doigt qui bouge reste un tap
const DOUBLE_TAP_MS = 320; // deux touchers sur le fond, plus proches que cela : recentrer
const NAME_OFF = 16; // du bord bas de la pastille à la ligne de base de son nom
const VALUE_OFF = NAME_OFF + 14; // et à celle de la valeur d'un état anormal

// ---------------------------------------------------------------------------
// Géométrie (pure, essayée par plan.test.mjs)
// ---------------------------------------------------------------------------

/** Rectangle { x0, y0, x1, y1 } (m) qui contient les pièces et les objets de l'étage, ou null. */
export function boundsOf(floor) {
  let b = null;
  const add = (x0, y0, x1, y1) => {
    if (![x0, y0, x1, y1].every(Number.isFinite)) return;
    b = b ? { x0: Math.min(b.x0, x0), y0: Math.min(b.y0, y0), x1: Math.max(b.x1, x1), y1: Math.max(b.y1, y1) } : { x0, y0, x1, y1 };
  };
  for (const r of floor?.rooms ?? []) add(r.x, r.y, r.x + r.w, r.y + r.h);
  for (const i of floor?.items ?? []) add(i.x, i.y, i.x, i.y);
  if (!b) return null;
  return { x0: b.x0 - MARGIN_M, y0: b.y0 - MARGIN_M, x1: b.x1 + MARGIN_M, y1: b.y1 + MARGIN_M };
}

/**
 * Vue d'ajustement : { s (px/m), tx, ty (px) }, avec `pad` px de marge (PAD par défaut).
 * Sur téléphone (cadre de 700 px de large au plus) le plan est ajusté à la LARGEUR (moins la marge), aligné en haut ;
 * plus haut que la vue, il se fait glisser au doigt ; plus court, le fond reste dessous. Sur une tablette ou un
 * ordinateur, il tient entier dans le cadre, centré.
 */
export function fitView(bounds, w, h, pad = PAD) {
  const bw = Math.max(bounds.x1 - bounds.x0, 1);
  const bh = Math.max(bounds.y1 - bounds.y0, 1);
  if (w <= PHONE_W) {
    const s = Math.max(1, (w - 2 * pad) / bw);
    return { s, tx: pad - bounds.x0 * s, ty: pad - bounds.y0 * s };
  }
  const s = Math.max(1, Math.min(MAX_FIT, (w - 2 * pad) / bw, (h - 2 * pad) / bh));
  return { s, tx: (w - bw * s) / 2 - bounds.x0 * s, ty: (h - bh * s) / 2 - bounds.y0 * s };
}

/**
 * Vue d'ouverture : le plan entier, centré (l'ajustement complet), comme la maquette Web-Plan.
 * Le zoom et le glissement viennent ensuite, au doigt ou aux boutons.
 */
export function initialView(bounds, w, h) {
  return fitView(bounds, w, h);
}

export const limitsFor = (fit) => ({ min: fit.s * ZOOM_OUT, max: fit.s * ZOOM_IN });

/** Ramène la vue dans les limites : échelle bornée, et un bout du plan toujours visible. */
export function clampView(view, bounds, w, h, limits) {
  const s = Math.max(limits.min, Math.min(limits.max, view.s));
  const keepX = Math.min(KEEP_PX, w / 2);
  const keepY = Math.min(KEEP_PX, h / 2);
  const left = bounds.x0 * s;
  const right = bounds.x1 * s;
  const top = bounds.y0 * s;
  const bottom = bounds.y1 * s;
  // Le bord droit du plan ne passe pas à gauche de keepX, le gauche pas à droite de w - keepX.
  const tx = Math.max(keepX - right, Math.min(w - keepX - left, view.tx));
  const ty = Math.max(keepY - bottom, Math.min(h - keepY - top, view.ty));
  return { s, tx, ty };
}

/** Change l'échelle en gardant fixe le point d'écran (px, py). */
export function zoomAt(view, factor, px, py) {
  const s = view.s * factor;
  const wx = (px - view.tx) / view.s;
  const wy = (py - view.ty) / view.s;
  return { s, tx: px - wx * s, ty: py - wy * s };
}

/** Pincement : le point du plan qui était sous le milieu de départ suit le milieu actuel. */
export function pinchView(start, d0, mid0, d1, mid1) {
  const s = start.s * (d0 > 0 ? d1 / d0 : 1);
  const wx = (mid0.x - start.tx) / start.s;
  const wy = (mid0.y - start.ty) / start.s;
  return { s, tx: mid1.x - wx * s, ty: mid1.y - wy * s };
}

/**
 * Écarte des pastilles qui se chevauchent à l'écran. `points` : [{ x, y, mobility }] (px ; `mobility` > 0, un objet
 * décoratif bouge plus qu'un appareil). Deux pastilles se gênent quand leurs carrés de côté `d` se chevauchent : la
 * paire s'écarte sur l'axe où il faut bouger le moins, selon la mobilité de chacune. `obstacles` : rectangles fixes
 * { x0, y0, x1, y1 } (les noms de pièce) dont les pastilles sortent ; `box` : bornes des centres ; `maxShift` : au plus
 * ce déplacement par rapport à la vraie place, sur chaque axe. Rend [{ x, y }] dans le même ordre (fonction pure).
 */
export function spreadPoints(points, d, { obstacles = [], box = null, maxShift = Infinity, iterations = 32 } = {}) {
  const p = points.map((q) => ({ x: q.x, y: q.y }));
  const half = d / 2;
  const keep = (q, i) => {
    const o = points[i];
    q.x = Math.max(o.x - maxShift, Math.min(o.x + maxShift, q.x));
    q.y = Math.max(o.y - maxShift, Math.min(o.y + maxShift, q.y));
    if (box) {
      q.x = box.x0 > box.x1 ? (box.x0 + box.x1) / 2 : Math.max(box.x0, Math.min(box.x1, q.x));
      q.y = box.y0 > box.y1 ? (box.y0 + box.y1) / 2 : Math.max(box.y0, Math.min(box.y1, q.y));
    }
  };
  p.forEach(keep);
  for (let it = 0; it < iterations; it++) {
    let moved = false;
    for (let i = 0; i < p.length; i++) {
      for (let j = i + 1; j < p.length; j++) {
        const dx = p[j].x - p[i].x;
        const dy = p[j].y - p[i].y;
        const ox = d - Math.abs(dx);
        const oy = d - Math.abs(dy);
        if (ox <= 0.01 || oy <= 0.01) continue;
        moved = true;
        const mi = points[i].mobility ?? 1;
        const mj = points[j].mobility ?? 1;
        const si = mi / (mi + mj);
        const sj = 1 - si;
        // Deux pastilles au même endroit : la seconde part vers la droite.
        if (ox <= oy) {
          const dir = dx >= 0 ? 1 : -1;
          p[i].x -= dir * ox * si;
          p[j].x += dir * ox * sj;
        } else {
          const dir = dy >= 0 ? 1 : -1;
          p[i].y -= dir * oy * si;
          p[j].y += dir * oy * sj;
        }
      }
    }
    for (const q of p) {
      for (const o of obstacles) {
        const left = q.x + half - o.x0;
        const right = o.x1 - (q.x - half);
        const up = q.y + half - o.y0;
        const down = o.y1 - (q.y - half);
        const m = Math.min(left, right, up, down);
        if (m <= 0.01) continue;
        moved = true;
        if (m === left) q.x -= left;
        else if (m === right) q.x += right;
        else if (m === up) q.y -= up;
        else q.y += down;
      }
    }
    p.forEach(keep);
    if (!moved) break;
  }
  return p;
}

/** Les paires d'indices de `p` ([{ x, y }]) dont les carrés de côté `d` se chevauchent encore. */
export function overlaps(p, d) {
  const out = [];
  for (let i = 0; i < p.length; i++) {
    for (let j = i + 1; j < p.length; j++) {
      if (Math.abs(p[j].x - p[i].x) < d - 0.5 && Math.abs(p[j].y - p[i].y) < d - 0.5) out.push([i, j]);
    }
  }
  return out;
}

/** Étage à montrer d'abord : le premier qui a des pièces ou des objets. */
export function firstFilledFloor(plan) {
  const floors = plan?.floors ?? [];
  const i = floors.findIndex((f) => (f.rooms?.length ?? 0) + (f.items?.length ?? 0) > 0);
  return i < 0 ? 0 : i;
}

export const planIsEmpty = (plan) => !(plan?.floors ?? []).some((f) => (f.rooms?.length ?? 0) + (f.items?.length ?? 0) > 0);

// ---------------------------------------------------------------------------
// Dessin
// ---------------------------------------------------------------------------

const el = (tag, attrs, className) => {
  const n = document.createElementNS(NS, tag);
  if (className) n.setAttribute("class", className);
  for (const [k, v] of Object.entries(attrs ?? {})) n.setAttribute(k, String(v));
  return n;
};
const html = (tag, className, text) => {
  const n = document.createElement(tag);
  if (className) n.className = className;
  if (text !== undefined) n.textContent = text;
  return n;
};
const textW = (text, px) => text.length * px * 0.55; // largeur estimée d'un texte (px)
const hit = (a, b) => a.x0 < b.x1 && b.x0 < a.x1 && a.y0 < b.y1 && b.y0 < a.y1;
const NAME_MIN = 14; // un nom d'appareil est d'abord réduit à 14 caractères, puis allongé s'il a la place
const short = (text, n = NAME_MIN) => (text.length > n ? `${text.slice(0, n - 1).trimEnd()}…` : text);

/** Les versions plus longues d'un nom coupé, de la plus longue à la plus courte : [] s'il est déjà entier. */
export const longerNames = (full) => (full.length <= NAME_MIN ? [] : [full, ...[32, 26, 22, 18].filter((n) => n < full.length).map((n) => short(full, n))]);

/**
 * Le volet qui équipe une porte ou une fenêtre du plan (`plan.shutters` : [{ id (l'objet), node_id
 * (le volet) }], des identifiants en texte), avec son état : « ouvert », « fermé » ou « inconnu »
 * (extension éteinte, volet injoignable, jamais commandé). Pour un volet RTS (Somfy), l'état est le
 * dernier ordre donné par Ostal. `null` : pas de volet sur cette ouverture.
 */
export function shutterState(plan, devices, itemId) {
  const link = (plan?.shutters ?? []).find((l) => String(l.id) === String(itemId));
  if (!link) return null;
  const id = String(link.node_id);
  const dev = devices?.get?.(id);
  const p = dev && !isStale(dev) ? position(dev) : null;
  const state = p == null ? "unknown" : p > 0 ? "open" : "closed";
  const text = state === "open" ? "Volet ouvert" : state === "closed" ? "Volet fermé" : "Volet : état inconnu";
  return { id, name: dev?.info?.name ?? "Volet", state, text, aria: `${text}, ${ASSUMED_NOTE}` };
}

/** Sous le nom d'une pastille : rien, sauf un état anormal (« Ne répond plus », « Pile faible », une
 *  ouverture ouverte) ; la valeur ordinaire est dans la tuile et dans la fiche. */
export function abnormalText(t) {
  if (t.small?.kind === "err") return t.small.text;
  if (t.lowBattery) return "Pile faible";
  if (t.valueWarn) return t.value ?? "";
  return "";
}

const DECOR_ICONS = {
  Door: ICONS.doorClosed, Window: ICONS.windowClosed, Light: ICONS.lightOff, Plug: ICONS.plugOff,
  Thermometer: ICONS.thermometer, Button: ICONS.button,
};
const decorIcon = (symbol) => planIcon(symbol, false, symbol === "Shutter" ? shutterIcon(null) : DECOR_ICONS[symbol] ?? ICONS.generic);

/** Le pictogramme d'une pastille : celui des maquettes (trait de 1,75 sur une grille de 24) quand il existe,
 *  sinon `fallback`. Une porte ouverte garde son dessin de porte ouverte ; la pastille orange dit le reste. */
const PLAN_ICONS = { Light: "rowLight", Plug: "rowPlug", Shutter: "rowShutter", Door: "rowDoor", Window: "rowWindow", Thermometer: "rowThermo", Button: "rowButton" };
function planIcon(symbol, open, fallback) {
  const name = symbol === "Door" && open ? "rowDoorOpen" : PLAN_ICONS[symbol];
  return (name && ICONS[name]) || fallback;
}

/** Pose un pictogramme (chaîne SVG fixe) dans le groupe, centré sur l'origine. */
function setIcon(group, icon) {
  if (group._icon === icon) return;
  group._icon = icon;
  group.innerHTML = icon;
  const svg = group.firstElementChild;
  if (svg) for (const [k, v] of [["x", -10], ["y", -10], ["width", 20], ["height", 20]]) svg.setAttribute(k, String(v));
}

/** Cône ou rectangle du champ d'une caméra, en mètres, orienté vers le haut (0 degré). */
function fovPath(kind) {
  const range = Math.max(0.5, Math.min(50, Number(kind.range) || 3));
  const fov = Math.max(10, Math.min(180, Number(kind.fov) || 90));
  const half = (fov / 2) * (Math.PI / 180);
  const sx = range * Math.sin(half);
  const sy = -range * Math.cos(half);
  if (kind.shape === "Rectangle") return `M${-sx} 0H${sx}V${-range}H${-sx}Z`;
  return `M0 0L${-sx} ${sy}A${range} ${range} 0 0 1 ${sx} ${sy}Z`;
}

/**
 * Monte le plan dans `root`. `ctx` : { getPlan, getDevices (Map id -> appareil), getCameras,
 * getExpect(id) (commande en cours), loaded (booléen), onOpenDevice(id), onOpenCameras(),
 * floorId (facultatif : l'identifiant de l'étage vu en dernier, gardé par Maison), onFloor(id) (facultatif :
 * appelé quand on choisit un étage), floorsHost (facultatif : l'élément qui reçoit le segment d'étages, la barre
 * d'outils de Maison ; sinon il est en haut du plan) }. Un étage disparu ramène au premier étage non vide.
 * Rend { update(), destroy() } ; update() se rappelle à chaque changement d'état.
 */
export function mountPlan(root, ctx) {
  const wrap = html("div", "plan");
  // Les étages : un segment en haut, seulement s'il y en a au moins deux.
  const floorsBox = html("div", "segment plan-floors");
  floorsBox.setAttribute("role", "group");
  floorsBox.setAttribute("aria-label", "Étage");
  floorsBox.hidden = true;
  const stage = html("div", "plan-stage");
  const svg = el("svg", { role: "group", "aria-label": "Plan de la maison", tabindex: 0 }, "plan-svg");
  const world = el("g");
  const layer = el("g");
  svg.append(world, layer);
  const message = html("div", "empty-state plan-empty");
  message.hidden = true;
  stage.append(svg, message);
  if (ctx.floorsHost) {
    ctx.floorsHost.appendChild(floorsBox);
    wrap.append(stage);
  } else wrap.append(floorsBox, stage);
  root.appendChild(wrap);

  // L'étage choisi est retenu par son identifiant (les étages peuvent être réordonnés ou retirés sur le Mac).
  let chosenFloor = ctx.floorId != null ? String(ctx.floorId) : null;
  const floorIndexOf = (plan) => {
    const i = chosenFloor == null ? -1 : (plan?.floors ?? []).findIndex((f) => String(f.id) === chosenFloor);
    return i < 0 ? firstFilledFloor(plan) : i;
  };
  let floorIndex = floorIndexOf(ctx.getPlan());
  let signature = null;
  let bounds = null;
  let fit = null;
  let limits = null;
  let view = null;
  let fitted = true;
  let size = { w: 0, h: 0 };
  let items = []; // { node, x, y, update(), ... }
  let labels = []; // { node, x, y, room }
  let rooms = []; // { node, room, key }
  let destroyed = false;
  let raf = 0;

  // ---- pastilles et étiquettes qui ne se chevauchent pas ----
  // Les pastilles gardent leur taille d'écran : à l'ajustement, deux appareils proches se toucheraient. Elles
  // s'écartent donc (au plus MAX_SHIFT, un objet décoratif d'abord) et restent dans le cadre ; en zoomant, chacune
  // revient à sa vraie place. Les noms de pièce prennent un coin libre, et les pastilles s'écartent d'eux. Le nom
  // court d'un appareil (puis sa valeur) disparaît quand il en toucherait un autre : les appareils allumés ou
  // injoignables passent d'abord, les objets décoratifs en dernier. En zoomant, tout revient.
  const widthOf = (node, px) => {
    const t = node.textContent;
    const known = (node._widths ??= new Map()); // un nom essaie plusieurs longueurs à chaque pose : on ne mesure qu'une fois
    if (!known.has(t)) {
      let w = 0;
      try { w = node.getComputedTextLength?.() ?? 0; } catch { /* pas encore dessiné */ }
      if (!(w > 0)) return textW(t, px);
      known.set(t, w);
    }
    return known.get(t);
  };
  const area = (a, b) => Math.max(0, Math.min(a.x1, b.x1) - Math.max(a.x0, b.x0)) * Math.max(0, Math.min(a.y1, b.y1) - Math.max(a.y0, b.y0));
  const square = (q, r) => ({ x0: q.x - r, y0: q.y - r, x1: q.x + r, y1: q.y + r });

  const placeLabels = (blockers) => {
    const boxes = [];
    for (const l of labels) {
      const left = view.tx + view.s * l.x;
      const top = view.ty + view.s * l.y;
      const shown = view.s * l.w >= 70;
      l.node.style.visibility = shown ? "visible" : "hidden";
      if (!shown) continue;
      const w = widthOf(l.node, 13);
      const right = left + view.s * l.w;
      const bottom = top + view.s * l.h;
      // En haut à gauche, puis en bas à gauche, en haut à droite, en bas à droite : le premier coin libre, sinon le
      // moins encombré.
      const spots = [
        { anchor: "start", x: left + 12, y: top + 22, x0: left + 12 },
        { anchor: "start", x: left + 12, y: bottom - 10, x0: left + 12 },
        { anchor: "end", x: right - 12, y: top + 22, x0: right - 12 - w },
        { anchor: "end", x: right - 12, y: bottom - 10, x0: right - 12 - w },
      ];
      const boxOf = (c) => ({ x0: c.x0 - 2, y0: c.y - 14, x1: c.x0 + w + 2, y1: c.y + 5 });
      const fits = (c) => c.x0 + w <= right && c.y - 14 >= top - 2 && c.y + 4 <= bottom + 2;
      const cost = (c) => (fits(c) ? 0 : 1e6) + [...blockers, ...boxes].reduce((sum, o) => sum + area(o, boxOf(c)), 0);
      const spot = spots.reduce((best, c) => (cost(c) < cost(best) ? c : best), spots[0]);
      l.node.setAttribute("text-anchor", spot.anchor);
      l.node.setAttribute("x", String(spot.x));
      l.node.setAttribute("y", String(spot.y));
      boxes.push(boxOf(spot));
    }
    return boxes;
  };

  const layout = () => {
    const d = 2 * R + GAP;
    const inset = EDGE - PAD; // marge plus petite que EDGE : la pastille déborde un peu du plan, jamais du cadre
    const box = {
      x0: view.tx + view.s * bounds.x0 + inset, x1: view.tx + view.s * bounds.x1 - inset,
      y0: view.ty + view.s * bounds.y0 + inset, y1: view.ty + view.s * bounds.y1 - inset,
    };
    const real = items.map((i) => ({ x: view.tx + view.s * i.x, y: view.ty + view.s * i.y, mobility: i.decor ? 3 : 1 }));
    let at = spreadPoints(real, d, { box, maxShift: MAX_SHIFT });
    const labelBoxes = placeLabels(at.map((q) => square(q, R + 2)));
    if (labelBoxes.some((b) => at.some((q) => area(b, square(q, R + 2)) > 0))) at = spreadPoints(real, d, { obstacles: labelBoxes, box, maxShift: MAX_SHIFT });
    // Ce qui se touche encore malgré tout : l'objet décoratif s'efface (il revient en zoomant).
    const hidden = new Set();
    for (const [a, b] of overlaps(at, 2 * R + 1)) {
      if (hidden.has(a) || hidden.has(b)) continue;
      if (items[b].decor) hidden.add(b);
      else if (items[a].decor) hidden.add(a);
    }
    const placed = [...labelBoxes];
    items.forEach((i, n) => {
      i.node.style.visibility = hidden.has(n) ? "hidden" : "";
      i.node.setAttribute("transform", `translate(${at[n].x} ${at[n].y})`);
      if (!hidden.has(n)) placed.push(square(at[n], R + 2));
    });
    const rank = (n) => (items[n].decor ? 2 : /\b(lit|warn|err)\b/.test(items[n].node.getAttribute("class") ?? "") ? 0 : 1);
    const order = items.map((_, n) => n).sort((a, b) => rank(a) - rank(b) || a - b);
    const grow = []; // les noms affichés mais coupés : allongés ensuite, là où il reste de la place
    for (const n of order) {
      const i = items[n];
      const { x, y } = at[n];
      const [name, value] = i.texts.map(([node]) => node);
      if (i.full != null) name.textContent = short(i.full);
      const hasName = name.textContent !== "";
      const hasValue = value != null && value.textContent !== "";
      if (hidden.has(n) || !hasName) {
        name.style.visibility = "hidden";
        if (value) value.style.visibility = "hidden";
        continue;
      }
      // Le bloc du nom (et de la valeur) : centré sous la pastille, ramené dans le cadre ; au-dessus s'il sortait en bas.
      const lines = hasValue ? 2 : 1;
      let nameY = R + NAME_OFF;
      if (y + R + NAME_OFF + (lines - 1) * 14 + 4 > size.h - 2 && y - R - 6 - (lines - 1) * 14 - 12 >= 2) nameY = -R - 6 - (lines - 1) * 14;
      const measure = () => {
        const half = Math.max(widthOf(name, 12), hasValue ? widthOf(value, 12) : 0) / 2;
        const cx = x < 0 || x > size.w ? x : Math.max(half + 2, Math.min(size.w - half - 2, x));
        const blockBox = { x0: cx - half - 3, y0: y + nameY - 12, x1: cx + half + 3, y1: y + nameY + (lines - 1) * 14 + 4 }; // 3 px d'air de chaque côté
        return { half, cx, nameBox: lines === 1 ? blockBox : { ...blockBox, y1: y + nameY + 4 }, valueBox: { ...blockBox, y0: y + nameY + 2 } };
      };
      const put = (cx) => {
        for (const [node, dy] of [[name, 0], [value, 14]]) {
          if (!node) continue;
          node.setAttribute("x", String(cx - x));
          node.setAttribute("y", String(nameY + dy));
        }
      };
      const { cx, nameBox, valueBox } = measure();
      const nameOk = !placed.some((o) => hit(o, nameBox));
      put(cx);
      name.style.visibility = nameOk ? "visible" : "hidden";
      if (nameOk) placed.push(nameBox);
      let valueOk = false;
      if (value) {
        valueOk = nameOk && hasValue && !placed.some((o) => o !== nameBox && hit(o, valueBox)); // son propre nom, juste au-dessus, ne gêne pas
        value.style.visibility = valueOk ? "visible" : "hidden";
        if (valueOk) placed.push(valueBox);
      }
      if (nameOk && i.full != null && name.textContent !== i.full) grow.push({ n, i, name, measure, put, nameBox, valueBox: valueOk ? valueBox : null });
    }
    // Tous les noms courts sont posés : chacun s'allonge tant qu'il ne touche rien. Un nom long ne chasse donc jamais un
    // autre nom, et ne passe pas non plus sous une pastille voisine : on le lirait comme le sien.
    const under = items.map((_, n) => (hidden.has(n) ? null : { ...square(at[n], R + 2), y1: at[n].y + R + NAME_OFF + 4 }));
    for (const g of grow) {
      const others = placed.filter((o) => o !== g.nameBox && o !== g.valueBox);
      const blocked = [...others, ...under.filter((o, n) => o && n !== g.n)];
      const cut = g.name.textContent;
      const longer = longerNames(g.i.full).some((text) => {
        g.name.textContent = text;
        const m = g.measure();
        if (2 * m.half + 4 > size.w || blocked.some((o) => hit(o, m.nameBox) || (g.valueBox && hit(o, m.valueBox)))) return false;
        g.put(m.cx);
        placed.splice(0, placed.length, ...others, m.nameBox, ...(g.valueBox ? [m.valueBox] : []));
        return true;
      });
      if (!longer) g.name.textContent = cut;
    }
  };

  // ---- vue ----
  const apply = () => {
    raf = 0;
    if (destroyed || !view || !bounds) return;
    world.setAttribute("transform", `translate(${view.tx} ${view.ty}) scale(${view.s})`);
    layout();
  };
  const schedule = () => { if (!raf) raf = requestAnimationFrame(apply); };
  const setView = (next) => {
    view = bounds ? clampView(next, bounds, size.w, size.h, limits) : next;
    schedule();
  };
  const recenter = () => {
    if (!bounds || !size.w) return;
    fit = fitView(bounds, size.w, size.h);
    limits = limitsFor(fit);
    fitted = true;
    view = clampView(initialView(bounds, size.w, size.h), bounds, size.w, size.h, limits);
    schedule();
  };
  const zoomBy = (factor) => {
    if (!view) return;
    fitted = false;
    setView(zoomAt(view, factor, size.w / 2, size.h / 2));
  };
  const measure = () => {
    const r = svg.getBoundingClientRect();
    const w = Math.round(r.width);
    const h = Math.round(r.height);
    if (!w || !h || (w === size.w && h === size.h)) return;
    size = { w, h };
    svg.setAttribute("viewBox", `0 0 ${w} ${h}`);
    if (!bounds) return;
    const keep = view;
    fit = fitView(bounds, w, h);
    limits = limitsFor(fit);
    if (fitted || !keep) recenter();
    else setView(keep);
  };
  const observer = typeof ResizeObserver === "function" ? new ResizeObserver(measure) : null;
  observer?.observe(svg);

  // ---- construction ----
  const devices = () => ctx.getDevices();
  const setMessage = (title, text) => message.replaceChildren(html("strong", "", title), ...(text ? [html("p", "", text)] : []));

  function deviceItem(item) {
    const k = item.kind;
    const id = String(k.node_id);
    const group = el("g", { tabindex: 0, role: "button" }, "pi");
    group.dataset.id = id;
    const disc = el("circle", { r: R }, "pbg");
    const icon = el("g", {}, "pico");
    const value = el("text", { "text-anchor": "middle" }, "pval");
    const name = el("text", { "text-anchor": "middle" }, "pname");
    const body = el("g", {}, "pbody");
    body.append(disc, icon);
    group.append(el("circle", { r: HIT }, "phit"), body, name, value);
    const entry = {
      node: group, x: item.x, y: item.y, body, r: R, texts: [[name, R + NAME_OFF], [value, R + VALUE_OFF]],
      update() {
        const dev = devices().get(id);
        if (!dev) {
          group.setAttribute("class", "pi dim");
          setIcon(icon, ICONS.generic);
          value.textContent = "";
          entry.full = null;
          name.textContent = "";
          group.setAttribute("aria-label", "Appareil inconnu");
          return;
        }
        // Le pictogramme choisi sur le plan remplace celui de l'appareil ; une fenêtre se dit
        // par `opening` pour un capteur d'ouverture.
        const symbol = k.symbol ?? (dev.info.caps.contact && k.opening === "Window" ? "Window" : symbolOf(dev));
        const shown = symbol === dev.info.icon ? dev : { ...dev, info: { ...dev.info, icon: symbol } };
        const t = tileOf(shown, ctx.getExpect(id));
        group.setAttribute("class", `pi${t.lit ? " lit" : ""}${t.iconWarn || t.valueWarn || t.lowBattery ? " warn" : ""}${t.small?.kind === "err" ? " err" : ""}`);
        setIcon(icon, planIcon(symbol, t.iconWarn, t.icon));
        const shutter = shutterState(ctx.getPlan(), devices(), item.id);
        value.textContent = abnormalText(t);
        entry.full = dev.info.name;
        name.textContent = short(dev.info.name);
        group.setAttribute("aria-label", [dev.info.name, t.value, t.small?.text, shutter?.aria].filter(Boolean).join(", "));
      },
    };
    entry.update();
    return entry;
  }

  function decorItem(item, plan) {
    const k = item.kind;
    // Une porte ou une fenêtre équipée d'un volet : on peut l'ouvrir (la fiche du volet).
    const equipped = (plan?.shutters ?? []).find((l) => String(l.id) === String(item.id));
    const group = el("g", equipped ? { role: "button", tabindex: 0, "aria-label": k.label || "Objet" } : { role: "img", "aria-label": k.label || "Objet" }, "pi decor");
    if (equipped) group.dataset.id = String(equipped.node_id);
    const icon = el("g", {}, "pico");
    setIcon(icon, decorIcon(k.symbol));
    const name = el("text", { "text-anchor": "middle" }, "pname");
    const full = k.label ?? "";
    name.textContent = short(full);
    const value = el("text", { "text-anchor": "middle" }, "pval");
    const body = el("g", {}, "pbody");
    body.append(el("circle", { r: R }, "pbg"), icon);
    if (equipped) group.append(el("circle", { r: HIT }, "phit"));
    group.append(body, name, value);
    return {
      node: group, x: item.x, y: item.y, body, r: R, full, decor: !equipped, texts: equipped ? [[name, R + NAME_OFF], [value, R + VALUE_OFF]] : [[name, R + NAME_OFF]],
      update() {
        if (!equipped) return;
        const shutter = shutterState(ctx.getPlan(), devices(), item.id);
        // Aucune valeur sous le nom : l'état du volet est dans sa fiche.
        group.setAttribute("class", `pi decor shuttered${shutter?.state === "closed" ? " shut" : ""}${shutter?.state === "unknown" ? " dim" : ""}`);
        group.setAttribute("aria-label", [k.label || "Objet", shutter?.aria].filter(Boolean).join(", "));
      },
    };
  }

  function cameraItem(item) {
    const k = item.kind;
    const id = String(k.camera_id);
    const group = el("g", { tabindex: 0, role: "button" }, "pi cam-pi");
    const icon = el("g", {}, "pico");
    setIcon(icon, ICONS.tabCamera ?? ICONS.camera);
    const value = el("text", { "text-anchor": "middle" }, "pval");
    const name = el("text", { "text-anchor": "middle" }, "pname");
    const body = el("g", {}, "pbody");
    body.append(el("circle", { r: R }, "pbg"), icon);
    group.append(el("circle", { r: HIT }, "phit"), body, name, value);
    return {
      node: group, x: item.x, y: item.y, body, r: R, texts: [[name, R + NAME_OFF], [value, R + VALUE_OFF]],
      update() {
        const cam = ctx.getCameras().find((c) => String(c.id) === id);
        const online = cam?.status?.state === "online";
        group.setAttribute("class", `pi cam-pi${online ? "" : " err"}`);
        value.textContent = cam ? (online ? "" : "Ne répond plus") : "";
        this.full = cam?.name ?? "Caméra";
        name.textContent = short(this.full);
        group.setAttribute("aria-label", `${cam?.name ?? "Caméra"}${online ? "" : ", ne répond plus"}`);
        group.dataset.camera = id;
      },
    };
  }

  function build(plan) {
    world.replaceChildren();
    layer.replaceChildren();
    items = [];
    labels = [];
    rooms = [];
    const floor = plan?.floors?.[floorIndex];
    bounds = boundsOf(floor);
    // Étage vide : le message, sans dessin.
    message.hidden = bounds != null;
    setMessage(EMPTY_TITLE, EMPTY_TEXT);
    svg.toggleAttribute("hidden", bounds == null);
    if (!floor || !bounds) return;
    for (const r of floor.rooms ?? []) {
      const node = el("rect", { x: r.x, y: r.y, width: r.w, height: r.h }, "proom");
      world.appendChild(node);
      rooms.push({ node, key: `${floor.id}/${r.id}` });
      const label = el("text", {}, "plabel");
      label.textContent = r.name;
      layer.appendChild(label);
      labels.push({ node: label, x: r.x, y: r.y, w: r.w, h: r.h });
    }
    // Les champs des caméras sous les objets, les objets par-dessus.
    for (const i of floor.items ?? []) {
      if (i.kind?.type !== "Camera") continue;
      const fov = el("path", { d: fovPath(i.kind), transform: `translate(${i.x} ${i.y}) rotate(${Number(i.rotation) || 0})` }, "pfov");
      world.appendChild(fov);
    }
    for (const i of floor.items ?? []) {
      const kind = i.kind?.type;
      const made = kind === "Device" ? deviceItem(i) : kind === "Decor" ? decorItem(i, plan) : kind === "Camera" ? cameraItem(i) : null;
      if (!made) continue;
      layer.appendChild(made.node);
      items.push(made);
    }
    if (size.w) {
      fit = fitView(bounds, size.w, size.h);
      limits = limitsFor(fit);
    }
  }

  function patch(plan) {
    const floor = plan?.floors?.[floorIndex];
    const avg = roomAverages(devices(), plan);
    for (const r of rooms) {
      const t = avg.get(r.key);
      r.node.setAttribute("class", `proom${t != null ? ` ${tempClass(t)}` : ""}`);
    }
    // Le nom de la pièce (gras) porte sa température moyenne (normale), « Pièce A 21,8 °C ».
    const names = floor?.rooms ?? [];
    labels.forEach((l, idx) => {
      const t = avg.get(rooms[idx]?.key);
      const name = el("tspan", { "font-weight": 600 });
      name.textContent = names[idx].name;
      l.node.replaceChildren(name);
      if (t != null) {
        const temp = el("tspan", { dx: 6 });
        temp.textContent = formatTemperature(t);
        l.node.appendChild(temp);
      }
    });
    for (const i of items) i.update();
  }

  function buildFloorTabs(plan) {
    floorsBox.replaceChildren();
    const floors = plan?.floors ?? [];
    floorsBox.hidden = floors.length < 2;
    floors.forEach((f, i) => {
      const b = html("button");
      b.type = "button";
      b.appendChild(html("span", "", f.name));
      b.setAttribute("aria-pressed", String(i === floorIndex));
      b.addEventListener("click", () => {
        floorIndex = i;
        chosenFloor = String(f.id);
        ctx.onFloor?.(chosenFloor);
        signature = null; fitted = true; view = null; update();
      });
      floorsBox.appendChild(b);
    });
  }

  function update() {
    if (destroyed) return;
    const plan = ctx.getPlan();
    if (!plan) {
      // Pas encore de plan : rien tant que l'état n'est pas arrivé, puis le message du plan vide.
      svg.toggleAttribute("hidden", true);
      floorsBox.hidden = true;
      message.hidden = !ctx.loaded;
      setMessage(EMPTY_TITLE, EMPTY_TEXT);
      return;
    }
    floorIndex = floorIndexOf(plan);
    const next = JSON.stringify([floorIndex, plan.floors.map((f) => [f.id, f.name, f.rooms, f.items]), plan.shutters ?? null]);
    if (next !== signature) {
      const hadView = view != null;
      signature = next;
      buildFloorTabs(plan);
      build(plan);
      measure();
      if (bounds && size.w) {
        if (!hadView || fitted) recenter();
        else setView(view);
      }
    }
    patch(plan);
    schedule();
  }

  // ---- gestes : un doigt déplace, deux doigts pincent, un tap ouvre ----
  const pointers = new Map();
  let gesture = null; // { kind: "pan" | "pinch", ... }

  const local = (e) => {
    const r = svg.getBoundingClientRect();
    return { x: e.clientX - r.left, y: e.clientY - r.top };
  };
  const startPan = (p, target, moved) => { gesture = { kind: "pan", sx: p.x, sy: p.y, start: view, moved, target }; };
  const startPinch = () => {
    const [a, b] = [...pointers.values()];
    gesture = { kind: "pinch", d0: Math.hypot(a.x - b.x, a.y - b.y), mid0: { x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 }, start: view };
  };

  svg.addEventListener("pointerdown", (e) => {
    if (!view || (e.pointerType === "mouse" && e.button !== 0)) return;
    const p = local(e);
    pointers.set(e.pointerId, p);
    try { svg.setPointerCapture(e.pointerId); } catch { /* pointeur déjà perdu */ }
    if (pointers.size === 1) startPan(p, e.target, false);
    else if (pointers.size === 2) startPinch();
  });
  svg.addEventListener("pointermove", (e) => {
    if (!pointers.has(e.pointerId) || !gesture) return;
    const p = local(e);
    pointers.set(e.pointerId, p);
    if (gesture.kind === "pinch" && pointers.size >= 2) {
      const [a, b] = [...pointers.values()];
      fitted = false;
      setView(pinchView(gesture.start, gesture.d0, gesture.mid0, Math.hypot(a.x - b.x, a.y - b.y), { x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 }));
    } else if (gesture.kind === "pan") {
      const dx = p.x - gesture.sx;
      const dy = p.y - gesture.sy;
      if (!gesture.moved && Math.hypot(dx, dy) < TAP_SLOP) return;
      gesture.moved = true;
      fitted = false;
      setView({ s: gesture.start.s, tx: gesture.start.tx + dx, ty: gesture.start.ty + dy });
    }
  });
  const end = (e, cancelled) => {
    if (!pointers.has(e.pointerId)) return;
    pointers.delete(e.pointerId);
    try { svg.releasePointerCapture(e.pointerId); } catch { /* déjà relâché */ }
    const g = gesture;
    if (pointers.size === 0) {
      gesture = null;
      if (!cancelled && g?.kind === "pan" && !g.moved) tapped(g.target);
    } else if (pointers.size === 1) {
      // Un doigt reste après un pincement : il continue à déplacer, sans jamais compter pour un tap.
      const [rest] = pointers.values();
      startPan(rest, null, true);
    } else startPinch();
  };
  svg.addEventListener("pointerup", (e) => end(e, false));
  svg.addEventListener("pointercancel", (e) => end(e, true));
  svg.addEventListener("lostpointercapture", (e) => { if (pointers.has(e.pointerId)) end(e, true); });
  // Safari iOS : un pincement qui commence sur la barre du plan zoomerait la page entière.
  for (const type of ["gesturestart", "gesturechange"]) wrap.addEventListener(type, (e) => e.preventDefault(), { passive: false });
  svg.addEventListener("wheel", (e) => {
    if (!view) return;
    e.preventDefault();
    const p = local(e);
    fitted = false;
    setView(zoomAt(view, Math.exp(-e.deltaY * (e.deltaMode === 1 ? 0.05 : 0.0015)), p.x, p.y));
  }, { passive: false });

  // Après un tap, le navigateur envoie encore un `click` à l'endroit touché, où la feuille de détail
  // vient de s'ouvrir : il tomberait sur son fond et la fermerait aussitôt. On l'avale (touchend
  // annulé, et garde en capture sur le document pour les navigateurs qui l'envoient quand même).
  let lastActivate = 0;
  const swallowGhostClick = (e) => {
    if (Date.now() - lastActivate < 600) { e.stopPropagation(); e.preventDefault(); }
  };
  document.addEventListener("click", swallowGhostClick, true);
  svg.addEventListener("touchend", (e) => {
    if (Date.now() - lastActivate < 600 && e.cancelable) e.preventDefault();
  }, { passive: false });

  // Un toucher sur un appareil ouvre sa fiche ; deux touchers rapprochés sur le fond recentrent le plan.
  let lastTap = 0;
  function tapped(target) {
    if (target?.closest?.(".pi")) { activate(target); return; }
    const now = Date.now();
    if (now - lastTap < DOUBLE_TAP_MS) { lastTap = 0; recenter(); } else lastTap = now;
  }

  function activate(target) {
    const pi = target?.closest?.(".pi");
    if (!pi || !(pi.dataset.id || pi.dataset.camera)) return;
    lastActivate = Date.now();
    if (pi.dataset.id) ctx.onOpenDevice(pi.dataset.id);
    // Le changement d'onglet détruit le plan et sa garde : on attend que le `click` fantôme (avalé
    // ci-dessus pendant 600 ms) soit passé, sinon il tomberait sur une vignette de l'onglet Caméras.
    else setTimeout(() => { if (!destroyed) ctx.onOpenCameras(); }, 400);
  }
  svg.addEventListener("keydown", (e) => {
    const pi = e.target.closest?.(".pi");
    if (pi && (e.key === "Enter" || e.key === " ")) { e.preventDefault(); activate(pi); return; }
    if (e.target !== svg) return;
    if (e.key === "+" || e.key === "=") zoomBy(1.5);
    else if (e.key === "-") zoomBy(1 / 1.5);
    else if (e.key === "0") recenter();
    else if (e.key.startsWith("Arrow") && view) {
      e.preventDefault();
      fitted = false;
      const d = 60;
      setView({ s: view.s, tx: view.tx + (e.key === "ArrowLeft" ? d : e.key === "ArrowRight" ? -d : 0), ty: view.ty + (e.key === "ArrowUp" ? d : e.key === "ArrowDown" ? -d : 0) });
    }
  });

  update();
  return {
    update,
    destroy() {
      destroyed = true;
      observer?.disconnect();
      document.removeEventListener("click", swallowGhostClick, true);
      if (raf) cancelAnimationFrame(raf);
      floorsBox.remove();
      wrap.remove();
    },
  };
}
