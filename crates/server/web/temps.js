// Page Températures (refonte mobile, charte v2) : le choix de la durée (1 h, 24 h, 7 j), un graphique à une
// courbe par pièce (par thermomètre quand une pièce en a plusieurs) et, si l'extension Météo a un relevé, une
// courbe « À l'extérieur » en tirets, puis la liste : chaque rangée est une case arrondie (légende et commande
// en un seul élément) qui montre ou masque sa courbe. Un curseur au toucher donne les valeurs dans une bande
// superposée, bord bas collé au graphique (rien ne se déplace dessous). Le choix des courbes et de la durée est gardé dans le localStorage de l'app. Mêmes
// règles de courbe que le client de bureau (charts.js).
import { cursorLabel, gapThreshold, lineSegments, periodRange, tempChart, valueOnCurve } from "./charts.js";
import { NOT_RESPONDING, formatTemperature, tempClass } from "./tiles.js";
import { ICONS } from "./icons.js";
import { adoptLegacyKey } from "./api.js";
import { outsideSeries } from "./extensions.js";

export const WINDOWS = [
  { key: "1h", label: "1 h", seconds: 3600, words: "1 heure" },
  { key: "24h", label: "24 h", seconds: 86400, words: "24 heures" },
  { key: "7d", label: "7 j", seconds: 7 * 86400, words: "7 jours" },
];
const KEY = "ostal.temps";
/** L'identifiant réservé de la courbe « À l'extérieur » dans `hidden` (les autres sont des identifiants d'appareil). */
export const OUTSIDE_ID = "outside";
export const OUTSIDE_NAME = "À l'extérieur";
const REFRESH_MS = 60_000;
const REFRESH_WEEK_MS = 10 * 60_000; // une semaine change peu : relecture toutes les 10 min
const NONE = "—";
const NBSP = " ";

/** « 21,8 °C » avec une espace insécable : le chiffre et l'unité ne se séparent jamais à la ligne. */
export const degrees = (celsius) => formatTemperature(celsius).replace(" ", NBSP);

/** Le nom d'une courbe : la pièce seule quand elle n'a qu'un thermomètre, « Pièce · Nom » quand elle
 *  en a plusieurs ; sans pièce, le nom de l'appareil. `perRoom` : nombre de thermomètres par pièce. */
export function seriesName(sensor, perRoom) {
  if (!sensor.room) return sensor.label;
  return (perRoom.get(sensor.room) ?? 1) > 1 ? `${sensor.room} · ${sensor.label}` : sensor.room;
}

/** La ligne 2 d'une rangée : « min 18,2 °C · max 23,1 °C · 46 % » (les morceaux connus seulement). */
export function subLine({ range, humidity }) {
  const parts = [];
  if (range) parts.push(`min ${degrees(range.lo)}`, `max ${degrees(range.hi)}`);
  if (Number.isFinite(humidity)) parts.push(`${Math.round(humidity)}${NBSP}%`);
  return parts.join(" · ");
}

/** Ce que lit un lecteur d'écran pour une rangée : « Courbe Pièce A, 21,8 degrés, minimum …, maximum …,
 *  humidité … ». L'état (cochée ou non) est dit par la case elle-même. */
export function rowLabel({ name, stale, current, range, humidity }) {
  const parts = [`Courbe ${name}`];
  if (stale) parts.push(NOT_RESPONDING.toLowerCase());
  else if (current != null) parts.push(`${formatTemperature(current).replace(" °C", "")} degrés`.replace(".", ","));
  if (range) parts.push(`minimum ${formatTemperature(range.lo).replace(" °C", "")}`, `maximum ${formatTemperature(range.hi).replace(" °C", "")}`);
  if (Number.isFinite(humidity)) parts.push(`humidité ${Math.round(humidity)} pour cent`);
  return parts.join(", ");
}

/** La phrase du graphique, pour un lecteur d'écran : « Températures sur 24 heures. Pièce A : de 18,2 à 23,1 °C. »,
 *  puis les courbes masquées (`hiddenNames`) : « La courbe À l'extérieur est masquée. » */
export function chartLabel(windowKey, series, hiddenNames = []) {
  const w = WINDOWS.find((x) => x.key === windowKey) ?? WINDOWS[1];
  const each = series
    .filter((s) => s.range)
    .map((s) => `${s.name} : de ${formatTemperature(s.range.lo).replace(" °C", "")} à ${degrees(s.range.hi)}.`.replace(NBSP, " "));
  const hidden = hiddenNames.map((n) => `La courbe ${n} est masquée.`);
  return [`Températures sur ${w.words}.`, ...each, ...hidden].join(" ");
}

/**
 * La courbe « À l'extérieur » sur [start, end] d'après `weather.hourly` (une valeur par heure) : les relevés de
 * la période, ancrés à gauche sur le dernier relevé d'avant `start` et prolongés jusqu'à `end` avec le relevé
 * courant (`current`), pour qu'une période d'une heure donne un segment plutôt que rien.
 * Rend `{ segments, range }` : `segments` vide et `range` nul sans série horaire (pas de courbe) ;
 * `range` : plus bas et plus haut des relevés de la période et du relevé courant.
 */
export function outsideCurve(weather, start, end, current) {
  const all = outsideSeries(weather, start - 6 * 3600, end);
  const inside = all.filter(([t]) => t >= start);
  if (!all.length) return { segments: [], range: null };
  const before = all.filter(([t]) => t < start).pop();
  const points = inside.map(([t, value]) => ({ at: t, value }));
  if (before) points.unshift({ at: start, value: before[1] });
  const hasCurrent = Number.isFinite(current);
  if (hasCurrent && (!points.length || points[points.length - 1].at < end)) points.push({ at: end, value: current });
  if (points.length < 2) return { segments: [], range: null };
  const measured = inside.map(([t, value]) => ({ at: t, value }));
  if (hasCurrent) measured.push({ at: end, value: current });
  return { segments: [points], range: periodRange(measured) };
}

function loadPrefs() {
  adoptLegacyKey(KEY, "matter-home.temps");
  try {
    const v = JSON.parse(localStorage.getItem(KEY) || "null");
    return {
      hidden: new Set(Array.isArray(v?.hidden) ? v.hidden.map(String) : []),
      window: WINDOWS.some((w) => w.key === v?.window) ? v.window : "24h",
    };
  } catch {
    return { hidden: new Set(), window: "24h" };
  }
}

function savePrefs(prefs) {
  try { localStorage.setItem(KEY, JSON.stringify({ hidden: [...prefs.hidden], window: prefs.window })); } catch { /* stockage refusé : le choix ne sera pas gardé */ }
}

const make = (tag, className, text) => {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
};

const CHECK = '<svg aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="3" stroke-linecap="round" stroke-linejoin="round"><path d="M5 12l5 5L20 7"/></svg>';

/**
 * `request(method, path)` lit l'API ; `getSensors()` rend les thermomètres dans l'ordre du plan :
 * [{ id, label, room, stale, current, humidity, mode }] ; `getOutside()` rend la rangée « À l'extérieur »
 * ({ temperature, sub, stale, aria }) ou `null` (l'extension Météo n'a pas de température) ; `getWeather()` rend
 * l'objet de GET /api/weather (avec `hourly`, la série horaire de la courbe extérieure) ou `null`.
 */
export function mountTemps(root, { request, getSensors, getOutside = () => null, getWeather = () => null }) {
  const prefs = loadPrefs();
  let destroyed = false;
  let token = 0;
  let end = Math.floor(Date.now() / 1000);
  let buckets = 400;
  let chart = null;
  let drawnWidth = 0;
  let cursorT = null;

  // Une courbe garde sa couleur : elle vient de son rang dans l'ordre du plan.
  const initial = getSensors();
  const perRoom = new Map();
  for (const s of initial) if (s.room) perRoom.set(s.room, (perRoom.get(s.room) ?? 0) + 1);
  const sensors = initial.map((s, i) => ({
    ...s, name: seriesName(s, perRoom), colorIndex: (i % 8) + 1, dashed: i >= 8, raw: [], segments: [], range: null, gap: 0, error: false,
  }));
  // « À l'extérieur » : colorIndex 0 (couleur `text_secondary`), toujours en tirets, première de la liste.
  const outside = { id: OUTSIDE_ID, name: OUTSIDE_NAME, colorIndex: 0, dashed: true, segments: [], range: null, present: false };

  // ---- Structure ----
  const wrap = make("div", "temps");
  const seg = make("div", "segment");
  seg.setAttribute("role", "group");
  seg.setAttribute("aria-label", "Période");
  const segButtons = WINDOWS.map((w) => {
    const b = make("button");
    b.type = "button";
    b.dataset.window = w.key;
    b.appendChild(make("span", "", w.label));
    b.addEventListener("click", () => { if (prefs.window !== w.key) { prefs.window = w.key; savePrefs(prefs); syncSeg(); hideCursor(); load(true); } });
    seg.appendChild(b);
    return b;
  });
  const note = make("p", "temps-note");
  note.setAttribute("role", "status");
  const plot = make("div", "chart-wrap");
  const host = make("div", "chart-host");
  // La bande du curseur : superposée (position absolue, bord bas collé au bord haut du graphique, elle recouvre le segment de période) ; elle ne déplace rien (planche « Curseur au toucher »).
  const readout = make("div", "readout");
  readout.hidden = true;
  readout.setAttribute("aria-hidden", "true");
  plot.append(readout, host);
  const list = make("div", "trows");
  wrap.append(seg, note, plot, list);
  root.appendChild(wrap);

  /** Une rangée : un `<label>` dont la case arrondie (22, cible 44) montre ou masque la courbe. */
  function makeRow(entry, className) {
    const row = make("label", `trow s${entry.colorIndex}${entry.dashed && entry.colorIndex > 0 ? " dash" : ""}${className ? ` ${className}` : ""}`);
    const input = make("input");
    input.type = "checkbox";
    input.addEventListener("change", () => {
      if (input.checked) prefs.hidden.delete(entry.id); else prefs.hidden.add(entry.id);
      savePrefs(prefs);
      hideCursor();
      syncRows();
      draw(true);
    });
    const box = make("span", "tbox");
    box.setAttribute("aria-hidden", "true");
    box.innerHTML = CHECK;
    entry.cells = { row, input, name: make("span", "tname", entry.name), val: make("span", "tval"), sub: make("span", "tsub") };
    row.append(input, box, entry.cells.name, entry.cells.val, entry.cells.sub);
    list.appendChild(row);
  }
  makeRow(outside, "out");
  for (const s of sensors) makeRow(s);

  function syncSeg() {
    segButtons.forEach((b) => b.setAttribute("aria-pressed", String(b.dataset.window === prefs.window)));
  }

  /** Le bloc de température d'une rangée : teinté par palier, ou « Ne répond plus » en orange (avec l'icône :
   *  jamais la couleur seule). */
  function setValue(cell, { stale, current }) {
    if (stale) {
      const mark = make("span", "ico");
      mark.innerHTML = ICONS.blocked;
      cell.replaceChildren(mark, NOT_RESPONDING);
      cell.className = "tval warn";
    } else {
      cell.textContent = current == null ? NONE : degrees(current);
      cell.className = current == null ? "tval" : `tval ${tempClass(current)}`;
    }
  }

  /** La liste : case cochée ou non, bloc de la valeur actuelle, et la ligne des extrêmes et de l'humidité. */
  function syncRows() {
    for (const s of sensors) {
      const c = s.cells;
      const hidden = prefs.hidden.has(s.id);
      c.row.classList.toggle("off", hidden);
      c.input.checked = !hidden;
      setValue(c.val, s);
      c.sub.textContent = subLine({ range: s.range, humidity: s.humidity });
      c.sub.hidden = c.sub.textContent === "";
      c.input.setAttribute("aria-label", rowLabel({ name: s.name, stale: s.stale, current: s.current, range: s.range, humidity: s.humidity }));
    }
    const out = getOutside();
    const c = outside.cells;
    outside.present = Boolean(out);
    c.row.hidden = !out;
    if (!out) return;
    const hidden = prefs.hidden.has(OUTSIDE_ID);
    c.row.classList.toggle("off", hidden);
    c.input.checked = !hidden;
    setValue(c.val, { stale: false, current: out.temperature });
    // Avec la série horaire : « min … · max … » de la période, suivi de la note d'une valeur périmée.
    // Sans série : ce que dit la Météo (humidité, pression).
    const staleNote = out.stale ? out.sub.split(" · ").pop() : "";
    c.sub.textContent = outside.range ? [subLine({ range: outside.range }), staleNote].filter(Boolean).join(" · ") : out.sub;
    c.sub.hidden = c.sub.textContent === "";
    c.input.setAttribute("aria-label", outside.range ? rowLabel({ name: OUTSIDE_NAME, current: out.temperature, range: outside.range }) : `Courbe ${out.aria}`);
  }

  // ---- Données ----
  const windowOf = () => WINDOWS.find((w) => w.key === prefs.window);

  function process() {
    const w = windowOf();
    const start = end - w.seconds;
    for (const s of sensors) {
      s.gap = gapThreshold(s.mode, w.seconds, buckets);
      s.segments = lineSegments(s.raw, start, end, buckets, s.gap);
      s.range = periodRange(s.raw.filter((p) => p.at >= start));
    }
    const out = getOutside();
    Object.assign(outside, out ? outsideCurve(getWeather(), start, end, out.temperature) : { segments: [], range: null });
  }

  let loadedAt = 0; // la dernière lecture réussie en entier : un échec se retente au prochain tour
  let loadedWindow = null;
  let firstDone = false;
  let failing = false;

  async function load(showLoading) {
    const mine = ++token;
    end = Math.floor(Date.now() / 1000);
    const w = windowOf();
    const width = Math.max(plot.clientWidth, 320);
    buckets = Math.min(1600, Math.max(400, Math.ceil(width / 200) * 200));
    syncSeg();
    // « Chargement… » seulement au premier chargement ou quand la période change.
    if (showLoading || !firstDone || loadedWindow !== prefs.window) note.textContent = "Chargement…";
    const results = new Map();
    await Promise.all(sensors.map(async (s) => {
      try {
        const r = await request("GET", `/api/devices/${s.id}/history?since=${end - w.seconds}&until=${end}&metrics=temperature&limit=20000&buckets=${buckets}`);
        results.set(s.id, { raw: (r?.points ?? []).filter((p) => p.metric === "temperature" && Number.isFinite(p.value)).map((p) => ({ at: p.at, value: p.value })).sort((a, b) => a.at - b.at), error: false });
      } catch {
        results.set(s.id, { raw: [], error: true });
      }
    }));
    // Une lecture plus récente a pris la place : celle-ci ne touche à rien.
    if (destroyed || mine !== token) return;
    const samePeriod = loadedWindow === prefs.window;
    for (const s of sensors) {
      const r = results.get(s.id);
      // Une lecture ratée garde la courbe déjà là, si c'est bien celle de cette période.
      Object.assign(s, r.error && samePeriod ? { error: true } : r);
    }
    firstDone = true;
    failing = sensors.some((s) => s.error);
    if (!failing) loadedAt = Date.now();
    loadedWindow = prefs.window;
    const failed = sensors.filter((s) => s.error).length;
    note.textContent = failed ? (failed === sensors.length ? "Historique indisponible." : `Historique indisponible pour ${failed} thermomètre${failed > 1 ? "s" : ""}.`) : "";
    process();
    syncRows();
    draw(true);
  }

  // ---- Graphique et curseur ----
  /** Les courbes affichées, dans l'ordre du dessin : « À l'extérieur » d'abord (au fond), puis les pièces. */
  function visibleSeries() {
    const list = sensors.filter((s) => !prefs.hidden.has(s.id));
    return outside.present && !prefs.hidden.has(OUTSIDE_ID) && outside.segments.length ? [outside, ...list] : list;
  }

  function draw(force) {
    const width = Math.max(280, Math.floor(plot.clientWidth));
    if (!force && width === drawnWidth && chart) return;
    drawnWidth = width;
    const height = width < 1000 ? 300 : 340;
    const w = windowOf();
    const visible = visibleSeries();
    chart = tempChart(visible.map((s) => ({ colorIndex: s.colorIndex, dashed: s.dashed, segments: s.segments })), end - w.seconds, end, { width, height });
    const hiddenNames = [...(outside.present && prefs.hidden.has(OUTSIDE_ID) ? [OUTSIDE_NAME] : []), ...sensors.filter((s) => prefs.hidden.has(s.id)).map((s) => s.name)];
    chart.svg.setAttribute("aria-label", chartLabel(prefs.window, visible, hiddenNames));
    const hadFocus = host.contains(document.activeElement);
    host.replaceChildren(chart.svg);
    chart.svg.setAttribute("tabindex", "0");
    if (hadFocus) chart.svg.focus({ preventScroll: true });
    chart.svg.addEventListener("pointerdown", onPointer);
    chart.svg.addEventListener("pointermove", onPointer);
    chart.svg.addEventListener("pointerleave", (e) => { if (e.pointerType === "mouse") hideCursor(); });
    chart.svg.addEventListener("keydown", onKey);
    if (cursorT !== null) showCursor(cursorT);
  }

  /** La bande du curseur : l'heure, puis pour chaque courbe un rond de sa couleur, son nom et sa valeur. */
  function showCursor(t) {
    if (!chart?.hasData) return;
    const w = windowOf();
    cursorT = Math.min(Math.max(t, end - w.seconds), end);
    const items = visibleSeries()
      .map((s) => ({ s, colorIndex: s.colorIndex, value: valueOnCurve(s.segments, cursorT, w.seconds / 200) }));
    chart.cursor.show(cursorT, items);
    const shown = items.filter((i) => i.value !== null).map((i) => {
      const swatch = make("span", `rsw s${i.colorIndex}`);
      swatch.setAttribute("aria-hidden", "true");
      const name = make("span", "rname");
      name.append(swatch, i.s.name);
      const item = make("span", `ritem s${i.colorIndex}`);
      item.append(name, make("span", "rval", degrees(i.value)));
      return item;
    });
    const values = make("div", "rvals");
    if (shown.length) values.append(...shown); else values.textContent = NONE;
    readout.replaceChildren(make("div", "rtime", cursorLabel(cursorT, w.seconds)), values);
    readout.hidden = false;
  }

  function hideCursor() {
    cursorT = null;
    pointerX = null;
    chart?.cursor.hide();
    readout.hidden = true;
  }

  // Le curseur suit le doigt ou la souris au rythme de l'affichage, pas à chaque événement.
  let pointerX = null;
  let pointerFrame = 0;
  function onPointer(e) {
    pointerX = e.clientX;
    if (pointerFrame) return;
    pointerFrame = requestAnimationFrame(() => {
      pointerFrame = 0;
      if (!chart || destroyed || pointerX === null) return;
      const box = chart.svg.getBoundingClientRect();
      showCursor(chart.tAt(((pointerX - box.left) / box.width) * drawnWidth));
    });
  }

  function onKey(e) {
    const w = windowOf();
    const stepS = w.seconds / 100;
    if (e.key === "ArrowLeft" || e.key === "ArrowRight" || e.key === "ArrowUp" || e.key === "ArrowDown") {
      e.preventDefault();
      const back = e.key === "ArrowLeft" || e.key === "ArrowDown";
      showCursor((cursorT ?? end) + (back ? -stepS : stepS));
    } else if (e.key === "Escape") hideCursor();
  }

  // Un doigt qui touche ailleurs que sur le graphique ferme le curseur (il reste après le toucher).
  const onOutside = (e) => { if (!plot.contains(e.target)) hideCursor(); };
  document.addEventListener("pointerdown", onOutside);

  const resizer = typeof ResizeObserver === "function" ? new ResizeObserver(() => { if (!destroyed && Math.floor(plot.clientWidth) !== drawnWidth && plot.clientWidth > 0) draw(); }) : null;
  resizer?.observe(plot);
  const timer = setInterval(() => {
    if (document.hidden) return;
    if (prefs.window === "7d" && Date.now() - loadedAt < REFRESH_WEEK_MS - 1000) return;
    load(false);
  }, REFRESH_MS);

  syncSeg();
  syncRows();
  load(true);

  return {
    /** Valeurs en direct (actuelle, ne répond plus, humidité, météo) : la liste seule, sans refaire les courbes. */
    refreshLive() {
      const live = new Map(getSensors().map((s) => [s.id, s]));
      for (const s of sensors) {
        const l = live.get(s.id);
        if (l) { s.stale = l.stale; s.current = l.current; s.humidity = l.humidity; s.mode = l.mode ?? s.mode; }
      }
      syncRows();
    },
    /** La liaison est revenue : une lecture ratée est refaite tout de suite. */
    reloadIfFailed() { if (failing) load(false); },
    destroy() {
      destroyed = true;
      clearInterval(timer);
      resizer?.disconnect();
      document.removeEventListener("pointerdown", onOutside);
      wrap.remove();
    },
  };
}
