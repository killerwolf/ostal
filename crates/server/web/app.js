// App web Ostal : Maison (pièces en Liste ou en Plan), Températures, Caméras. Sans framework, sans build.
//
// Plan du fichier (la refonte iPhone se fait par lots ; chacun a son point d'entrée ici) :
//   - état, événements, commandes, toast, alerte de confirmation   (coquille)
//   - Maison : renderDevices / roomElement / tileElement / patchTile                 (LOT 2 : tuiles de pièce)
//   - Maison › Plan : renderPlan (plan.js), choisi par le segment Liste · Plan (affichage.js, clé « ostal.vue »)
//   - Températures : renderTemps (temps.js)                                            (LOT 4 et LOT 5)
//   - Caméras : renderCameras, plein écran, événements de détection                    (LOT 4)
//   - Feuille générique (showSheet / closeSheet / glisser), fiche d'appareil (renderSheet) (LOT 3 : fiches)
//   - Feuille Mode, Réglages et ses pages                                               (coquille)
//   - Navigation, ligne d'alerte, démarrage à froid, connexion, démarrage              (coquille)
import * as api from "./api.js";
import { ICONS, eventIcon, modeIcon, mountIcons } from "./icons.js";
import {
  alertLine, bridgeRows, checkRunning, clockText, cutConfirmation, nextCheck, differsFromPlan, groups, isAssumedCover, isOn, isStale, loadRoomOrder, moveItem,
  needsCutConfirmation, roomModel, saveRoomOrder, sheetModel, sparkline, temperature, temperatureText, wholeOutage,
} from "./tiles.js";
import { mountTemps } from "./temps.js";
import { mountPlan } from "./plan.js";
import { arrange, floorTitle, isPlanHash, loadVue, mergeOrder, moveInFloor, movedText, orderToSave, saveVue } from "./affichage.js";
import { VIDEO_UNSUPPORTED, cameraAlert, cameraFoot, cameraTrouble, createPlayer, createSnapshot, thumbState, webCodecsSupported } from "./cameras.js";
import { classesText, createThumbCache, deleteEvent, descriptionText, loadEvents, niveauLabel, playClip, shortWhen, visibleLevel, whenText } from "./events.js";
import { CAMERA_WORDS_NOTE, DEFAULT_MODE, LOST_MODE_NOTE, MODES, cameraOff, effect, isMode, modeChangeNotice, modeLabel, offText, whenToUse } from "./mode.js";
import * as push from "./push.js";
import { countValue, lastSeenShort, sortConnections, viaShort } from "./connections.js";
import * as presence from "./presence.js";
import * as agents from "./agents.js";
import * as ext from "./extensions.js";
import * as faces from "./faces.js";
import { ruleRow, rulesValue } from "./rules.js";
import * as en from "./energie.js";
import { comboChart, lineChart } from "./charts.js";
import { ANDROID_NOTE, SHORTCUT_NAMES, copyLater, installedValue, isAndroid, myTokens, originInfo, prepareShortcuts, prepareWidget, sinceText, tokenHere, widgetsValue } from "./widgets.js";

const $ = (sel) => document.querySelector(sel);
const view = $("#view");

// ---------------------------------------------------------------------------
// État de la maison (le serveur est la source de vérité ; ici, une copie vivante)
// ---------------------------------------------------------------------------
const state = {
  devices: new Map(), // id (texte) -> { id, info, status, last_seen, mode, latest, open_since, cover_motion }
  plan: null,
  cameras: [],
  mode: DEFAULT_MODE, // le mode global de la maison, tenu par le serveur
  hasMode: false, // le serveur a annoncé un mode : sinon la pastille reste cachée
  serverVersion: "", // « 2.1.0-rc.10 », annoncée par le serveur (hello) : pied de Réglages
  admin: true, // GET /api/me : ce compte est administrateur ; sinon un membre, à qui l'app ne propose pas ce que le serveur refuserait
  connection: "connecting", // « connecting », « connected » ou « lost » (voir api.connectEvents)
  loaded: false,
  updatedAt: null, // l'heure du dernier état ou événement reçu (« À jour à 18:42 »)
  lostAt: null, // la liaison perdue après avoir été établie : la ligne d'alerte « Plus de connexion à la maison »
  startedAt: null, // l'instant du démarrage (squelettes pendant 3 s, puis « Plus de connexion à la maison »)
  presence: null, // GET /api/presence/people : { people, auto_mode, box_link, updated_at } ; null : rien à montrer (pas de box, serveur plus ancien)
  energy: null, // GET /api/energy : { electricity: { enabled, state, yesterday, daily, curve, … }, gas: { enabled, state, yesterday, latest, daily, volume, … } } ; null : rien à montrer (serveur plus ancien)
  weather: null, // GET /api/weather : { enabled, place, reading: { temperature, humidity, pressure, at }, failing } ; null : rien à montrer (extension éteinte ou serveur plus ancien)
  phones: null, // GET /api/wifi/phones : { linked, box_link, mine, free } (noms seulement)
  rules: null, // les automatismes (`rules` de l'état complet, puis `rules_changed`), lus seulement ; null : pas encore reçus
  ruleRuns: [], // leurs exécutions depuis le démarrage du serveur, les plus récentes en dernier
  requests: [], // GET /api/agent-requests : les demandes d'agents d'IA qui attendent mon accord (cartes de agents.js)
  tokens: null, // GET /api/tokens : mes accès { items: [{ id, kind, label, created }], label, public_origin } (Réglages › Raccourcis et widget)
};
let tab = "devices";
let events = null;

function deviceFrom(view) {
  const latest = {};
  for (const r of view.latest ?? []) latest[r.metric] = { value: r.value, at: r.at };
  return {
    id: view.device.node_id, info: view.device, status: view.status, last_seen: view.last_seen ?? null,
    mode: view.mode ?? null, latest, open_since: view.open_since ?? null, cover_motion: view.cover_motion ?? null,
  };
}

/** Autant d'exécutions qu'en garde le serveur (`RULE_RUNS_KEPT`, crates/protocol). */
const RULE_RUNS_KEPT = 200;

function applySnapshot(s) {
  state.devices = new Map(s.devices.map((v) => { const d = deviceFrom(v); return [d.id, d]; }));
  state.plan = s.plan;
  state.cameras = s.cameras ?? [];
  state.rules = s.rules?.rules ?? [];
  state.ruleRuns = s.rule_runs ?? [];
  state.hasMode = isMode(s.mode);
  state.mode = state.hasMode ? s.mode : DEFAULT_MODE;
  state.loaded = true;
  state.updatedAt = Date.now();
  orders.settleAll();
  staleDetections();
  temps?.reloadIfFailed();
  refreshSettingsRoot();
  scheduleRender(true);
}

function applyEvent(e) {
  state.updatedAt = Date.now();
  const d = (id) => state.devices.get(id);
  switch (e.type) {
    case "device_updated": {
      const old = d(e.device.node_id);
      if (old) old.info = e.device;
      else state.devices.set(e.device.node_id, deviceFrom({ device: e.device, status: { state: "connecting" } }));
      scheduleRender(true);
      return;
    }
    case "device_removed": state.devices.delete(e.node_id); scheduleRender(true); return;
    case "status": {
      const dev = d(e.node_id);
      if (!dev) return;
      // Un nouvel essai n'est pas un retour : l'appareil reste « Ne répond plus » jusqu'à « en ligne ».
      noteCheck(e.node_id, e.status.state);
      if (e.status.state === "connecting" && dev.status.state === "unreachable") { scheduleRender(false); return; }
      dev.status = e.status;
      break;
    }
    case "command_result": orders.result(e); return;
    case "seen": if (d(e.node_id)) d(e.node_id).last_seen = e.at; break;
    case "mode": if (d(e.node_id)) d(e.node_id).mode = e.mode; break;
    case "reading": {
      const dev = d(e.node_id);
      if (!dev) return;
      if (e.metric === "open" && dev.latest.open?.value !== e.value) dev.open_since = e.at;
      dev.latest[e.metric] = { value: e.value, at: e.at };
      break;
    }
    case "cover_motion": if (d(e.node_id)) d(e.node_id).cover_motion = e.motion; break;
    case "plan_changed": state.plan = e.plan; scheduleRender(true); return;
    case "rules_changed": state.rules = e.rules?.rules ?? []; refreshSettingsRoot(); scheduleRender(false); return;
    case "rule_run": state.ruleRuns = [...state.ruleRuns, e].slice(-RULE_RUNS_KEPT); scheduleRender(false); return;
    case "cameras_changed": state.cameras = e.cameras; scheduleRender(true); return;
    case "mode_changed": {
      // Un changement venu d'ailleurs (raccourci, automatisation, autre app) : une notification
      // brève dit d'où il vient. Pas pour celui que cette app vient de demander.
      const notice = e.mode !== state.mode ? modeChangeNotice(e.mode, e.source, modeRequested) : null;
      if (e.mode === modeRequested) modeRequested = null;
      if (isMode(e.mode)) state.mode = e.mode;
      if (questionUi.open) renderQuestion();
      if (notice) showModeNotice(notice);
      scheduleRender(true);
      loadPresence();
      return;
    }
    case "faces_changed": reloadFacesSoon(); return;
    case "detection": {
      // Un passage commence (« en cours »), se met à jour, se termine, ou reçoit sa description
      // (même `id` à chaque fois) : en tête de liste, sans relancer les vidéos de l'onglet. La
      // capture change à chaque mise à jour d'un passage en cours et à sa fin (pas quand seule
      // la description arrive) : on l'oublie, sinon la vignette resterait périmée.
      const before = detections.list.find((x) => x.id === e.event.id);
      // Même comparaison que le client de bureau : l'état « en cours » ou la fin du passage ont
      // changé.
      if (!before || before.in_progress !== e.event.in_progress || before.end !== e.event.end) thumbs.forget(e.event.id);
      detections.during?.unshift(e.event);
      detections.list = mergeEvents([e.event], detections.list);
      if (tab === "cameras" && camPage === "events") renderEvents();
      if (eventSheet?.id === e.event.id) renderEventFaces();
      return;
    }
    default: return;
  }
  orders.settle(e.node_id);
  scheduleRender(false);
}

// ---------------------------------------------------------------------------
// Commandes : retour visuel immédiat, jamais de double envoi
// ---------------------------------------------------------------------------
/** Ce que la personne lit quand un ordre ne s'est pas passé comme prévu. L'état montré redevient celui du serveur. */
function tellOrder(what, id, detail, retry) {
  const name = state.devices.get(id)?.info.name ?? "Appareil";
  const why = detail ? ` (${detail.replace(/\.$/, "")})` : "";
  const text = what === "refused" ? `Commande non envoyée${why}.`
    : what === "failed" ? `Ordre non exécuté : ${name}${why}.`
      : `Ordre non confirmé : ${name}. Vérifiez son état avant de recommencer.`;
  toast(text, { error: true, retry: () => { if (!state.lostAt) retry(); } });
  // Sans réponse, la liaison est peut-être figée : une connexion neuve rapporte le vrai état.
  if (what === "unconfirmed") events?.restart();
}

const orders = api.createOrders({
  post: (id, kind, body) => api.request("POST", `/api/devices/${id}/${kind}`, body, { timeout: api.ORDER_TIMEOUT_MS }),
  matches: (id, o) => {
    const dev = state.devices.get(id);
    return Boolean(dev) && (o.on == null || isOn(dev) === o.on) && (o.motion == null || dev.cover_motion === o.motion);
  },
  changed: () => scheduleRender(false),
  tell: tellOrder,
});

/** Une notification brève, posée au-dessus de la barre d'onglets (jamais sur le titre) : une seule à la
 *  fois. `error` : bord rouge, icône ; `retry` : un bouton « Réessayer » qui refait le geste manqué. */
let toastTimer = null;
function toast(text, { error = false, retry = null } = {}) {
  document.querySelector(".toast")?.remove();
  clearTimeout(toastTimer);
  const node = make("div", `toast${error ? " error" : ""}`);
  node.setAttribute("role", error ? "alert" : "status");
  node.append(icon(error ? "errorX" : "info"), make("span", "toast-text", text));
  if (retry) {
    const again = make("button", "", "Réessayer");
    again.type = "button";
    again.addEventListener("click", () => { node.remove(); clearTimeout(toastTimer); retry(); });
    node.appendChild(again);
  }
  document.body.appendChild(node);
  toastTimer = setTimeout(() => node.remove(), retry ? 8000 : 4000);
}

/** La confirmation d'un geste qu'on ne défait pas : un dialogue [Annuler][action] dont les deux
 *  boutons se partagent la largeur (le dialogue natif ne peut pas nommer ses boutons). Rend une
 *  promesse : `true` si l'action est choisie. Annuler a le focus ; Échap et le fond annulent aussi. */
let confirmDone = null; // ferme le dialogue ouvert avec une réponse
function askConfirm({ title, text, action, plain = false }) {
  if (confirmDone) return Promise.resolve(false);
  return new Promise((resolve) => {
    const box = $("#confirm");
    const opener = document.activeElement;
    $("#confirm-title").textContent = title.replace(/ \?$/, "\u00a0?"); // l'espace insécable garde le « ? » avec le dernier mot
    $("#confirm-text").textContent = text;
    const ok = $("#confirm-ok");
    ok.textContent = action;
    ok.classList.toggle("plain", plain);
    const finish = (answer) => {
      confirmDone = null;
      box.hidden = true;
      $("#sheet").inert = false;
      box.removeEventListener("click", onBackdrop);
      $("#confirm-cancel").removeEventListener("click", onCancel);
      ok.removeEventListener("click", onOk);
      if (opener && document.contains(opener) && !opener.closest("[hidden]")) opener.focus();
      resolve(answer);
    };
    const onCancel = () => finish(false);
    const onOk = () => finish(true);
    const onBackdrop = (e) => { if (e.target === box) finish(false); };
    box.addEventListener("click", onBackdrop);
    $("#confirm-cancel").addEventListener("click", onCancel);
    ok.addEventListener("click", onOk);
    confirmDone = finish;
    $("#sheet").inert = true; // la feuille derrière devient inerte (ni focus ni lecteur d'écran)
    box.hidden = false;
    $("#confirm-cancel").focus();
  });
}

/** Le texte d'une erreur de l'API : « Plus de connexion à la maison. » quand le réseau manque (le `detail` d'une
 *  erreur réseau est la phrase d'avant, `HOUSE_SILENT`), sinon ce que dit le serveur, sinon `fallback`. */
function reasonOf(error, fallback) {
  return error?.status === 0 ? `${api.LOST_TITLE}.` : (error?.detail || fallback);
}

/** Un changement de mode venu d'ailleurs : « Mode Absent · raccourci iPhone », une notification brève. */
function showModeNotice(text) {
  toast(text);
}

/** Envoie une commande (suivi : `createOrders`, api.js). Une tuile avec une commande en cours ignore un nouveau tap
 *  (ni double envoi, ni annulation par un double-tap) ; la tuile montre l'effet attendu, atténuée jusqu'à la réponse de
 *  l'appareil. Liaison perdue : les contrôles sont inertes (rien ne part : la ligne d'alerte le dit déjà). */
function sendCommand(dev, kind, command, expectation) {
  if (!state.lostAt) orders.send(dev.id, kind, command, expectation);
}

/** Ce qu'on attend d'un ordre de volet : un mouvement, sauf pour un volet sans retour d'état
 *  (Somfy RTS), qui n'en annonce jamais. */
const coverExpect = (dev, motion) => (isAssumedCover(dev) ? {} : { motion });

function actOn(dev, action) {
  const e = orders.of(dev.id);
  const on = e?.on ?? isOn(dev);
  switch (action) {
    case "toggle": return sendCommand(dev, "on-off", on ? "Off" : "On", { on: !on });
    case "cover-open": return sendCommand(dev, "cover", "Open", coverExpect(dev, "opening"));
    case "cover-close": return sendCommand(dev, "cover", "Close", coverExpect(dev, "closing"));
    case "cover-stop": return sendCommand(dev, "cover", "Stop", { motion: "stopped" });
    default: return openDetail(dev.id);
  }
}

// ---------------------------------------------------------------------------
// Rendu : appareils
// ---------------------------------------------------------------------------
let renderQueued = false;
let structureDirty = true;
function scheduleRender(structure) {
  structureDirty ||= structure;
  if (renderQueued) return;
  renderQueued = true;
  requestAnimationFrame(() => { renderQueued = false; render(); });
}

const make = (tag, className, text) => {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
};
/** Un pictogramme de ICONS (chaîne fixe du code, jamais une donnée de la maison). */
const icon = (name, className = "ico") => {
  const node = make("span", className);
  node.innerHTML = ICONS[name] ?? "";
  return node;
};

let presenceTimer = null;
/** Qui est à la maison : à l'ouverture, au retour de l'app, à chaque changement de mode et toutes les
 *  minutes (la box est relevée toutes les deux minutes). Un serveur plus ancien n'a pas la route :
 *  on ne montre rien, sans erreur. */
async function loadPresence() {
  if (!api.hasToken()) return;
  const session = api.sessionNumber();
  try {
    const view = await api.request("GET", "/api/presence/people");
    if (session !== api.sessionNumber()) return;
    state.presence = view;
  } catch (error) {
    if (session !== api.sessionNumber()) return;
    if (presence.isMissingRoute(error)) state.presence = null;
    // Autre échec (réseau coupé) : on garde ce qu'on savait.
  }
  scheduleRender(false);
}

function startPresence() {
  clearInterval(presenceTimer);
  loadPresence();
  loadWeather();
  loadEnergy();
  presenceTimer = setInterval(() => { if (!document.hidden) { loadPresence(); loadWeather(); loadEnergy(); } }, 60_000);
}

/** Les consommations (GET /api/energy), pour la tuile « Électricité » et la page Consommation. Elles ne
 *  changent qu'une fois par jour : relues au plus toutes les 10 minutes, et à l'ouverture de la page. Un
 *  serveur plus ancien n'a pas la route : rien à montrer, sans erreur. */
let energyAt = 0;
async function loadEnergy(force = false) {
  if (!api.hasToken()) return;
  if (!force && Date.now() - energyAt < 10 * 60_000) return;
  energyAt = Date.now();
  const session = api.sessionNumber();
  try {
    const view = await api.request("GET", "/api/energy");
    if (session !== api.sessionNumber()) return;
    state.energy = view;
  } catch (error) {
    if (session !== api.sessionNumber()) return;
    if (en.isMissingRoute(error)) state.energy = null;
    else energyAt = 0; // réseau coupé : on réessaie au prochain tour, en gardant ce qu'on savait
  }
  scheduleRender(false);
  if (energyUi.open) renderEnergySheet();
}

/** La météo extérieure (GET /api/weather), pour l'étiquette du plan : en même temps que la présence. */
async function loadWeather() {
  if (!api.hasToken()) return;
  const session = api.sessionNumber();
  try {
    const view = await api.request("GET", "/api/weather");
    if (session !== api.sessionNumber()) return;
    state.weather = view;
  } catch (error) {
    if (session !== api.sessionNumber()) return;
    if (ext.isMissingRoute(error)) state.weather = null;
    // Autre échec (réseau coupé) : on garde ce qu'on savait.
  }
  scheduleRender(false);
}

function stopPresence() {
  clearInterval(presenceTimer);
  presenceTimer = null;
  state.presence = null;
  state.weather = null;
  state.energy = null;
  energyAt = 0;
  state.phones = null;
  closePhonePick();
}

// ---- « Demandes à valider » : l'accord d'une personne pour un agent d'IA ----------------------------

const requestUi = { busy: new Set(), error: new Map(), guard: agents.createGuard(), guardTimer: null, timer: null, tick: null };

/** Où est un bouton dans la page (ou dans la feuille), sans compter ni le défilement ni les animations. */
function placeOf(node) {
  let y = 0;
  for (let n = node; n; n = n.offsetParent) y += n.offsetTop;
  return y;
}

/** Le défilement de chaque zone autour d'un élément, jusqu'à la page (ou jusqu'à la feuille, posée par-dessus). */
function scrollsAround(node) {
  const out = [];
  for (let n = node; n; n = n.parentElement) {
    out.push([n.scrollTop, n.scrollHeight - n.clientHeight]);
    if (getComputedStyle(n).position === "fixed") break;
  }
  return out;
}

/** Une carte arrivée, partie ou décidée, ou des cartes qui bougent à l'écran : tous les boutons sont grisés 1 s. Le
 *  second toucher d'un double toucher ne doit jamais tomber sur une AUTRE demande, glissée sous le doigt. */
function guardRequests() {
  clearTimeout(requestUi.guardTimer);
  const slot = $("#requests-slot").hidden ? $("#sheet-requests") : $("#requests-slot");
  const rows = slot.hidden ? [] : [...slot.querySelectorAll(".request-actions")];
  const cards = rows.map((row) => [row.dataset.request, placeOf(row)]);
  const wait = requestUi.guard.place({ key: [slot.id, tab, ...cards.map(([id]) => id)].join(), cards, scrolls: scrollsAround(slot) });
  for (const row of rows) {
    const off = requestUi.busy.has(row.dataset.request) || requestUi.guard.held();
    for (const b of row.children) if (b.disabled !== off) b.disabled = off;
  }
  if (wait > 0) requestUi.guardTimer = setTimeout(guardRequests, wait);
}

/** La carte « Demandes à valider » : une section par demande, tout en texte brut (`textContent`). Elle passe
 *  avant l'état de la maison, dans tous les onglets : une demande expire au bout de 5 minutes. Réglages couvre
 *  la page : la carte passe alors en haut de sa feuille. */
function patchRequests() {
  const slot = settingsUi.open ? $("#sheet-requests") : $("#requests-slot");
  const other = settingsUi.open ? $("#requests-slot") : $("#sheet-requests");
  const cards = state.loaded && !state.lostAt ? state.requests : [];
  for (const s of cards.length ? [other] : [other, slot]) {
    s.hidden = true;
    if (s._key) { s._key = ""; s.replaceChildren(); }
  }
  if (!cards.length) { guardRequests(); return; }
  slot.hidden = false;
  const key = JSON.stringify([cards, [...requestUi.busy], [...requestUi.error]]);
  if (slot._key === key) { guardRequests(); return; }
  slot._key = key;
  const title = make("h2", "requests-title", cards.length > 1 ? "Demandes à valider" : "Demande à valider");
  const list = make("div", "requests");
  for (const c of cards) {
    const section = make("section", "card request");
    section.setAttribute("aria-label", agents.titleOf(c));
    const head = make("div", "request-head");
    head.append(make("strong", "", agents.titleOf(c)), make("span", "request-left", agents.expiryText(c.expires)));
    head.lastChild.dataset.expires = String(c.expires);
    section.append(head, make("p", "request-text", c.text));
    if (c.details.length) {
      const why = make("ul", "request-why");
      for (const d of c.details) why.appendChild(make("li", "", d));
      section.appendChild(why);
    }
    const rules = agents.rulesText(c.rules, c.rulesCount);
    if (rules) section.appendChild(make("p", "request-rules", rules.replace(/« /g, "«\u00a0").replace(/ »/g, "\u00a0»")));
    const error = requestUi.error.get(c.id);
    if (error) {
      const p = make("p", "request-error", error);
      p.setAttribute("role", "alert");
      section.appendChild(p);
    }
    const row = make("div", "request-actions");
    row.dataset.request = c.id;
    const approve = make("button", "primary", "Autoriser");
    approve.type = "button";
    approve.setAttribute("aria-label", `Autoriser la demande ${agents.ofAgent(c)}`);
    approve.addEventListener("click", () => decideRequest(c.id, "approve"));
    const refuse = make("button", "btn", "Refuser");
    refuse.type = "button";
    refuse.setAttribute("aria-label", `Refuser la demande ${agents.ofAgent(c)}`);
    refuse.addEventListener("click", () => decideRequest(c.id, "refuse"));
    row.append(approve, refuse);
    section.appendChild(row);
    list.appendChild(section);
  }
  const active = slot.contains(document.activeElement) ? document.activeElement : null;
  const focus = active && [active.closest("[data-request]")?.dataset.request, active.className];
  slot.replaceChildren(title, list);
  guardRequests();
  if (focus) [...slot.querySelectorAll(".request-actions button")].find((b) => b.parentNode.dataset.request === focus[0] && b.className === focus[1])?.focus({ preventScroll: true });
}

async function decideRequest(id, verb) {
  guardRequests(); // la carte a pu bouger sans nouveau rendu : sa place est revue au moment du toucher
  if (requestUi.busy.has(id) || requestUi.guard.held()) return;
  const session = api.sessionNumber();
  requestUi.guard.hold();
  requestUi.busy.add(id);
  requestUi.error.delete(id);
  scheduleRender(false);
  try {
    await api.request("POST", `/api/agent-requests/${id}/${verb}`);
    if (session !== api.sessionNumber()) return;
    state.requests = state.requests.filter((c) => c.id !== id);
  } catch (error) {
    if (session !== api.sessionNumber()) return;
    // La demande n'est plus à valider : sa carte part, le message reste (notification brève).
    if (error?.status === 404 || error?.status === 400) {
      state.requests = state.requests.filter((c) => c.id !== id);
      toast(agents.decisionError(error), { error: true });
    } else requestUi.error.set(id, agents.decisionError(error));
  }
  requestUi.busy.delete(id);
  scheduleRender(false);
  loadRequests();
}

/** Les demandes en attente : à l'ouverture, au retour de l'app, et toutes les 5 s tant qu'il y en a
 *  une (20 s sinon). Un serveur plus ancien n'a pas la route : rien à montrer, sans erreur. */
async function loadRequests() {
  if (!api.hasToken()) return;
  clearTimeout(requestUi.timer);
  // Page cachée : on ne relit pas (le retour de l'app le fait), on repasse plus tard.
  if (document.hidden) {
    requestUi.timer = setTimeout(loadRequests, agents.refreshDelay(state.requests));
    return;
  }
  const session = api.sessionNumber();
  try {
    const view = await api.request("GET", "/api/agent-requests");
    if (session !== api.sessionNumber()) return;
    state.requests = agents.requestCards(view);
  } catch (error) {
    if (session !== api.sessionNumber()) return;
    if (agents.isMissingRoute(error)) state.requests = [];
    // Autre échec (réseau coupé) : on garde ce qu'on savait.
  }
  for (const id of [...requestUi.error.keys()]) if (!state.requests.some((c) => c.id === id)) requestUi.error.delete(id);
  scheduleRender(false);
  clearTimeout(requestUi.timer);
  requestUi.timer = setTimeout(loadRequests, agents.refreshDelay(state.requests));
}

/** Le compte à rebours : chaque seconde, seulement le texte ; une demande expirée disparaît. */
function tickRequests() {
  if (!state.requests.length) return;
  const now = Date.now() / 1000;
  if (state.requests.some((c) => c.expires <= now)) {
    state.requests = state.requests.filter((c) => c.expires > now);
    scheduleRender(false);
    return;
  }
  for (const el of document.querySelectorAll(".request [data-expires]")) {
    el.textContent = agents.expiryText(Number(el.dataset.expires), now);
  }
  guardRequests();
}

function startRequests() {
  clearTimeout(requestUi.timer);
  clearInterval(requestUi.tick);
  loadRequests();
  requestUi.tick = setInterval(tickRequests, 1000);
}

function stopRequests() {
  clearTimeout(requestUi.timer);
  clearInterval(requestUi.tick);
  requestUi.timer = requestUi.tick = null;
  requestUi.busy.clear();
  requestUi.error.clear();
  state.requests = [];
  patchRequests();
}

// ---- « Lequel est votre téléphone ? » (première connexion, ou « Mon téléphone ») ----------------------

const pick = { open: false, first: false, choice: "", phones: null, busy: false, error: "", asked: false };

async function loadPhones(refresh = false) {
  const session = api.sessionNumber();
  try {
    const view = await api.request(refresh ? "POST" : "GET", refresh ? "/api/wifi/refresh" : "/api/wifi/phones", undefined, { timeout: 60_000 });
    if (session !== api.sessionNumber()) return null;
    state.phones = view;
    pick.error = "";
  } catch (error) {
    if (session !== api.sessionNumber()) return null;
    if (presence.isMissingRoute(error)) state.phones = null;
    else if (refresh) pick.error = "La liste n'a pas pu être actualisée.";
  }
  pick.phones = state.phones;
  scheduleRender(true);
  if (pick.open) renderPhonePick();
  return state.phones;
}

/** Après la connexion : si une box est reliée et que la personne n'a pas encore son téléphone, on
 *  demande une fois par ouverture (et pas avant une semaine si elle a dit « plus tard »). */
async function maybeAskPhone() {
  const phones = await loadPhones();
  if (pick.asked || !presence.shouldAskPhone(phones, presence.readLater())) return;
  pick.asked = true;
  openPhonePick(true);
}

function openPhonePick(first) {
  pick.open = true;
  pick.first = first;
  pick.phones = state.phones;
  pick.choice = state.phones?.mine ? state.phones.mine.toLowerCase() : "";
  pick.error = "";
  closeSheet();
  $("#phone-pick").hidden = false;
  document.documentElement.classList.add("noscroll");
  renderPhonePick();
  // Le focus va au titre (lu par le lecteur d'écran), pas sur un bouton radio : aucun choix n'est suggéré.
  $("#pick-heading")?.focus();
}

function closePhonePick() {
  pick.open = false;
  const el = $("#phone-pick");
  if (el) el.hidden = true;
  document.documentElement.classList.remove("noscroll");
}

/** La page « Lequel est votre téléphone ? » (maquette `Mob-Connexion-etats`) : grand titre, une phrase, la
 *  liste des téléphones vus sur le Wi-Fi, « Actualiser la liste », « Plus tard » (première fois), puis le
 *  bouton, toujours actif : sans choix, il demande de choisir (message sous la liste), il ne se grise pas. */
function renderPhonePick() {
  const t = presence.chooserTexts(pick.phones);
  const list = presence.listWithMine(pick.phones);
  const body = $("#pick-body");
  const keep = body.scrollTop;
  $("#pick-cancel").hidden = pick.first;
  body.replaceChildren();
  const heading = make("h1", "pick-title", t.title);
  heading.id = "pick-heading";
  heading.tabIndex = -1;
  body.append(heading, make("p", "pick-intro", t.intro));
  if (list.length) {
    const group = make("div", "list pick-list");
    group.setAttribute("role", "radiogroup");
    group.setAttribute("aria-label", t.listTitle);
    for (const name of list) {
      const row = make("label", "row pick-row");
      const input = make("input");
      input.type = "radio";
      input.name = "tel";
      input.value = name.toLowerCase();
      input.checked = pick.choice === name.toLowerCase();
      input.disabled = pick.busy;
      input.addEventListener("change", () => { pick.choice = input.value; pick.error = ""; renderPhonePick(); body.querySelector("input[type=radio]:checked")?.focus({ preventScroll: true }); });
      row.append(input, make("span", "row-text", name));
      if (input.checked) row.append(icon("check", "ico pick-check"));
      group.appendChild(row);
    }
    body.appendChild(group);
  } else {
    const empty = make("p", "pick-empty", t.empty);
    empty.setAttribute("role", "status");
    body.appendChild(empty);
  }
  const links = make("div", "pick-links");
  const refresh = make("button", "ghost", t.refresh);
  refresh.type = "button";
  refresh.disabled = pick.busy;
  refresh.addEventListener("click", async () => { pick.busy = true; renderPhonePick(); await loadPhones(true); pick.busy = false; renderPhonePick(); });
  links.appendChild(refresh);
  if (pick.first) {
    const later = make("button", "ghost", t.later);
    later.type = "button";
    later.addEventListener("click", () => { presence.writeLater(); closePhonePick(); });
    links.appendChild(later);
  }
  body.appendChild(links);
  if (pick.error) { const e = make("p", "error", pick.error); e.setAttribute("role", "alert"); body.appendChild(e); }
  body.scrollTop = keep;
  const confirm = $("#pick-confirm");
  confirm.textContent = t.confirm;
  confirm.disabled = pick.busy;
}

async function confirmPhonePick() {
  if (pick.busy) return;
  if (!pick.choice || !presence.listWithMine(pick.phones).some((n) => n.toLowerCase() === pick.choice)) {
    pick.error = "Choisissez d'abord un téléphone dans la liste.";
    renderPhonePick();
    return;
  }
  const name = (presence.listWithMine(pick.phones).find((n) => n.toLowerCase() === pick.choice)) ?? pick.choice;
  if (pick.phones?.mine && pick.phones.mine.toLowerCase() === name.toLowerCase()) { closePhonePick(); return; }
  pick.busy = true;
  pick.error = "";
  renderPhonePick();
  const session = api.sessionNumber();
  try {
    const view = await api.request("PUT", "/api/wifi/phone", { phone: name });
    if (session !== api.sessionNumber()) return;
    state.phones = view;
    presence.clearLater();
    pick.busy = false;
    closePhonePick();
    scheduleRender(true);
    loadPresence();
  } catch (error) {
    if (session !== api.sessionNumber()) return;
    pick.busy = false;
    pick.error = presence.chooseError(error);
    await loadPhones();
    renderPhonePick();
  }
}

/** Ce qui reconnaît un contrôle d'un rendu à l'autre : sa clé, sinon son nom (le texte du champ, du bouton). */
function placeKey(node) {
  return node.dataset.focus ?? node.dataset.event ?? `${node.tagName}|${node.getAttribute("aria-label") ?? (node.closest("label") ?? node).textContent}`;
}

/** Refait `root` en gardant la place de la personne : le contrôle qui a le focus, sa sélection de texte et le défilement.
 *  Un contrôle grisé le temps d'une requête ne prend pas le focus : on s'en souvient jusqu'au rendu suivant. */
function keepPlace(root, draw) {
  const active = root.contains(document.activeElement) && document.activeElement !== root ? document.activeElement : null;
  const controls = () => [...root.querySelectorAll("button, input, summary, a[href], [tabindex]")];
  let place = document.activeElement === document.body ? root._place ?? null : null;
  if (active) {
    const key = placeKey(active);
    const typed = active.tagName === "INPUT" && active.type === "text";
    place = { key, rank: controls().filter((n) => placeKey(n) === key).indexOf(active), range: typed ? [active.selectionStart, active.selectionEnd] : null, id: root.dataset.id };
  }
  const tops = [root, document.scrollingElement].map((n) => [n, n.scrollTop]);
  draw();
  for (const [n, top] of tops) if (n.scrollTop !== top) n.scrollTop = top;
  root._place = null;
  if (!place || place.id !== root.dataset.id) return;
  const same = controls().filter((n) => placeKey(n) === place.key);
  const next = same[Math.min(place.rank, same.length - 1)];
  if (!next) return;
  if (next.disabled) { root._place = place; return; }
  next.focus({ preventScroll: true });
  if (place.range && next.type === "text") next.setSelectionRange(...place.range);
}

// ---- Maison : une tuile par pièce (maquettes Mob-Maison*, GABARIT-MOBILE.md « Tuile de pièce ») ------------

/** L'interrupteur 51 × 31 : le vrai champ (transparent) et son dessin. Un geste ne bascule jamais la case : il
 *  demande l'ordre (`onWant(true | false)`) et la case suit l'état de la maison, au rendu suivant. */
function switchControl({ on, tone, label, disabled, key, onWant }) {
  const input = make("input");
  input.type = "checkbox";
  input.setAttribute("role", "switch");
  input.checked = on;
  input.disabled = disabled;
  input.dataset.focus = key;
  input.setAttribute("aria-label", disabled ? `${label}, commande indisponible` : label);
  input.addEventListener("change", () => {
    const want = input.checked;
    input.checked = !want;
    onWant(want);
  });
  const track = make("span", `sw-track ${tone}`);
  track.setAttribute("aria-hidden", "true");
  track.appendChild(make("span", "sw-thumb"));
  return [input, track];
}

/** Allumer ou couper : couper une prise demande d'abord confirmation (elle alimente parfois un frigo). */
async function setPower(dev, want) {
  if (state.lostAt) return;
  if (needsCutConfirmation(dev, want) && !(await askConfirm(cutConfirmation(dev.info.name)))) return;
  sendCommand(dev, "on-off", want ? "On" : "Off", { on: want });
}

/** Un lien vers la fiche d'un appareil : un vrai `<a>` (aucun bouton ni champ dedans). */
function deviceLink(className, id, label) {
  const a = make("a", className);
  a.href = "#maison";
  a.dataset.open = id;
  a.dataset.focus = `open:${id}`;
  a.setAttribute("aria-label", label);
  return a;
}

/** Une lecture de capteur, nue : une icône et un texte (charte v2 : pas de pastille), cible de 44 pt de haut. */
function pillElement(p) {
  const a = deviceLink(`sensor${p.warn ? " warn" : ""}`, p.id, p.label);
  a.appendChild(icon(p.icon));
  if (p.who) a.append(make("span", "sensor-who", p.who), make("span", "sensor-sep", "·"));
  a.appendChild(make("span", "sensor-text", p.text));
  return a;
}

function rowElement(r, lost) {
  const wrap = make("div", `drow${r.stale ? " stale" : ""}${r.pending ? " pending" : ""}`);
  wrap.dataset.device = r.id;
  const a = deviceLink(`drow-open${r.control ? "" : " solo"}`, r.id, r.label);
  a.append(icon(r.icon, `ico drow-icon${r.tone ? ` ${r.tone}` : ""}`), make("span", "drow-name", r.name));
  if (r.value || r.valueTail) {
    const value = make("span", `drow-value${r.valueWarn ? " warn" : ""}`, r.value);
    // « 19,3 °C · Pile faible » : la fin peut être en warn quand le début ne l'est pas.
    if (r.valueTail) value.append(document.createTextNode(r.value ? " · " : ""), make("span", r.valueTail.warn ? "warn" : "", r.valueTail.text));
    a.appendChild(value);
  }
  wrap.appendChild(a);
  const c = r.control;
  if (c?.type === "switch") {
    const sw = make("label", "sw");
    sw.append(...switchControl({
      on: c.on, tone: c.tone, label: c.label, disabled: lost, key: `switch:${r.id}`,
      onWant: (want) => { const dev = state.devices.get(r.id); if (dev) setPower(dev, want); },
    }));
    wrap.appendChild(sw);
  } else if (c?.type === "cover") {
    // `also` : un second bouton, quand le volet n'a jamais dit où il est (ouvrir et fermer).
    for (const one of [c.also, c].filter(Boolean)) {
      const b = make("button", `cover-btn${one === c.also ? " also" : ""}`);
      b.type = "button";
      b.disabled = lost;
      b.dataset.focus = `cover:${r.id}${one === c.also ? ":also" : ""}`;
      b.dataset.action = one.action;
      b.setAttribute("aria-label", lost ? `${one.label}, commande indisponible` : one.label);
      const face = make("span", "cover-face");
      face.setAttribute("aria-hidden", "true");
      face.appendChild(icon(one.icon));
      b.appendChild(face);
      b.addEventListener("click", () => { const dev = state.devices.get(r.id); if (dev) actOn(dev, one.action); });
      wrap.appendChild(b);
    }
  }
  return wrap;
}

function roomElement(key, title) {
  const section = make("section", "room");
  section.dataset.room = key;
  const heading = make("h2", "room-name", title);
  heading.id = `room-${key.replace(/[^\w-]/g, "-")}`;
  section.setAttribute("aria-labelledby", heading.id);
  section._heading = heading;
  return section;
}

/** Remplit une tuile d'après son modèle (`roomModel` ou `bridgeRows`) ; elle n'est refaite que si son
 *  contenu a changé, et le focus clavier y revient. */
function fillRoom(section, title, model, lost) {
  const sig = JSON.stringify([title, model, lost]);
  if (section._sig === sig) return;
  section._sig = sig;
  const focus = section.contains(document.activeElement) ? document.activeElement.dataset.focus : null;
  const head = make("div", "room-head");
  section._heading.textContent = title;
  if (section.dataset.floorName) section._heading.appendChild(make("span", "room-floor", section.dataset.floorName));
  head.appendChild(section._heading);
  const pills = model.pills ?? [];
  if (pills.length || model.temp) {
    const cluster = make("div", "room-sensors");
    for (const p of pills) cluster.appendChild(pillElement(p));
    if (model.temp) {
      const a = make("a", `sensor temp ${model.temp.tone}`);
      a.href = "#temperatures";
      a.dataset.goto = "temps";
      a.dataset.focus = "temp";
      a.setAttribute("aria-label", `${title}, ${model.temp.text.replace(/ /g, " ")} : voir les températures`);
      a.textContent = model.temp.text;
      cluster.appendChild(a);
    }
    head.appendChild(cluster);
  }
  section.replaceChildren(head, ...model.rows.map((r) => rowElement(r, lost)));
  section.classList.toggle("lit", Boolean(model.lit));
  section.classList.toggle("alert", Boolean(model.alert));
  if (focus) [...section.querySelectorAll("[data-focus]")].find((n) => n.dataset.focus === focus)?.focus({ preventScroll: true });
}

const liveExpect = (id) => orders.of(id);

// ---- Maison : l'ordre des pièces (mode Modifier à poignées, archi.md § 5 bis) ----------------------------
// L'ordre est enregistré SUR L'APPAREIL (localStorage « ostal.rooms ») ; un stockage refusé laisse l'ordre en mémoire.
const safeStorage = () => { try { return window.localStorage; } catch { return null; } };
const roomOrder = { saved: loadRoomOrder(safeStorage()) };
const roomEdit = { active: false, order: [], planKeys: [], rooms: [], titles: new Map(), floors: new Map(), grouped: false, drag: null, stale: false };

/** Les étages du plan, `{ id, name }`, dans l'ordre du plan. */
const planFloors = () => (state.plan?.floors ?? []).map((f) => ({ id: String(f.id), name: f.name }));

/** Les pièces montrées par Maison (celles qui ont un appareil), `{ key, title, floor }`, dans l'ordre du plan : l'entrée
 *  des fonctions pures d'affichage.js (même forme que la fixture `fixtures/maison-groupes.json`). */
function shownRooms(layout) {
  const floorOf = new Map();
  for (const f of state.plan?.floors ?? []) for (const r of f.rooms ?? []) floorOf.set(`${f.id}/${r.id}`, String(f.id));
  return layout.groups.filter((g) => g.key !== "loose").map((g) => ({ key: g.key, title: g.title, floor: floorOf.get(g.key) ?? "" }));
}

/** Les boutons de la rangée de titre selon le mode : « Terminé » remplace le mode et « ⋯ » pendant l'édition. */
function syncHeaderButtons() {
  const editing = roomEdit.active && tab === "devices";
  $("#rooms-done").hidden = !editing;
  $("#settings-open").hidden = tab !== "devices" || editing;
  modeChip.hidden = editing || !(state.loaded && state.hasMode);
}

function enterRoomEdit() {
  if (roomEdit.active) return;
  roomEdit.active = true;
  roomEdit.order = roomOrder.saved ?? [];
  // « Modifier mon ordre… » : on modifie Mon ordre, c'est donc lui qu'on voit en sortant.
  if (vueUi.tri !== "perso") setVueSetting({ tri: "perso" });
  syncHeaderButtons();
  syncMaisonBar();
  patchAlert();
  structureDirty = true;
  render();
  $("#rooms-done").focus({ preventScroll: true });
}

function leaveRoomEdit({ focusLink = false } = {}) {
  if (!roomEdit.active) return;
  roomEdit.active = false;
  roomEdit.drag = null;
  syncHeaderButtons();
  syncMaisonBar();
  patchAlert();
  structureDirty = true;
  view._tab = null;
  render();
  if (focusLink) $("#affichage-open")?.focus({ preventScroll: true });
}

/** Enregistre un nouvel ordre : en mémoire toujours, sur l'appareil si le stockage le veut ; l'ordre du plan
 *  lui-même n'est pas enregistré (la clé disparaît : le plan, modifié sur le Mac, reste la référence). */
function commitRoomOrder(order) {
  roomEdit.order = order;
  roomOrder.saved = orderToSave(order, roomEdit.rooms);
  saveRoomOrder(safeStorage(), roomOrder.saved);
}

function resetRoomOrder() {
  roomEdit.order = [...roomEdit.planKeys];
  roomOrder.saved = null;
  saveRoomOrder(safeStorage(), null);
  announceRooms("Ordre du plan rétabli.");
  structureDirty = true;
  view._tab = null;
  render();
  $("#rooms-done").focus({ preventScroll: true });
}

function announceRooms(text) {
  const live = view.querySelector("#rank-live");
  if (live) live.textContent = text;
}

function syncResetButton(order = roomEdit.order) {
  const button = view.querySelector("#rank-reset");
  if (button) button.hidden = !differsFromPlan(order, roomEdit.planKeys);
}

function gripLabel(key, index, count, floorName = null) {
  return `Déplacer ${movedText(roomEdit.titles.get(key), index, count, floorName)}`;
}

/** Le nom de l'étage d'une liste du mode Modifier (groupé), ou null. */
const listFloorName = (list) => (list?.dataset.floor ? roomEdit.floors.get(list.dataset.floor) ?? null : null);

/** Déplace une pièce de `from` à `to` dans SA liste : en groupé, dans son étage seulement (les pièces des autres étages
 *  gardent leur place absolue dans `ostal.rooms`) ; sinon dans la liste complète. */
function movedOrder(list, from, to) {
  return list?.dataset.floor ? moveInFloor(roomEdit.order, roomEdit.rooms, list.dataset.floor, from, to) : moveItem(roomEdit.order, from, to);
}

const renderRoomEditNow = () => renderRoomEdit(groups(state.devices, state.plan));

/** La liste des pièces réduites à leur rangée : nom, poignée. Refaite seulement si l'ordre ou les noms changent,
 *  et jamais pendant un glissement (l'état en direct de la maison ne le casse pas : il attend la fin). Groupé par étage
 *  (menu Affichage) : une liste par étage, sous son titre ; une pièce ne change pas d'étage en glissant. */
function renderRoomEdit(layout) {
  const rooms = shownRooms(layout);
  const floors = planFloors();
  roomEdit.rooms = rooms;
  roomEdit.planKeys = rooms.map((r) => r.key);
  roomEdit.titles = new Map(rooms.map((r) => [r.key, r.title]));
  roomEdit.floors = new Map(floors.map((f) => [f.id, f.name]));
  roomEdit.grouped = vueUi.grouper;
  roomEdit.order = mergeOrder(rooms, roomEdit.order);
  if (roomEdit.drag) { roomEdit.stale = true; return; }
  const hasLoose = layout.groups.some((g) => g.key === "loose");
  const signature = JSON.stringify(["edit", roomEdit.grouped, hasLoose, roomEdit.order, roomEdit.order.map((k) => roomEdit.titles.get(k)), floors]);
  if (view._tab === "devices-edit" && view._signature === signature) { syncResetButton(); return; }
  const focus = view.contains(document.activeElement) ? document.activeElement.dataset.focus : null;
  view._signature = signature;
  view._tab = "devices-edit";
  const floorOf = new Map(rooms.map((r) => [r.key, r.floor]));
  const lists = roomEdit.grouped
    ? floors.map((f) => ({ floor: f, keys: roomEdit.order.filter((k) => floorOf.get(k) === f.id) })).filter((l) => l.keys.length)
    : [{ floor: null, keys: roomEdit.order }];
  const parts = [make("p", "rank-intro", roomEdit.grouped ? "Glissez une pièce par sa poignée. En mode groupé, elle se déplace dans son étage." : "Glissez une pièce par sa poignée.")];
  lists.forEach(({ floor, keys }, n) => {
    const list = make("ol", "rank-list");
    if (n === 0) list.id = "rank-list";
    if (floor) {
      const title = make("h2", "floor-title", floorTitle(floor.name, keys.length));
      title.id = `rank-floor-${n}`;
      list.dataset.floor = floor.id;
      list.setAttribute("aria-labelledby", title.id);
      parts.push(title);
    } else list.setAttribute("aria-label", "Ordre des pièces");
    keys.forEach((key, index) => {
      const li = make("li", "rank");
      li.dataset.key = key;
      const grip = make("button", "grip");
      grip.type = "button";
      grip.dataset.focus = `grip:${key}`;
      grip.setAttribute("aria-label", gripLabel(key, index, keys.length, floor?.name ?? null));
      grip.setAttribute("aria-pressed", "false");
      grip.appendChild(icon("grip"));
      grip.addEventListener("pointerdown", (e) => startGrab(e, li, grip));
      grip.addEventListener("keydown", (e) => keyMove(e, key));
      li.append(make("span", "rank-name", roomEdit.titles.get(key)), grip);
      list.appendChild(li);
    });
    parts.push(list);
  });
  // « Sans pièce » ne se déplace pas : il reste à la fin (sous « Autres » en groupé).
  if (roomEdit.grouped && hasLoose) parts.push(make("h2", "floor-title", "Autres"), make("p", "rank-note", "Sans pièce · reste à la fin"));
  const reset = make("button", "room-edit-link", "Rétablir l'ordre du plan");
  reset.id = "rank-reset";
  reset.type = "button";
  reset.hidden = !differsFromPlan(roomEdit.order, roomEdit.planKeys);
  reset.addEventListener("click", resetRoomOrder);
  const live = make("div", "sr-only");
  live.id = "rank-live";
  live.setAttribute("role", "status");
  live.setAttribute("aria-live", "polite");
  view.replaceChildren(...parts, reset, live);
  if (focus) [...view.querySelectorAll("[data-focus]")].find((n) => n.dataset.focus === focus)?.focus({ preventScroll: true });
}

/** Au clavier : flèches haut et bas sur la poignée. */
function keyMove(e, key) {
  if (e.key !== "ArrowUp" && e.key !== "ArrowDown") return;
  e.preventDefault();
  const list = e.currentTarget.closest("ol");
  const keys = [...(list?.children ?? [])].map((li) => li.dataset.key);
  const from = keys.indexOf(key);
  const to = from + (e.key === "ArrowUp" ? -1 : 1);
  if (from < 0 || to < 0 || to >= keys.length) return;
  const floorName = listFloorName(list);
  commitRoomOrder(movedOrder(list, from, to));
  view._signature = null;
  renderRoomEditNow();
  announceRooms(movedText(roomEdit.titles.get(key), to, keys.length, floorName));
}

/** Glisser par la poignée : la rangée saisie suit le doigt, les autres s'écartent (transformations seulement,
 *  le DOM n'est refait qu'au relâchement : la saisie du pointeur ne se perd pas). */
function startGrab(e, li, grip) {
  if (roomEdit.drag || (e.pointerType === "mouse" && e.button !== 0)) return;
  const list = li.parentElement;
  const items = [...list.children];
  const from = items.indexOf(li);
  const rowH = li.getBoundingClientRect().height || 45;
  const key = li.dataset.key;
  const drag = { key, from, to: from, startY: e.clientY, rowH, items, grip, li };
  roomEdit.drag = drag;
  try { grip.setPointerCapture(e.pointerId); } catch { /* sans capture, les événements restent sur la poignée */ }
  li.classList.add("grabbed");
  grip.setAttribute("aria-pressed", "true");
  e.preventDefault();
  const move = (ev) => {
    const max = (items.length - 1 - from) * rowH;
    const dy = Math.max(-from * rowH, Math.min(max, ev.clientY - drag.startY));
    li.style.transform = `translateY(${dy}px)`;
    const to = Math.max(0, Math.min(items.length - 1, Math.round(from + dy / rowH)));
    items.forEach((item, i) => {
      if (item === li) return;
      const shift = from < to && i > from && i <= to ? -rowH : from > to && i >= to && i < from ? rowH : 0;
      item.style.transform = shift ? `translateY(${shift}px)` : "";
    });
    if (to !== drag.to) {
      drag.to = to;
      announceRooms(movedText(roomEdit.titles.get(key), to, items.length, listFloorName(list)));
    }
    syncResetButton(movedOrder(list, from, to));
  };
  const end = (ev) => {
    grip.removeEventListener("pointermove", move);
    grip.removeEventListener("pointerup", end);
    grip.removeEventListener("pointercancel", end);
    try { grip.releasePointerCapture(ev.pointerId); } catch { /* déjà relâchée */ }
    const cancelled = ev.type === "pointercancel";
    items.forEach((item) => { item.style.transform = ""; });
    roomEdit.drag = null;
    const floorName = listFloorName(list);
    if (!cancelled && drag.to !== from) commitRoomOrder(movedOrder(list, from, drag.to));
    view._signature = null;
    roomEdit.stale = false;
    renderRoomEditNow();
    if (!cancelled && drag.to !== from) announceRooms(movedText(roomEdit.titles.get(key), drag.to, items.length, floorName));
    view.querySelector(`[data-focus="grip:${CSS.escape(key)}"]`)?.focus({ preventScroll: true });
    if (roomEdit.stale) { roomEdit.stale = false; scheduleRender(true); }
  };
  grip.addEventListener("pointermove", move);
  grip.addEventListener("pointerup", end);
  grip.addEventListener("pointercancel", end);
}

$("#rooms-done").addEventListener("click", () => leaveRoomEdit({ focusLink: true }));

// ---- Maison : Liste ou Plan (l'ancien onglet Plan), réglages gardés sur l'appareil (« ostal.vue », affichage.js) ----
const vueUi = loadVue(safeStorage());

/** Change un ou plusieurs réglages d'affichage : en mémoire toujours, sur l'appareil si le stockage le veut. */
function setVueSetting(patch) {
  Object.assign(vueUi, patch);
  saveVue(safeStorage(), vueUi);
}

/** La barre de Maison (segment Liste · Plan) : seulement sur Maison, hors du mode Modifier. */
function syncMaisonBar() {
  const bar = $("#maison-bar");
  bar.hidden = tab !== "devices" || roomEdit.active;
  bar.dataset.vue = vueUi.vue;
  bar.querySelectorAll("[data-vue]").forEach((b) => b.setAttribute("aria-pressed", String(b.dataset.vue === vueUi.vue)));
}

/** Passe Maison en Liste ou en Plan ; le défilement de la Liste est gardé, le Plan s'ouvre en haut. */
function setMaisonVue(next) {
  if (next !== "liste" && next !== "plan") return;
  if (tab !== "devices") selectTab("devices");
  if (vueUi.vue === next) return;
  if (vueUi.vue === "liste") scrollOf.set("liste", window.scrollY);
  setVueSetting({ vue: next });
  if (next === "liste") stopPlan();
  syncMaisonBar();
  view._tab = null;
  structureDirty = true;
  window.scrollTo(0, 0);
  render();
  if (next === "liste" && scrollOf.get("liste")) window.scrollTo(0, scrollOf.get("liste"));
  updateTitleFold();
}
$("#vue-seg").addEventListener("click", (e) => {
  const b = e.target.closest("[data-vue]");
  if (b) setMaisonVue(b.dataset.vue);
});

// ---- Maison : le menu « Affichage » (planches D-Mob-Affichage, D-Tablette-Maison) ----
// Grouper par étage, trier les pièces (Ordre du plan · Mon ordre · Nom (A → Z)), « Modifier mon ordre… ». Chaque choix
// s'applique tout de suite à la Liste, derrière ; rien ne part au serveur.
const affUi = { open: false };
const SORTS = [{ id: "plan", label: "Ordre du plan" }, { id: "perso", label: "Mon ordre" }, { id: "nom", label: "Nom (A → Z)" }];

function openAffichage() {
  if (tab !== "devices" || vueUi.vue !== "liste" || roomEdit.active) return;
  closeSheet();
  affUi.open = true;
  $("#sheet-title").textContent = "Affichage";
  renderAffichage();
  showSheet("", "menu");
}

function applyAffichage(patch) {
  setVueSetting(patch);
  structureDirty = true;
  render();
  renderAffichage();
}

function renderAffichage() {
  if (!affUi.open) return;
  const body = $("#sheet-body");
  const focus = body.contains(document.activeElement) ? document.activeElement.dataset.focus : null;
  body.dataset.id = "affichage";
  const stack = make("div", "stack affichage");
  // 1. Grouper par étage : un interrupteur, avec ce qu'il fait en une ligne.
  const group = make("div", "list");
  const row = make("label", "row");
  const input = make("input");
  input.type = "checkbox";
  input.setAttribute("role", "switch");
  input.checked = vueUi.grouper;
  input.dataset.focus = "aff-grouper";
  input.addEventListener("change", () => applyAffichage({ grouper: input.checked }));
  const sw = make("span", "toggle");
  sw.append(input, make("span", "track"));
  const text = make("span", "row-text");
  text.append(make("span", "", "Grouper par étage"), make("span", "row-sub", "Un titre par étage ; l'ordre choisi s'applique dans chaque étage."));
  row.append(text, sw);
  group.appendChild(row);
  // 2. Le tri : trois choix, une coche devant le choix.
  const sortTitle = make("p", "group-title", "Trier les pièces");
  sortTitle.id = "aff-tri";
  const sorts = make("div", "list sort-list");
  sorts.setAttribute("role", "group");
  sorts.setAttribute("aria-labelledby", sortTitle.id);
  for (const s of SORTS) {
    const b = make("button", "row sort-row");
    b.type = "button";
    b.dataset.focus = `aff-tri-${s.id}`;
    b.setAttribute("aria-pressed", String(vueUi.tri === s.id));
    const mark = icon("check", "ico sort-check");
    mark.setAttribute("aria-hidden", "true");
    b.append(mark, make("span", "row-text", s.label));
    b.addEventListener("click", () => { if (vueUi.tri !== s.id) applyAffichage({ tri: s.id }); });
    sorts.appendChild(b);
  }
  // 3. Modifier mon ordre… (le mode Modifier à poignées) ; il faut au moins deux pièces.
  const edit = make("div", "list");
  const canReorder = roomEdit.planKeys.length >= 2;
  const link = make("button", "row aff-edit", "Modifier mon ordre…");
  link.type = "button";
  link.dataset.focus = "aff-edit";
  link.disabled = !canReorder;
  link.addEventListener("click", () => { closeSheet(); enterRoomEdit(); });
  edit.appendChild(link);
  stack.append(group, sortTitle, sorts, edit, make("p", "sheet-foot", "Ces réglages restent sur cet appareil."));
  body.replaceChildren(stack);
  if (focus) [...body.querySelectorAll("[data-focus]")].find((n) => n.dataset.focus === focus)?.focus({ preventScroll: true });
}
$("#affichage-open").addEventListener("click", openAffichage);

/** `#plan` (ancien onglet Plan, signet ou écran d'accueil) : Maison › Plan, et l'adresse redevient celle de l'app. */
function openPlanFromHash() {
  history.replaceState(null, "", location.pathname + location.search);
  setMaisonVue("plan");
}
window.addEventListener("hashchange", () => { if (api.hasToken() && isPlanHash(location.hash)) openPlanFromHash(); });

/** La page Maison. Rien avant la première pièce (ni état, ni présence, ni météo, ni « Installer », ni titre
 *  « Pièces ») : la ligne d'alerte (`patchAlert`) et la demande d'un agent d'IA qui attend l'accord d'une personne
 *  (`patchRequests`, rare, 5 minutes) sont posées hors de `#view`. Une tuile par pièce, dans l'ordre du
 *  plan, puis « Sans pièce » et « Ponts ». */
function renderDevices() {
  const layout = groups(state.devices, state.plan);
  if (roomEdit.active) {
    renderRoomEdit(layout);
    if (sheetId) renderSheet();
    return;
  }
  const rooms = shownRooms(layout);
  roomEdit.planKeys = rooms.map((r) => r.key);
  const byKey = new Map(layout.groups.map((g) => [g.key, g]));
  // Le menu Affichage : groupé par étage ou non, trié par le plan, Mon ordre (« ostal.rooms ») ou le nom (affichage.js).
  const shown = arrange({ floors: planFloors(), rooms, loose: byKey.has("loose"), bridges: layout.bridges.length > 0, grouper: vueUi.grouper, tri: vueUi.tri, saved: roomOrder.saved });
  // Non groupé, à partir de deux étages : la petite note d'étage à côté du nom de la pièce, montrée sur bureau seulement
  // (comme l'app de bureau ; téléphone et tablette gardent M-08 : l'étage n'est jamais écrit sur la section).
  const floorName = new Map(planFloors().map((f) => [f.id, f.name]));
  const floorNote = new Map(!shown.grouped && floorName.size > 1 ? rooms.map((r) => [r.key, floorName.get(r.floor) ?? ""]) : []);
  const hasRooms = (state.plan?.floors ?? []).some((f) => (f.rooms ?? []).length > 0);
  const signature = JSON.stringify([shown, layout.groups.map((g) => [g.key, g.title]), state.devices.size === 0, hasRooms]);
  if (structureDirty || view._signature !== signature || view._tab !== "devices") {
    view._signature = signature;
    view._tab = "devices";
    view.replaceChildren();
    if (state.devices.size === 0) view.appendChild(make("p", "empty", "Aucun appareil sur ce serveur. Ajoutez-en depuis l'app Ostal sur le Mac."));
    else if (!hasRooms) view.appendChild(make("p", "room-note", "Dessinez le plan sur le Mac pour grouper par pièce."));
    const list = make("div", `rooms${shown.grouped ? " grouped" : ""}`);
    list.id = "rooms";
    view.appendChild(list);
    // Groupé : le titre d'étage (« Rez-de-chaussée · 3 pièces ») au-dessus de ses cartes ; Sans pièce et Ponts sous « Autres ».
    for (const sec of shown.sections) {
      if (sec.title) list.appendChild(make("h2", "floor-title", sec.title));
      for (const key of sec.keys) {
        if (key === "bridges") {
          const section = roomElement("bridges", "Ponts");
          section.classList.add("bridges");
          list.appendChild(section);
        } else if (byKey.has(key)) {
          const section = roomElement(key, byKey.get(key).title);
          if (floorNote.get(key)) section.dataset.floorName = floorNote.get(key);
          list.appendChild(section);
        }
      }
    }
    const rooms = list;
    // La section « Électricité », « Gaz » ou « Énergie » (extensions Linky et Gaz) : en fin de liste, seulement quand elle a un relevé.
    const energySlot = make("div");
    energySlot.id = "energy-slot";
    energySlot.hidden = true;
    rooms.appendChild(energySlot);
    // « Modifier mon ordre… » est dans le menu Affichage (décision du 8/12) : plus de lien en fin de liste.
    structureDirty = false;
  }
  const lost = Boolean(state.lostAt);
  for (const g of layout.groups) {
    const section = view.querySelector(`.room[data-room="${CSS.escape(g.key)}"]`);
    if (!section) continue;
    const model = roomModel(g.ids, state.devices, { average: layout.averages.get(g.key) ?? null, named: g.key === "loose", expectOf: liveExpect, room: g.key === "loose" ? null : g.title });
    fillRoom(section, g.title, model, lost);
  }
  const bridges = view.querySelector(".room.bridges");
  if (bridges) fillRoom(bridges, "Ponts", { pills: [], temp: null, rows: bridgeRows(layout.bridges, state.devices), lit: false, alert: layout.bridges.some((id) => state.devices.get(id)?.status?.state === "unreachable") }, lost);
  patchEnergy();
  if (sheetId) renderSheet();
}

/** La section « Électricité » (ou « Gaz », ou « Énergie » pour les deux) de Maison : la bande d'en-tête
 *  (aplat `surface`, 44) puis une rangée-lien par fluide (« Électricité, hier · 12,3 kWh », « Gaz, hier · 67,0 kWh », 45)
 *  qui ouvre la page Consommation sur ce fluide. Cachée sans relevé. */
function patchEnergy() {
  const slot = $("#energy-slot");
  if (!slot) return;
  const title = en.sectionTitle(state.energy);
  const rows = en.tileRows(state.energy);
  slot.hidden = !title || !rows.length;
  const key = JSON.stringify([title, rows]);
  if (slot._key === key) return;
  slot._key = key;
  if (slot.hidden) { slot.replaceChildren(); return; }
  const section = make("section", "room energy");
  const head = make("div", "room-head");
  const h = make("h2", "room-name", title);
  h.id = "room-energy";
  section.setAttribute("aria-labelledby", h.id);
  head.appendChild(h);
  section.appendChild(head);
  for (const model of rows) {
    const row = make("button", "row energy-row");
    row.type = "button";
    row.dataset.focus = `energy-${model.fluid}`;
    row.setAttribute("aria-label", model.aria);
    row.append(make("span", "row-text", model.label), make("span", "row-value", model.value), icon("chevron", "ico chev"));
    row.addEventListener("click", () => openEnergySheet(model.fluid));
    section.appendChild(row);
  }
  slot.replaceChildren(section);
}

// ---- Page Consommation (feuille) ---------------------------------------------------------------------
// Le graphique combiné : électricité, gaz, maison vide (GET /api/mode/history) et température dehors (`outside` de
// GET /api/energy), chaque série masquable ; `pick` : le jour (ou le mois) lu sous le doigt.
const energyUi = { open: false, period: "days", show: { electricity: true, gas: true, away: true, temp: true }, pick: null, modes: null, modesAt: 0 };
const ENERGY_PERIODS = [{ key: "days", label: "30 jours" }, { key: "months", label: "12 mois" }];

function openEnergySheet() {
  closeSheet();
  energyUi.open = true;
  energyUi.pick = null;
  $("#sheet-title").textContent = "Consommation";
  renderEnergySheet();
  showSheet("tall");
  loadEnergy(true);
  loadModeHistory();
}

/** Le mode de la maison jour par jour (6 mois au plus), relu au plus toutes les 10 minutes. Un serveur plus ancien
 *  n'a pas la route : pas de fond, sans erreur. */
async function loadModeHistory() {
  if (!api.hasToken() || Date.now() - energyUi.modesAt < 10 * 60_000) return;
  energyUi.modesAt = Date.now();
  const since = new Date();
  since.setFullYear(since.getFullYear() - 1);
  try {
    energyUi.modes = await api.request("GET", `/api/mode/history?since=${en.dateKey(since)}`);
  } catch (error) {
    if (en.isMissingRoute(error)) energyUi.modes = null;
    else energyUi.modesAt = 0;
  }
  if (energyUi.open) renderEnergySheet();
}

/** Une rangée de segments (`aria-pressed`) : `choices` [{ key, label }], `current`, `pick(key)`. */
function segmentRow(label, choices, current, pick) {
  const seg = make("div", "segment");
  seg.setAttribute("role", "group");
  seg.setAttribute("aria-label", label);
  for (const c of choices) {
    const b = make("button");
    b.type = "button";
    b.setAttribute("aria-pressed", String(current === c.key));
    b.appendChild(make("span", "", c.label));
    b.addEventListener("click", () => { if (current !== c.key) pick(c.key); });
    seg.appendChild(b);
  }
  return seg;
}

function renderEnergySheet() {
  const body = $("#sheet-body");
  body.dataset.id = "energy";
  const e = en.electricity(state.energy);
  const g = en.gas(state.energy);
  const stack = make("div", "stack energy-page");
  if (!e && !g) {
    stack.appendChild(make("p", "group-note", "Pas encore de relevé. Les extensions « Électricité (Linky) » et « Gaz (GRDF) » se règlent dans Ostal Server, sur le Mac."));
    body.replaceChildren(stack);
    return;
  }
  const today = en.dateKey(new Date());
  const months = energyUi.period === "months";
  stack.appendChild(segmentRow("Période", ENERGY_PERIODS, energyUi.period, (k) => { energyUi.period = k; energyUi.pick = null; renderEnergySheet(); }));
  const entries = months ? en.comboMonths(state.energy, energyUi.modes, 12, today) : en.comboDays(state.energy, energyUi.modes, 30, today);
  const series = en.comboSeries(entries).filter((s) => s.present);
  const show = Object.fromEntries(series.map((s) => [s.key, energyUi.show[s.key] !== false]));
  // La légende : une case par série qui a des données (masquer, afficher).
  const legend = make("div", "combo-legend");
  legend.setAttribute("role", "group");
  legend.setAttribute("aria-label", "Séries affichées");
  for (const s of series) {
    const label = make("label", `combo-key ${s.cls}`);
    const box = make("input");
    box.type = "checkbox";
    box.checked = show[s.key];
    box.addEventListener("change", () => { energyUi.show[s.key] = box.checked; renderEnergySheet(); });
    const swatch = make("span", "combo-swatch");
    swatch.setAttribute("aria-hidden", "true");
    label.append(box, swatch, make("span", "", s.name));
    legend.appendChild(label);
  }
  // La lecture du jour sous le doigt, au-dessus du graphique (place gardée : rien ne bouge).
  const readout = make("div", "combo-readout");
  readout.setAttribute("aria-live", "polite");
  const chart = comboChart(entries, show, { ariaLabel: months ? "Consommation par mois sur 12 mois (kWh), part du temps où la maison était vide et température extérieure moyenne" : "Consommation par jour sur 30 jours (kWh), part du temps où la maison était vide et température extérieure moyenne" });
  const host = make("div", "chart-host combo-host");
  host.appendChild(chart.svg);
  const zoom = make("div", "combo-zoom");
  const pickAt = (i) => {
    const entry = entries[i] ?? null;
    energyUi.pick = entry?.key ?? null;
    if (!entry) { chart.cursor.hide(); readout.replaceChildren(make("span", "combo-hint", chart.hasData ? `Touchez le graphique pour lire un ${months ? "mois" : "jour"}.` : "")); }
    else {
      chart.cursor.show(i);
      const items = en.comboReadout(entry, show).map((it) => {
        const item = make("span", `combo-item ${it.cls}`);
        const sw = make("span", "combo-swatch");
        sw.setAttribute("aria-hidden", "true");
        item.append(sw, make("span", "combo-name", it.name), make("span", "combo-value", it.value));
        return item;
      });
      readout.replaceChildren(make("span", "combo-when", entry.title), ...items);
    }
    renderZoom(zoom, show.electricity ? e : null, months ? null : entry?.key);
  };
  if (chart.hasData) {
    chart.svg.setAttribute("tabindex", "0");
    const onPointer = (ev) => {
      const box = chart.svg.getBoundingClientRect();
      if (box.width > 0) pickAt(chart.indexAt(((ev.clientX - box.left) / box.width) * 393));
    };
    chart.svg.addEventListener("pointerdown", onPointer);
    chart.svg.addEventListener("pointermove", (ev) => { if (ev.pointerType === "mouse" || ev.buttons) onPointer(ev); });
    chart.svg.addEventListener("keydown", (ev) => {
      const i = entries.findIndex((x) => x.key === energyUi.pick);
      if (ev.key === "ArrowLeft") { ev.preventDefault(); pickAt(i < 0 ? entries.length - 1 : Math.max(0, i - 1)); }
      else if (ev.key === "ArrowRight") { ev.preventDefault(); pickAt(i < 0 ? entries.length - 1 : Math.min(entries.length - 1, i + 1)); }
      else if (ev.key === "Escape") pickAt(-1);
    });
  }
  stack.append(make("p", "group-title", months ? "kWh par mois" : "kWh par jour"), readout, host, legend);
  pickAt(entries.findIndex((x) => x.key === energyUi.pick));
  const note = en.comboNote(entries, energyUi.modes, months);
  if (note) stack.appendChild(make("p", "group-note", note));
  stack.appendChild(zoom);
  // Les chiffres de chaque fluide.
  const bars = (f) => (months ? en.monthBars(f.daily, 12, today) : en.dayBars(f.daily, 30, today));
  const facts = make("div", "list");
  const fact = (label, value) => {
    const row = make("div", "row");
    row.append(make("span", "row-text", label), make("span", "row-value", value));
    return row;
  };
  const period = months ? "sur 12 mois" : "sur 30 jours";
  if (e) {
    const sum = en.total(bars(e));
    facts.appendChild(fact("Électricité hier", e.yesterday ? en.kwhText(e.yesterday.kwh) : "pas encore relevé"));
    facts.appendChild(fact(`Électricité ${period}`, sum.count ? en.kwhText(sum.kwh) : "—"));
  }
  if (g) {
    const day = (d) => `${en.kwhText(d.kwh)}${Number.isFinite(d.m3) ? ` · ${en.m3Text(d.m3)}` : ""}`;
    if (Number.isFinite(g.yesterday?.kwh)) facts.appendChild(fact("Gaz hier", day(g.yesterday)));
    else if (Number.isFinite(g.latest?.kwh)) facts.appendChild(fact(`Gaz, dernier jour (${en.shortDay(g.latest.date)})`, day(g.latest)));
    else facts.appendChild(fact("Gaz hier", "pas encore relevé"));
    const b = bars(g);
    const sum = en.total(b);
    const vol = en.volumeTotal(g.volume, b);
    facts.appendChild(fact(`Gaz ${period}`, sum.count ? `${en.kwhText(sum.kwh)}${vol.count ? ` · ${en.m3Text(vol.m3)}` : ""}` : "—"));
  }
  stack.appendChild(facts);
  for (const [f, isGas] of [[e, false], [g, true]]) {
    if (!f) continue;
    const note2 = isGas ? en.gasStateNote(f) : en.stateNote(f);
    if (note2) stack.appendChild(make("p", "group-note", note2));
    const at = Number.isFinite(f.last_ok) ? ` Dernier relevé à ${clockText(f.last_ok * 1000)}.` : "";
    const source = isGas ? "Gaz : relevés du compteur Gazpar, lus dans l'espace client GRDF, avec 1 à 2 jours de retard." : "Électricité : relevés d'Enedis par Conso API, avec un jour de retard.";
    stack.appendChild(make("p", "group-note", `${source}${at}`));
  }
  body.replaceChildren(stack);
}

/** Le zoom à la demi-heure de l'électricité : le jour lu s'il a sa courbe (7 derniers jours), sinon la veille. */
function renderZoom(zoom, e, key) {
  zoom.replaceChildren();
  if (!e) return;
  const day = key && en.dayCurve(e.curve, key).length ? key : e.yesterday?.date;
  const curve = day ? en.dayCurve(e.curve, day) : [];
  if (!curve.length) return;
  const start = en.fromKey(day);
  start.setHours(0, 0, 0, 0);
  const t0 = start.getTime() / 1000;
  const host = make("div", "chart-host");
  host.appendChild(lineChart([{ colorIndex: 1, points: curve }], t0, t0 + 86400, { width: 393, height: 160, ariaLabel: `Puissance moyenne d'électricité par demi-heure, ${en.dayLabel(day)}, en kW` }));
  zoom.append(make("p", "group-title", `${en.dayLabel(day)}, électricité en kW par demi-heure`), host);
}

// ---------------------------------------------------------------------------
// Rendu : températures (tous les capteurs sur un seul graphique, voir temps.js)
// ---------------------------------------------------------------------------
const historyCache = new Map(); // id -> { at, points } (courbe 24 h de la fiche d'un appareil)
const HISTORY_TTL_MS = 60_000;

async function loadHistory(id) {
  const cached = historyCache.get(id);
  if (cached && Date.now() - cached.at < HISTORY_TTL_MS) return cached.points;
  const until = Math.floor(Date.now() / 1000);
  const response = await api.request("GET", `/api/devices/${id}/history?since=${until - 86400}&until=${until}&metrics=temperature&buckets=144`);
  const points = (response?.points ?? []).filter((p) => p.metric === "temperature");
  historyCache.set(id, { at: Date.now(), points });
  return points;
}

let temps = null;

function stopTemps() {
  temps?.destroy();
  temps = null;
}

/** Les thermomètres (hors ponts), dans l'ordre du plan, avec leur pièce et leur état actuel. */
function tempSensors() {
  const out = [];
  for (const g of groups(state.devices, state.plan).groups) {
    for (const id of g.ids) {
      const d = state.devices.get(id);
      if (!d?.info.caps.temperature) continue;
      out.push({
        id, label: d.info.name, room: g.key === "loose" ? null : g.title,
        stale: isStale(d), current: temperature(d), humidity: d.latest?.humidity?.value ?? null, mode: d.mode,
      });
    }
  }
  return out;
}

/** La rangée « À l'extérieur » : seulement si l'extension Météo fournit déjà une température. */
const outsideNow = () => (state.loaded ? ext.outsideRow(state.weather) : null);

function renderTemps() {
  const sensors = tempSensors();
  const signature = JSON.stringify([sensors.map((s) => [s.id, s.label, s.room]), outsideNow() !== null]);
  if (view._tab === "temps" && temps && view._tempSignature === signature) { temps.refreshLive(); return; }
  stopTemps();
  view._tab = "temps";
  view._tempSignature = signature;
  view.replaceChildren();
  if (!sensors.length) {
    // Aucun thermomètre : un état vide au centre (le Mac sait en ajouter), pas de graphique.
    const empty = make("div", "empty-state temps-empty");
    empty.append(make("strong", "", "Aucun thermomètre"), make("p", "", "Ajoutez-en sur le Mac."));
    view.appendChild(empty);
    return;
  }
  temps = mountTemps(view, { request: api.request, getSensors: tempSensors, getOutside: outsideNow, getWeather: () => (state.loaded ? state.weather : null) });
}

// ---------------------------------------------------------------------------
// Rendu : plan de la maison (lecture seule ; un tap sur un appareil ouvre la même feuille de
// détail que la page Appareils, voir plan.js)
// ---------------------------------------------------------------------------
let plan = null;

function stopPlan() {
  plan?.destroy();
  plan = null;
}

function renderPlan() {
  if (!plan || view._tab !== "plan" || !view.contains(plan.root)) {
    stopPlan();
    view.replaceChildren();
    view._tab = "plan";
    plan = mountPlan(view, {
      getPlan: () => state.plan,
      getDevices: () => state.devices,
      getCameras: () => state.cameras,
      getExpect: liveExpect,
      get loaded() { return state.loaded; },
      floorsHost: $("#maison-bar"), // le segment d'étages dans la barre d'outils : une seule ligne dès la tablette
      onOpenDevice: (id) => openDetail(id),
      onOpenCameras: () => selectTab("cameras"),
      floorId: vueUi.dernierEtage,
      onFloor: (id) => setVueSetting({ dernierEtage: id }),
    });
    plan.root = view.firstElementChild;
  } else plan.update();
  if (sheetId) renderSheet();
}

// ---------------------------------------------------------------------------
// Rendu : caméras (vignettes en flux réduit ; un clic passe une vignette en plein écran,
// en flux principal)
// ---------------------------------------------------------------------------
let players = [];
let camCards = []; // { el, cam, canvas, msg, fs, playable, thumb, player, snap, visible }
let thumbObserver = null;
const camSignature = () => JSON.stringify(state.cameras.map((c) => [c.id, c.name, c.status?.state, c.has_sub_stream, cameraOff(c, state.mode)]));
let camsDirty = false; // la grille est à refaire à la sortie du plein écran
let fullCam = null; // { id, card, player, mode: "api" | "css", pushed }
const MAX_THUMBNAILS = 4; // au plus 4 vignettes lues en même temps (décodeurs, WebSockets, batterie)

function stopPlayers() {
  thumbObserver?.disconnect();
  thumbObserver = null;
  players.forEach((p) => p.stop());
  players = [];
  camCards = [];
}

/** Ajuste les vignettes lues : celles qui sont à l'écran, quatre au plus, et aucune pendant un
 *  plein écran (le flux principal prend la place). */
function reconcileCams() {
  const visible = fullCam ? [] : camCards.filter((c) => c.visible);
  const live = new Set(visible.filter((c) => c.thumb).slice(0, MAX_THUMBNAILS));
  // Les vignettes à l'écran qui ne lisent pas de flux (pas de flux réduit, ou au-delà du plafond)
  // montrent l'image fixe du serveur, rafraîchie toutes les 20 s.
  const still = new Set(visible.filter((c) => !live.has(c)));
  for (const c of camCards) {
    if (live.has(c) && !c.player) {
      c.snap?.stop();
      players = players.filter((p) => p !== c.snap);
      c.snap = null;
      c.player = createPlayer(c.cam.id, "sub", c.canvas, (st) => showCamState(c, st));
      players.push(c.player);
    } else if (!live.has(c) && c.player) {
      c.player.stop();
      players = players.filter((p) => p !== c.player);
      c.player = null;
    }
    if (still.has(c) && !c.snap && !c.player) {
      c.snap = createSnapshot(c.cam.id, c.canvas, (st) => showCamState(c, st));
      players.push(c.snap);
    } else if (!still.has(c) && c.snap) {
      c.snap.stop();
      players = players.filter((p) => p !== c.snap);
      c.snap = null;
    }
    if (!c.player && !c.snap) idleCam(c);
  }
}

/** Le pied d'une vignette (nom, état en un mot, teinte) et son nom pour un lecteur d'écran ; la bordure
 *  orange quand la caméra ne répond plus. */
function paintFoot(el, capState, cam, foot, open) {
  capState.textContent = foot.text;
  capState.dataset.tone = foot.tone;
  el.classList.toggle("warn", foot.tone === "warn");
  const label = `${cam.name}, ${foot.text}`;
  if (open) open.setAttribute("aria-label", `${label} : ouvrir en grand`);
  else el.setAttribute("aria-label", label);
}

function syncFoot(c) {
  paintFoot(c.el, c.state, c.cam, cameraFoot(c.cam, state.mode, { problem: c.problem, still: Boolean(c.snap && !c.player), waiting: c.waiting }), c.open);
}

/** Un état du lecteur : le message du centre (Connexion…, Reconnexion…), le pied, et la ligne d'alerte
 *  quand la vidéo n'est pas prise en charge ici. */
function showCamState(c, st) {
  const t = thumbState(st);
  c.msg.textContent = t.center;
  c.msg.hidden = t.center === "";
  c.problem = t.problem;
  c.waiting = t.center;
  syncFoot(c);
  if (t.unsupported !== c.unsupported) { c.unsupported = t.unsupported; patchAlert(); }
}

/** Aucun lecteur n'est lancé (hors écran, ou en attente d'être vu) : seulement le pied. */
function idleCam(c) {
  c.msg.hidden = !c.thumb;
  c.msg.textContent = c.thumb ? "Connexion…" : "";
  c.waiting = c.msg.textContent;
  syncFoot(c);
}

/** La fiche d'une caméra qui ne répond plus : depuis quand, la cause, ce que fait le Mac. Refaite à chaque état reçu ;
 *  elle se ferme quand la caméra répond de nouveau ou change de mode. */
const camSheet = { id: null };

function openCameraSheet(id) {
  closeSheet();
  camSheet.id = id;
  if (renderCameraSheet()) showSheet("", "");
}

function renderCameraSheet() {
  const cam = state.cameras.find((c) => c.id === camSheet.id);
  if (!cam || cam.status?.state !== "unreachable" || cameraOff(cam, state.mode)) {
    if (!sheetEl.hidden) { closeSheet(); if (cam?.status?.state === "online") toast(`${cam.name} répond de nouveau.`); }
    camSheet.id = null;
    return false;
  }
  const t = cameraTrouble(cam);
  const body = $("#sheet-body");
  const key = JSON.stringify(t);
  if (body.dataset.id === "camera" && body._camKey === key) return true;
  body.dataset.id = "camera";
  body._camKey = key;
  $("#sheet-title").textContent = t.title;
  const group = make("div", "sheet-group");
  const head = make("div", "sheet-head");
  head.append(icon("alert", "ico head-icon"), make("p", "sheet-value warn", "Ne répond plus"));
  group.appendChild(head);
  if (t.since) group.appendChild(make("p", "sheet-sub", t.since[0].toUpperCase() + t.since.slice(1)));
  body.replaceChildren(group, make("p", "sheet-cause", t.cause), make("p", "sheet-note", t.note));
  return true;
}

/** La ligne d'alerte de l'onglet Caméras : une caméra qui ne répond plus (« Voir › » ouvre sa fiche, ou montre la
 *  première s'il y en a plusieurs), sinon, une
 *  fois, « Vidéo non prise en charge · iOS 17 requis ». */
function cameraAlertNow() {
  const down = cameraAlert(state.cameras, state.mode);
  if (down) {
    return {
      ...down,
      onActivate: () => {
        if (down.ids.length === 1) { openCameraSheet(down.ids[0]); return; }
        document.querySelector(".cam.warn")?.scrollIntoView({ block: "center", behavior: reducedMotion() ? "auto" : "smooth" });
      },
    };
  }
  if (state.cameras.length && (!webCodecsSupported() || camCards.some((c) => c.unsupported))) return { count: 0, ids: [], text: VIDEO_UNSUPPORTED, info: true };
  return null;
}

// ---------------------------------------------------------------------------
// Événements de détection (ticket n° 18) : une page de l'onglet Caméras (« ‹ Caméras », grand titre), des
// rangées de 72 pt, « Afficher plus » après 20, et une feuille par événement.
// ---------------------------------------------------------------------------
const PAGE_SIZE = 20;
const detections = { list: [], status: null, loaded: false, error: "", at: 0, shown: PAGE_SIZE, during: null };
const thumbs = createThumbCache();
let camPage = "list"; // « list » : les vignettes ; « events » : la page des événements

/** La liste n'est relue qu'à l'entrée dans l'onglet (au plus une fois par minute) ; ensuite, les
 *  événements `detection` du WebSocket la complètent. */
function maybeRefreshDetections() {
  if (!detections.loaded || Date.now() - detections.at > 60_000) refreshDetections();
}

/** `fresh` d'abord, puis les autres, chaque passage une seule fois. */
const mergeEvents = (fresh, list) => {
  const seen = new Set();
  return [...fresh, ...list].filter((x) => !seen.has(x.id) && seen.add(x.id)).slice(0, 60);
};

/** Un état complet vient d'arriver : la liaison avait été coupée, des passages ont pu manquer. La liste est relue
 *  tout de suite si elle est à l'écran, sinon à la prochaine visite. */
function staleDetections() {
  detections.at = 0;
  if (detections.loaded && tab === "cameras" && camPage === "events") refreshDetections();
}

async function refreshDetections() {
  detections.at = Date.now();
  const during = []; // les passages reçus en direct pendant la lecture sont plus récents qu'elle
  detections.during = during;
  try {
    const r = await loadEvents();
    if (detections.during !== during) return; // une lecture plus récente a pris la place
    if (r === null) { detections.status = null; detections.error = "absent"; }
    else {
      const known = new Map(detections.list.map((x) => [x.id, x]));
      detections.list = mergeEvents(during, r.events ?? []);
      // La capture d'un passage qui a avancé pendant la coupure est périmée.
      for (const x of detections.list) {
        const old = known.get(x.id);
        if (old && (old.in_progress !== x.in_progress || old.end !== x.end)) thumbs.forget(x.id);
      }
      detections.status = r.detection ?? null;
      detections.error = "";
    }
  } catch (error) {
    if (detections.during !== during) return;
    detections.error = reasonOf(error, "Événements indisponibles pour l'instant");
  }
  detections.during = null;
  detections.loaded = true;
  syncHeader();
  if (tab === "cameras" && camPage === "events") renderEvents();
}

/** Le contenu de la rangée de titre selon la page : sur les Événements, « ‹ Caméras » puis le grand titre
 *  (sans pastille de mode) ; sur Caméras, l'icône Événements (sauf serveur sans détection). */
function syncHeader() {
  const sub = tab === "cameras" && camPage === "events";
  $("#topbar").classList.toggle("sub", sub);
  if (sub) $("#topbar").classList.remove("collapsed");
  $("#back-row").hidden = !sub;
  $("#title").textContent = sub ? "Événements" : TITLES[tab];
  $("#events-open").hidden = !(tab === "cameras" && !sub && detections.error !== "absent");
}

function showCamPage(page) {
  camPage = page;
  syncHeader();
  view._tab = null;
  window.scrollTo(0, 0);
  render();
  updateTitleFold();
}
$("#events-open").addEventListener("click", () => showCamPage("events"));
$("#back-link").addEventListener("click", () => showCamPage("list"));

/** « Personne · Garage », puis « Suspect · 14:05 · en cours ». Le niveau (seulement s'il est suspect ou critique) vient
 *  d'abord, avec son icône et son mot. Ni lui ni l'heure ne se coupent : si la place manque, la suite passe à la ligne. */
function eventRow(ev) {
  const li = document.createElement("li");
  const b = make("button", "ev");
  b.type = "button";
  b.dataset.event = ev.id;
  const title = `${faces.eventTitle(ev, faceNames) ?? classesText(ev)} · ${ev.camera_name}`;
  const level = visibleLevel(ev);
  const when = `${whenText(ev.start)}${ev.in_progress ? " · en cours" : ""}`;
  b.setAttribute("aria-label", [faces.eventTitle(ev, faceNames) ?? classesText(ev), ev.camera_name, when, level].filter(Boolean).join(", "));
  // La capture, ou à défaut le pictogramme de la classe, sur un fond sombre.
  const thumb = make("span", "thumb");
  thumb.setAttribute("aria-hidden", "true");
  const pic = make("span", "ico");
  pic.innerHTML = eventIcon(ev.classes);
  const canvas = document.createElement("canvas");
  canvas.width = 160; canvas.height = 90;
  canvas.hidden = true;
  thumb.append(pic, canvas);
  const text = make("span", "ev-text");
  const meta = make("span", "ev-meta");
  if (level) {
    const mark = make("span", `ev-level niv-${ev.niveau}`);
    mark.append(icon(ev.niveau === 1 ? "alert" : "errorX"), level[0].toUpperCase() + level.slice(1), make("span", "ev-sep", "·"));
    meta.append(mark);
  }
  meta.appendChild(make("span", "ev-when", `${shortWhen(ev.start)}${ev.in_progress ? " ·" : ""}`));
  if (ev.in_progress) meta.appendChild(make("span", "ev-now", "en cours"));
  text.append(make("strong", "", title), meta);
  b.append(thumb, text, icon("chevron", "ico chev"));
  b.addEventListener("click", () => openEvent(ev));
  li.appendChild(b);
  thumbs.draw(ev.id, canvas).then((ok) => { if (ok) canvas.hidden = false; });
  return li;
}

const renderEvents = () => keepPlace(view, drawEvents);
function drawEvents() {
  view._tab = "events";
  stopPlayers();
  view.replaceChildren();
  maybeRefreshDetections();
  // Les noms des visages reconnus viennent de /api/faces/groups : lus une fois, puis tenus à jour par `faces_changed`.
  if (!facesUi.loaded && detections.list.some((x) => x.faces?.length)) loadFaces();
  if (detections.error && detections.error !== "absent") view.appendChild(make("p", "group-note error", detections.error));
  if (detections.status?.paused) view.appendChild(make("p", "group-note", "Détection suspendue : le serveur est surchargé."));
  if (!detections.list.length) {
    if (!detections.loaded) { view.appendChild(make("p", "empty", "Chargement…")); return; }
    const empty = make("div", "empty-state");
    empty.append(make("strong", "", "Aucun événement"), make("p", "", "Ces 7 derniers jours."));
    view.appendChild(empty);
    return;
  }
  thumbs.newRender();
  const ul = make("ul", "list ev-list");
  for (const ev of detections.list.slice(0, detections.shown)) ul.appendChild(eventRow(ev));
  if (detections.list.length > detections.shown) {
    const more = make("li");
    const b = make("button", "ev-more", "Afficher plus");
    b.type = "button";
    b.addEventListener("click", () => { detections.shown += PAGE_SIZE; renderEvents(); });
    more.appendChild(b);
    ul.appendChild(more);
  }
  view.appendChild(ul);
}

let releaseClip = null;

function openEvent(ev) {
  closeSheet();
  $("#sheet-title").textContent = `${faces.eventTitle(ev, faceNames) ?? classesText(ev)} · ${ev.camera_name}`;
  const body = $("#sheet-body");
  body.replaceChildren();
  const when = document.createElement("p");
  when.className = "ev-note";
  when.textContent = `${whenText(ev.start)} · score ${Math.round((ev.score ?? 0) * 100)} %`
    + (ev.in_progress ? " · en cours : le clip sera prêt à la fin du passage" : "")
    + (ev.has_clip ? ` · clip ${Math.round(ev.clip_s ?? 0)} s` : "");
  const shot = document.createElement("canvas");
  shot.className = "ev-shot";
  body.append(when, shot);
  if (ev.description) {
    const desc = document.createElement("p");
    desc.className = `ev-description${niveauLabel(ev.niveau) ? ` niv-${ev.niveau}` : ""}`;
    const niveau = niveauLabel(ev.niveau);
    desc.textContent = niveau && ev.niveau > 0 ? `${descriptionText(ev)} (menace : ${niveau})` : descriptionText(ev);
    body.append(desc);
  }
  thumbs.draw(ev.id, shot).then((ok) => { if (!ok) shot.hidden = true; });
  // Les visages : « Ce n'est pas Anna », « C'est… ». Les noms viennent de /api/faces/groups.
  const faceHost = make("div", "group ev-faces");
  faceHost.id = "ev-faces";
  faceHost.hidden = true;
  body.appendChild(faceHost);
  eventSheet = { id: ev.id, event: ev, menu: null };
  renderEventFaces();
  if (ev.faces?.length && !facesUi.loaded) loadFaces();
  if (ev.has_clip) {
    const video = document.createElement("video");
    video.className = "ev-clip";
    video.controls = true;
    video.playsInline = true;
    video.muted = true;
    video.hidden = true;
    const load = document.createElement("button");
    load.type = "button";
    load.className = "btn";
    load.textContent = "Lire le clip";
    load.addEventListener("click", async () => {
      load.disabled = true;
      load.textContent = "Chargement du clip…";
      try {
        releaseClip?.();
        releaseClip = await playClip(ev.id, video);
        shot.hidden = true;
        video.hidden = false;
        load.remove();
        video.play().catch(() => {});
      } catch (error) {
        load.disabled = false;
        load.textContent = error?.detail ? `Clip indisponible : ${error.detail}` : "Clip indisponible, réessayer";
      }
    });
    body.append(video, load);
  }
  const del = document.createElement("button");
  del.type = "button";
  del.className = "btn danger-btn";
  del.textContent = "Supprimer l'événement";
  del.addEventListener("click", async () => {
    const text = `${classesText(ev)} · ${ev.camera_name}, ${whenText(ev.start)}. La capture et le clip sont effacés.`;
    if (!await askConfirm({ title: "Supprimer l'événement ?", text, action: "Supprimer l'événement" })) return;
    try {
      await deleteEvent(ev.id);
      detections.list = detections.list.filter((x) => x.id !== ev.id);
      thumbs.forget(ev.id);
      closeSheet();
      if (tab === "cameras" && camPage === "events") renderEvents();
    } catch (error) {
      del.textContent = error?.detail ? `Suppression impossible : ${reasonOf(error)}` : "Suppression impossible";
    }
  });
  if (state.admin) body.appendChild(del);
  showSheet();
}

// ---------------------------------------------------------------------------
// Caméras : une vignette 16:9 pleine largeur par caméra, le nom et l'état (En direct, Surveillance, Arrêtée,
// Ne répond plus) au pied ; un toucher l'ouvre en grand.
// ---------------------------------------------------------------------------
function renderCameras() {
  view._tab = "cameras";
  stopPlayers();
  view.replaceChildren();
  maybeRefreshDetections();
  if (!state.cameras.length) {
    const empty = make("div", "empty-state");
    empty.append(make("strong", "", "Aucune caméra"), make("p", "", "Ajoutez-en sur le Mac."));
    view.appendChild(empty);
    patchAlert();
    return;
  }
  const grid = make("div", "cams");
  const canPlay = webCodecsSupported();
  for (const cam of state.cameras) {
    const el = make("div", "cam");
    el.dataset.camera = cam.id;
    const canvas = document.createElement("canvas");
    const msg = make("div", "msg");
    msg.hidden = true;
    const cap = make("div", "cap");
    cap.setAttribute("aria-hidden", "true");
    const capState = make("span", "cap-state");
    cap.append(make("strong", "", cam.name), capState);
    el.append(canvas, msg, cap);
    grid.appendChild(el);
    // Seule une caméra qui répond, dans un mode où elle est en service, et que ce navigateur sait lire, s'ouvre.
    const playable = !cameraOff(cam, state.mode) && cam.status?.state === "online" && canPlay;
    if (!playable) {
      const foot = cameraFoot(cam, state.mode);
      if (foot.tone === "warn") {
        // Une caméra muette se touche aussi : sa fiche dit pourquoi et depuis quand.
        const why = make("button", "cam-open");
        why.type = "button";
        why.dataset.trouble = cam.id;
        why.setAttribute("aria-label", `${cam.name}, ${foot.text} : voir pourquoi`);
        el.appendChild(why);
      } else el.setAttribute("role", "group");
      paintFoot(el, capState, cam, foot, null);
      if (foot.tone === "warn") el.removeAttribute("aria-label");
      continue;
    }
    el.classList.add("ok");
    const open = make("button", "cam-open");
    open.type = "button";
    // « ‹ Caméras » : visible seulement en grand (retour aux vignettes).
    const fs = make("button", "cam-fs");
    fs.type = "button";
    fs.setAttribute("aria-label", "Retour aux caméras");
    fs.append(icon("chevronBack"), "Caméras");
    el.append(open, fs);
    const thumb = Boolean(cam.has_sub_stream);
    const c = { el, cam, canvas, msg, state: capState, open, fs, playable: true, thumb, problem: false, waiting: "", unsupported: false, player: null, snap: null, visible: false };
    camCards.push(c);
    idleCam(c);
  }
  view.appendChild(grid);
  patchAlert();
  if (!camCards.length || !api.hasToken()) return;

  // Seules les vignettes à l'écran sont lues.
  thumbObserver = new IntersectionObserver((entries) => {
    for (const entry of entries) {
      const c = camCards.find((x) => x.el === entry.target);
      if (c) c.visible = entry.isIntersecting;
    }
    reconcileCams();
  }, { rootMargin: "100px" });
  camCards.forEach((c) => thumbObserver.observe(c.el));
}

// ---- Plein écran -----------------------------------------------------------
// L'API Fullscreen sur la vignette (le conteneur, pour que les icônes en surimpression
// restent visibles). Sur iPhone, Safari ne l'offre pas pour un élément qui n'est pas une vidéo :
// repli en plein écran CSS (l'élément devient fixe et couvre tout l'écran). Le bouton retour du
// navigateur et Échap quittent dans les deux cas.
const fsSupported = () => Boolean(document.fullscreenEnabled || document.webkitFullscreenEnabled);
const fsElement = () => document.fullscreenElement || document.webkitFullscreenElement || null;

function requestFs(el) {
  const fn = el.requestFullscreen || el.webkitRequestFullscreen;
  if (!fn) return Promise.reject(new Error("plein écran indisponible"));
  try { return Promise.resolve(fn.call(el)); } catch (error) { return Promise.reject(error); }
}

function leaveFs() {
  const fn = document.exitFullscreen || document.webkitExitFullscreen;
  try { Promise.resolve(fn?.call(document)).catch(() => {}); } catch { /* déjà sorti */ }
}

/** Plein écran CSS : tout ce qui est derrière devient inerte (ni focus, ni lecteur d'écran). */
function setBackgroundInert(card, on) {
  for (let node = card; node && node.id !== "app"; node = node.parentElement) {
    for (const sibling of node.parentElement?.children ?? []) if (sibling !== node) sibling.inert = on;
  }
  for (const sibling of document.body.children) if (sibling.id !== "app" && !sibling.contains(card)) sibling.inert = on;
}

function useCssFullscreen(full) {
  full.mode = "css";
  setBackgroundInert(full.card.el, true);
  full.card.el.classList.add("cssfull");
  document.documentElement.classList.add("noscroll");
}

function enterFull(id) {
  if (fullCam) return;
  const card = camCards.find((c) => c.cam.id === id && c.playable);
  if (!card) return;
  // La demande part tout de suite : le navigateur ne l'accepte que dans le geste de l'utilisateur.
  const pending = fsSupported() ? requestFs(card.el) : null;
  const full = { id, card, player: null, mode: pending ? "api" : "css", pushed: false };
  fullCam = full;
  reconcileCams(); // les vignettes s'arrêtent, le flux principal prend la place
  card.el.classList.add("full");
  card.msg.hidden = false;
  card.msg.textContent = "Connexion…";
  card.waiting = "Connexion…";
  syncFoot(card);
  full.player = createPlayer(card.cam.id, "main", card.canvas, (s) => showCamState(card, s));
  if (pending) pending.catch(() => { if (fullCam === full) useCssFullscreen(full); });
  else useCssFullscreen(full);
  try { history.pushState({ fullCamera: id }, ""); full.pushed = true; } catch { /* sans historique : Échap et le bouton restent */ }
  card.fs.focus({ preventScroll: true });
}

function exitFull() {
  const full = fullCam;
  if (!full) return;
  fullCam = null;
  full.player?.stop();
  if (fsElement()) leaveFs();
  const { card } = full;
  card.el.classList.remove("full", "cssfull");
  setBackgroundInert(card.el, false);
  document.documentElement.classList.remove("noscroll");
  // Retour au flux réduit (ou au pied seul pour une caméra sans flux réduit).
  idleCam(card);
  if (full.pushed && history.state?.fullCamera !== undefined) history.back();
  if (camsDirty && tab === "cameras") {
    camsDirty = false;
    renderCameras();
    view._camSignature = camSignature();
  } else if (document.contains(card.el)) { reconcileCams(); card.open.focus({ preventScroll: true }); }
}

function onFullscreenChange() {
  // Sortie par Échap ou par le geste du système : on revient au flux réduit.
  if (fullCam?.mode === "api" && !fsElement()) exitFull();
}
document.addEventListener("fullscreenchange", onFullscreenChange);
document.addEventListener("webkitfullscreenchange", onFullscreenChange);
window.addEventListener("popstate", () => {
  if (!fullCam) return;
  fullCam.pushed = false; // l'entrée d'historique est déjà retirée
  exitFull();
});

// ---------------------------------------------------------------------------
// Feuille générique : une carte posée en bas, à la hauteur de son contenu (plafonnée : au-delà, le
// contenu défile dans la feuille). Poignée, titre, « OK » (jamais « Fermer » : c'est l'ordre d'un volet). Elle se
// ferme par « OK », par le voile, par Échap, ou en la tirant vers le bas par la poignée ou la barre de titre. Le fond devient
// inerte et le focus reste dans la feuille, puis revient à ce qui l'a ouverte. Contenus : la fiche d'un
// appareil (LOT 3), un événement de caméra, le mode, Réglages et ses pages.
// ---------------------------------------------------------------------------
let sheetId = null;
let sheetOpener = null;
let sheetKind = ""; // « fiche », « menu » ou rien : décide de la place de la feuille sur grand écran (placeSheet)
const sheetEl = $("#sheet");

/** Les seuils de largeur de l'app web, en px : les mêmes, écrits en dur, que les `@media` de fin d'app.css. Téléphone
 *  sous 768 ; tablette de 768 à 1199 (menu Affichage ancré) ; bureau à partir de 1200 (fiche en panneau latéral). */
const BREAKPOINTS = { tablet: 768, wide: 1200 };
const tabletScreen = window.matchMedia?.(`(min-width: ${BREAKPOINTS.tablet}px)`) ?? null;
const wideScreen = window.matchMedia?.(`(min-width: ${BREAKPOINTS.wide}px)`) ?? null;

/** Affiche la feuille. `size` : « tall » pour les pages de Réglages (presque tout l'écran), sinon à la
 *  hauteur du contenu. */
function showSheet(size = "", kind = "") {
  if (sheetEl.hidden) sheetOpener = document.activeElement;
  sheetKind = kind;
  sheetEl.classList.toggle("fiche", kind === "fiche"); // la fiche d'un appareil : barre de titre aux cotes de Mob-Fiche-*
  sheetEl.classList.toggle("settings", settingsUi.open); // la poignée de Réglages est d'un point plus courte (maquettes)
  sheetEl.classList.remove("settling");
  sheetEl.style.removeProperty("transform");
  $("#sheet-back").hidden = !settingsUi.open || settingsUi.page === "root";
  $("#sheet-body").scrollTop = 0;
  sheetEl.hidden = false;
  placeSheet();
  sheetEl.setAttribute("tabindex", "-1");
  $("#sheet-close").focus();
}

/** La place de la feuille selon la largeur. Partout : posée en bas, modale (voile, fond inerte, focus gardé). Dès la
 *  tablette, le menu Affichage est ancré sous son bouton (340 px, voile transparent). Sur bureau, la fiche d'un appareil
 *  est un panneau latéral de 360 px, NON modal : pas de voile, le reste de l'app reste utilisable et se resserre à côté
 *  (le Plan se redimensionne). Refaite quand la largeur franchit un seuil. */
function placeSheet() {
  if (sheetEl.hidden) return;
  const panel = sheetKind === "fiche" && wideScreen?.matches === true;
  const button = $("#affichage-open").getBoundingClientRect();
  const anchored = sheetKind === "menu" && tabletScreen?.matches === true && button.width > 0;
  sheetEl.classList.toggle("panel", panel);
  sheetEl.classList.toggle("anchored", anchored);
  sheetEl.setAttribute("aria-modal", panel ? "false" : "true");
  document.body.classList.toggle("panel-open", panel);
  $("#sheet-backdrop").hidden = panel;
  $("#sheet-backdrop").classList.toggle("clear", anchored);
  $("#app").inert = !panel;
  if (anchored) {
    sheetEl.style.setProperty("--anchor-top", `${Math.round(button.bottom + 6)}px`);
    sheetEl.style.setProperty("--anchor-right", `${Math.max(8, Math.round(window.innerWidth - button.right))}px`);
  }
}
tabletScreen?.addEventListener?.("change", placeSheet);
wideScreen?.addEventListener?.("change", placeSheet);
window.addEventListener("resize", () => { if (sheetEl.classList.contains("anchored")) placeSheet(); });

function closeSheet() {
  releaseClip?.();
  releaseClip = null;
  const wasOpen = !sheetEl.hidden;
  sheetEl.hidden = true;
  sheetKind = "";
  sheetEl.classList.remove("panel", "anchored");
  sheetEl.setAttribute("aria-modal", "true");
  document.body.classList.remove("panel-open");
  $("#sheet-backdrop").hidden = true;
  $("#sheet-backdrop").classList.remove("clear");
  $("#app").inert = false;
  delete $("#sheet-body").dataset.id;
  checks.delete(sheetId);
  sheetId = null;
  pushUi.open = false;
  modeUi.open = false;
  connUi.open = false;
  facesUi.open = false;
  facesUi.menu = null;
  facesUi.adding = false;
  facesUi.form = null;
  questionUi.open = false;
  eventSheet = null;
  camSheet.id = null;
  extUi.open = false;
  energyUi.open = false;
  affUi.open = false;
  widgetsUi.open = false;
  extUi.page = null;
  settingsUi.open = false;
  settingsUi.page = "root";
  settingsUi.rows = null;
  patchRequests(); // la carte d'une demande revient dans la page
  if (wasOpen) {
    const target = sheetOpener;
    sheetOpener = null;
    if (target && document.contains(target) && !target.closest("[hidden]")) target.focus();
  }
}

/** Tirer la feuille vers le bas : elle suit le doigt ; lâchée assez bas ou assez vite, elle se ferme,
 *  sinon elle remonte. Seuls la poignée et la barre de titre tirent (le contenu garde son défilement). */
function enableSheetDrag() {
  let drag = null;
  const settle = () => { sheetEl.classList.add("settling"); sheetEl.style.removeProperty("transform"); };
  for (const handle of [$("#sheet-grab"), $("#sheet-bar")]) {
    handle.addEventListener("pointerdown", (e) => {
      if (e.button > 0 || e.target.closest("button")) return;
      if (sheetEl.classList.contains("panel") || sheetEl.classList.contains("anchored")) return; // panneau et menu ancré ne se tirent pas
      drag = { id: e.pointerId, y: e.clientY, at: e.timeStamp, dy: 0 };
      handle.setPointerCapture?.(e.pointerId);
      sheetEl.classList.remove("settling");
    });
    handle.addEventListener("pointermove", (e) => {
      if (!drag || e.pointerId !== drag.id) return;
      drag.dy = Math.max(0, e.clientY - drag.y);
      sheetEl.style.transform = `translateY(${drag.dy}px)`;
    });
    const end = (cancelled) => (e) => {
      if (!drag || e.pointerId !== drag.id) return;
      const { dy, at } = drag;
      drag = null;
      const speed = dy / Math.max(1, e.timeStamp - at); // px par ms
      if (!cancelled && (dy > Math.min(140, sheetEl.offsetHeight / 3) || (dy > 24 && speed > 0.6))) closeSheet();
      else settle();
    };
    handle.addEventListener("pointerup", end(false));
    handle.addEventListener("pointercancel", end(true));
  }
}
enableSheetDrag();

function openDetail(id) {
  if (!state.devices.has(id)) return;
  sheetId = id;
  techOpen = false;
  renderSheet(true);
  showSheet("", "fiche");
}

let techOpen = false; // « Informations techniques » dépliées dans la fiche ouverte

const chevronEnd = (name) => icon(name, "ico card-chev");

/** La courbe 24 h d'un thermomètre (361 × 140) : le dessin seul, à la largeur réelle de la feuille (marqueur rond de 8, sans mise à l'échelle). */
function sparkElement(spark, label, series) {
  const NS = "http://www.w3.org/2000/svg";
  const at = (tag, attrs, text) => {
    const n = document.createElementNS(NS, tag);
    for (const [k, v] of Object.entries(attrs)) n.setAttribute(k, v);
    if (text !== undefined) n.textContent = text;
    return n;
  };
  const svg = at("svg", { class: `spark s${series}`, viewBox: `0 0 ${spark.w} ${spark.h}`, role: "img", "aria-label": label });
  for (const y of [spark.top, spark.bottom]) svg.appendChild(at("line", { class: "spark-grid", x1: 0, y1: y, x2: spark.w, y2: y }));
  svg.append(
    at("path", { class: "spark-line", d: spark.d }),
    at("circle", { class: "spark-dot", cx: spark.last.x, cy: spark.last.y, r: 4 }),
    at("text", { class: "spark-text", x: spark.margin, y: spark.top - 7 }, `max ${temperatureText(spark.hi)}`),
    at("text", { class: "spark-text", x: spark.margin, y: spark.bottom + 16 }, `min ${temperatureText(spark.lo)}`),
    at("text", { class: "spark-text", x: spark.margin, y: spark.h - 5 }, "il y a 24 h"),
    at("text", { class: "spark-text", x: spark.w - spark.margin, y: spark.h - 5, "text-anchor": "end" }, "maintenant"),
  );
  return svg;
}

/** La place de la courbe : réservée tout de suite (la feuille ne saute pas), dessinée dès que l'historique arrive. */
function sparkSlot(dev) {
  const slot = make("div", "spark-slot");
  const id = dev.id;
  const draw = (points) => {
    const end = Math.floor(Date.now() / 1000);
    const width = Math.round(slot.clientWidth) || 393; // la largeur réelle : le marqueur reste un rond de 8, rien ne se met à l'échelle
    const spark = sparkline(points, end - 86400, end, { w: width });
    if (!spark) { slot.appendChild(make("p", "spark-empty", "Pas encore d'historique.")); return; }
    const label = `Courbe de la température sur 24 heures, de ${temperatureText(spark.lo).replace(/ /g, " ")} à ${temperatureText(spark.hi).replace(/ /g, " ")}, ${temperatureText(spark.now).replace(/ /g, " ")} à présent`;
    const rank = tempSensors().findIndex((s) => s.id === id); // la couleur que ce capteur a sur la page Températures (temps.js)
    slot.appendChild(sparkElement(spark, label, (Math.max(0, rank) % 8) + 1));
  };
  loadHistory(id).then((points) => { if (slot.isConnected && sheetId === id) draw(points); })
    .catch(() => { if (slot.isConnected) slot.appendChild(make("p", "spark-empty", "Historique indisponible.")); });
  return slot;
}

// Les vérifications demandées depuis une fiche (`nextCheck` de tiles.js) : la cause reste à l'écran pendant l'essai,
// puis la fiche dit ce qu'il a donné. Oubliées quand la fiche se ferme.
const checks = new Map();
/** Au-delà, on ne laisse plus « Vérification… » sans fin : le Mac, lui, continue d'essayer. */
const CHECK_LIMIT_MS = 30_000;

function noteCheck(id, status) {
  if (checks.has(id)) checks.set(id, nextCheck(checks.get(id), status));
}

/** « Vérifier maintenant » : demande au serveur de rejoindre l'appareil tout de suite. */
async function recheck(dev) {
  const mine = { phase: "asked", at: Date.now() };
  checks.set(dev.id, mine);
  renderSheet(false);
  setTimeout(() => {
    const c = checks.get(dev.id);
    if (!checkRunning(c) || c.at !== mine.at) return;
    checks.set(dev.id, { phase: "slow", at: Date.now() });
    if (sheetId === dev.id) renderSheet(false);
  }, CHECK_LIMIT_MS);
  try {
    await api.request("POST", `/api/devices/${dev.id}/retry`);
    if (checks.get(dev.id) === mine) checks.set(dev.id, { ...mine, phase: "trying" }); // le prochain état annoncé est le résultat
  } catch (error) {
    if (checks.get(dev.id) === mine) checks.delete(dev.id); // jamais une vérification plus récente
    if (error.code !== "unauthorized") toast(reasonOf(error, "Vérification non lancée."), { error: true });
    if (sheetId === dev.id) renderSheet(false);
  }
}

/** La fiche d'un appareil, en feuille à la hauteur de son contenu (maquettes Mob-Fiche-*). Elle n'est refaite
 *  que si ce qu'elle dit a changé ; `rebuild` force. */
function renderSheet(rebuild) {
  const dev = state.devices.get(sheetId);
  if (!dev) { closeSheet(); return; }
  const via = dev.info.bridge && state.devices.get(dev.info.bridge.node_id);
  const m = sheetModel(dev, { room: groupTitle(dev.id), expect: liveExpect(dev.id), bridge: via?.info.name ?? null, whole: wholeOutage(state.devices), check: checks.get(dev.id) ?? null });
  const lost = Boolean(state.lostAt);
  const body = $("#sheet-body");
  $("#sheet-title").textContent = dev.info.name;
  const sig = JSON.stringify([m, lost, techOpen]);
  if (!rebuild && body.dataset.id === dev.id && body._sig === sig) return;
  const focus = body.contains(document.activeElement) ? document.activeElement.dataset.focus : null;
  body.dataset.id = dev.id;
  body._sig = sig;
  const frag = document.createDocumentFragment();

  // Groupe 1 : la grande valeur (34/700), avec à droite l'interrupteur (lampe) ou « Pile faible » (capteur), puis la ligne 2.
  const group = make("div", "sheet-group");
  const head = make("div", `sheet-head${m.switch ? " with-switch" : ""}`);
  if (m.head.icon) head.appendChild(icon(m.head.icon, "ico head-icon"));
  head.appendChild(make("p", `sheet-value${m.head.warn ? " warn" : ""}${m.head.lit ? " lit" : ""}`, m.head.text));
  if (m.switch) {
    const sw = make("label", "sw sw-fiche");
    sw.append(...switchControl({ on: m.switch.on, tone: m.switch.tone, label: m.switch.label, disabled: lost, key: "switch", onWant: (want) => setPower(dev, want) }));
    head.appendChild(sw);
  }
  if (m.pill) {
    const pill = make("span", "sheet-pill");
    pill.append(icon("rowBattery"), document.createTextNode(m.pill.text));
    head.appendChild(pill);
  }
  group.appendChild(head);
  if (m.sub) group.appendChild(make("p", "sheet-sub", m.sub));
  frag.appendChild(group);

  // Un appareil qui ne répond plus : la cause probable, puis l'action (bouton principal collé aux bords).
  if (m.cause) frag.appendChild(make("p", "sheet-cause", m.cause));
  if (m.verdict) {
    const verdict = make("p", "sheet-verdict", m.verdict);
    verdict.setAttribute("role", "status");
    frag.appendChild(verdict);
  }
  if (m.button) {
    const b = make("button", "primary sheet-primary", m.button.label);
    b.type = "button";
    b.disabled = lost;
    if (m.button.busy) b.setAttribute("aria-disabled", "true"); // pas `disabled` : le focus resterait perdu après l'essai
    b.dataset.focus = "recheck";
    b.addEventListener("click", () => { if (!m.button.busy) recheck(dev); });
    frag.appendChild(b);
    if (lost) frag.appendChild(make("p", "why", "Modifiable quand la maison répond."));
  }

  if (m.buttons) {
    const row = make("div", "sheet-actions");
    row.setAttribute("role", "group");
    row.setAttribute("aria-label", `Commandes de ${dev.info.name}`);
    for (const a of m.buttons) {
      const b = make("button", "sheet-btn");
      b.type = "button";
      b.disabled = lost;
      b.dataset.focus = a.action;
      b.append(icon(a.icon), document.createTextNode(a.label));
      b.addEventListener("click", () => actOn(dev, a.action));
      row.appendChild(b);
    }
    frag.appendChild(row);
    if (m.note) frag.appendChild(make("p", "sheet-note", m.note));
  }

  if (m.card) {
    // Toute la rangée est le `label` de l'interrupteur.
    const row = make("label", "sheet-row top sw-row");
    row.appendChild(make("span", "", m.card.label));
    row.append(...switchControl({ on: m.card.on, tone: m.card.tone, label: m.card.ariaLabel, disabled: lost, key: "switch", onWant: (want) => setPower(dev, want) }));
    frag.appendChild(row);
  }

  if (m.chart) frag.appendChild(sparkSlot(dev));

  // Les rangées de fin : « Voir toutes les températures » (thermomètre), la bande d'aplat de 8, puis « Informations techniques ».
  if (m.link) {
    const link = make("a", "sheet-row top");
    link.href = "#temperatures";
    link.dataset.focus = "temps";
    link.append(make("span", "", "Voir toutes les températures"), chevronEnd("chevRight"));
    link.addEventListener("click", (e) => { e.preventDefault(); closeSheet(); selectTab("temps"); });
    frag.appendChild(link);
  }
  const band = make("div", "sheet-band");
  band.setAttribute("aria-hidden", "true");
  frag.appendChild(band);
  const tech = make("button", "sheet-row");
  tech.type = "button";
  tech.dataset.focus = "tech";
  tech.setAttribute("aria-expanded", String(techOpen));
  tech.append(make("span", "", "Informations techniques"), chevronEnd(techOpen ? "chevUp" : "chevDown"));
  tech.addEventListener("click", () => { techOpen = !techOpen; renderSheet(true); });
  frag.appendChild(tech);
  if (techOpen) {
    const dl = make("dl", "tech");
    for (const [k, v] of m.tech) dl.append(make("dt", "", k), make("dd", "", v));
    frag.appendChild(dl);
  }
  if (m.bridge) frag.appendChild(make("p", "sheet-note", `Exposé par ${m.bridge}.`));
  body.replaceChildren(frag);
  if (focus) [...body.querySelectorAll("[data-focus]")].find((n) => n.dataset.focus === focus)?.focus({ preventScroll: true });
}

function groupTitle(id) {
  return groups(state.devices, state.plan).groups.find((g) => g.ids.includes(id))?.title ?? null;
}

// ---------------------------------------------------------------------------
// Réglages : une feuille en liste groupée derrière « ⋯ » (Maison), deux groupes sans titre, puis des
// pages qui s'empilent DANS la même feuille (« ‹ Retour »). Chaque page a son identifiant
// (`#sheet-body[data-id]`) et son drapeau `xUi.open` : une réponse qui arrive après qu'on a quitté la
// page ne repeint jamais la page d'à côté.
// ---------------------------------------------------------------------------
const settingsUi = { open: false, page: "root", rows: null };
const PAGE_TITLES = { notifications: "Notifications", rules: "Automatismes", widgets: "Raccourcis et widget", extensions: "Extensions", faces: "Visages", account: "Compte" };

/** Une rangée de liste groupée (44 pt) : le texte, la valeur à droite, le chevron. Un `<button>` : elle
 *  ouvre une page ou agit. */
function listRow({ id, label, value = "", onClick, danger = false, chevron = true }) {
  const row = make("button", `row${danger ? " danger" : ""}`);
  row.type = "button";
  if (id) row.id = id;
  row.append(make("span", "row-text", label));
  if (!danger) row.appendChild(make("span", "row-value", value));
  if (chevron) row.appendChild(icon("chevron", "ico chev"));
  row.addEventListener("click", onClick);
  return row;
}

/** Une rangée « libellé + interrupteur » (51 × 31) : le vrai champ est transparent, dessus. */
function switchRow(label, checked, onChange, { disabled = false } = {}) {
  const row = make("label", "row");
  const input = make("input");
  input.type = "checkbox";
  input.setAttribute("role", "switch");
  input.checked = checked;
  input.disabled = disabled;
  input.addEventListener("change", () => onChange(input.checked, input));
  const sw = make("span", "toggle");
  sw.append(input, make("span", "track"));
  row.append(make("span", "row-text", label), sw);
  return row;
}

/** Une rangée « case + libellé » (24 pt). */
function checkRow(label, checked, onChange, { disabled = false } = {}) {
  const row = make("label", "row check");
  const input = make("input");
  input.type = "checkbox";
  input.checked = checked;
  input.disabled = disabled;
  input.addEventListener("change", () => onChange(input.checked, input));
  const box = make("span", "cb");
  box.append(input, make("span", "box"));
  row.append(box, make("span", "row-text", label));
  return row;
}

function openSettings() {
  closeSheet();
  settingsUi.open = true;
  settingsUi.page = "root";
  renderSettings();
  showSheet();
  patchRequests();
  loadSettingsValues();
}

/** Les valeurs des rangées (Activées, Installés, 1 active, 2 connexions…) viennent de quatre routes ;
 *  elles arrivent en tâche de fond et se posent sur place, sans refaire la liste. */
function loadSettingsValues() {
  loadPushState();
  loadConnections();
  loadExtensions();
  refreshTokens();
  loadFaces();
}

function renderSettings() {
  const page = settingsUi.page;
  $("#sheet-back").hidden = page === "root";
  $("#sheet-title").textContent = PAGE_TITLES[page] ?? "Réglages";
  $("#sheet-body").scrollTop = 0;
  if (page === "notifications") renderPush();
  else if (page === "widgets") renderWidgets();
  else if (page === "extensions") renderExtensions();
  else if (page === "account") renderAccount();
  else if (page === "faces") renderFaces();
  else if (page === "rules") renderRules();
  else renderSettingsRoot();
}

function goPage(page) {
  const from = settingsUi.page;
  settingsUi.page = page;
  pushUi.open = page === "notifications";
  widgetsUi.open = page === "widgets";
  extUi.open = page === "extensions";
  connUi.open = page === "account";
  facesUi.open = page === "faces";
  facesUi.menu = null;
  extUi.page = null;
  extUi.error = "";
  widgetsUi.message = "";
  widgetsUi.error = "";
  renderSettings();
  if (page === "root") ($(`#row-${from}`) ?? $("#sheet-close")).focus();
  else $("#sheet-back").focus();
  if (page === "notifications") { pushUi.message = ""; pushUi.error = ""; loadPushState(); }
  else if (page === "widgets") refreshTokens();
  else if (page === "extensions") loadExtensions();
  else if (page === "account") { loadConnections(); loadFaces(); }
  else if (page === "faces") loadFaces();
}

/** « ‹ Retour » : d'une page d'extension vers la liste, sinon vers Réglages. */
function backPage() {
  if (settingsUi.page === "extensions" && extUi.page) {
    extUi.page = null;
    extUi.error = "";
    renderExtensions();
    $("#sheet-back").focus();
    return;
  }
  goPage("root");
}

function renderSettingsRoot() {
  const body = $("#sheet-body");
  body.dataset.id = "settings";
  const rows = {};
  settingsUi.rows = rows;
  const first = make("div", "list");
  const add = (list, key, label, onClick) => { rows[key] = listRow({ id: `row-${key}`, label, onClick }); list.appendChild(rows[key]); };
  add(first, "notifications", "Notifications", () => goPage("notifications"));
  add(first, "rules", "Automatismes", () => goPage("rules"));
  add(first, "phone", "Mon téléphone", () => { closeSheet(); loadPhones().then(() => openPhonePick(false)); });
  add(first, "widgets", "Raccourcis et widget", () => goPage("widgets"));
  add(first, "extensions", "Extensions", () => goPage("extensions"));
  add(first, "faces", "Visages", () => goPage("faces"));
  const second = make("div", "list");
  add(second, "account", "Compte", () => goPage("account"));
  second.appendChild(listRow({ id: "row-logout", label: "Se déconnecter", danger: true, chevron: false, onClick: confirmLogout }));
  const stack = make("div", "stack");
  const foot = make("p", "sheet-foot", "Agents IA et journal : dans Ostal Server, sur le Mac. Plan : à dessiner dans l'app de bureau.");
  foot.appendChild(make("span", "server-version"));
  const member = make("p", "sheet-foot", "Vous êtes membre de la maison : les réglages communs sont réservés aux administrateurs.");
  member.id = "member-note";
  member.hidden = true;
  stack.append(first, second, member, foot);
  body.replaceChildren(stack);
  refreshSettingsRoot();
}

function refreshSettingsRoot() {
  const rows = settingsUi.rows;
  if (!settingsUi.open || settingsUi.page !== "root" || !rows) return;
  const set = (key, value) => { rows[key].querySelector(".row-value").textContent = value; };
  const version = $("#sheet-body .server-version");
  if (version) {
    version.textContent = state.serverVersion ? `Ostal Server, version ${state.serverVersion}` : "";
    version.hidden = !state.serverVersion;
  }
  set("notifications", push.notificationsValue(pushUi.status, Boolean(pushUi.mine)));
  rows.rules.hidden = state.rules === null; // démarrage à froid : rien à dire encore
  set("rules", rulesValue(state.rules));
  rows.phone.hidden = !state.phones?.linked; // sans box reliée, il n'y a rien à choisir
  set("phone", presence.phoneValue(state.phones));
  set("widgets", widgetsValue(state.tokens));
  set("extensions", ext.activeValue(extUi.list));
  $("#member-note").hidden = state.admin;
  rows.faces.hidden = !state.admin || (facesUi.loaded && !facesUi.status); // les membres gèrent leur visage dans Compte ; un serveur sans visages : rien à montrer
  set("faces", faces.statusValue(facesUi.status));
  rows.account.querySelector(".row-text").textContent = api.account() || "Compte";
  set("account", countValue(connUi.list));
}

// ---- Automatismes, en lecture seule (rules.js) --------------------------------------------------------
/** Ce que fait chaque automatisme, sa dernière exécution connue et ce qui l'empêche de tourner en ce moment. Rien ne se
 *  modifie ici : le serveur ne sait que remplacer toute la liste d'un coup, une pause depuis un téléphone pourrait donc
 *  effacer une modification faite en même temps sur le Mac. */
function renderRules() {
  const body = $("#sheet-body");
  const house = { devices: state.devices, cameras: state.cameras, mode: state.mode };
  const rows = (state.rules ?? []).map((r) => ruleRow(r, state.ruleRuns, house));
  const sig = JSON.stringify([rows, state.rules === null]);
  if (body.dataset.id === "rules" && body._sig === sig) return;
  body.dataset.id = "rules";
  body._sig = sig;
  const stack = make("div", "stack");
  if (!rows.length) stack.appendChild(make("p", "group-note", state.rules === null ? "Chargement…" : "Aucun automatisme. Ils se créent dans l'app de bureau."));
  else {
    const ul = make("ul", "list rules");
    for (const r of rows) {
      const li = make("li", "row rule");
      const text = make("span", "row-text");
      text.append(make("strong", "rule-name", r.name), make("span", "row-sub", r.sentence), make("span", `row-sub ${r.lastTone}`.trim(), `${r.last}.`));
      if (r.broken.length) text.appendChild(make("span", "row-sub warn", `À vérifier : ${r.broken.join(", ")}.`));
      if (r.waiting.length) text.appendChild(make("span", "row-sub", `En ce moment : ${r.waiting.join(", ")}.`));
      li.append(text, make("span", "row-value", r.active ? "Actif" : "Inactif"));
      ul.appendChild(li);
    }
    stack.append(ul, make("p", "group-note", "Pour les modifier ou les couper : l'app de bureau. Le serveur ne garde que les exécutions depuis son démarrage ; il ne note pas les fois où une condition a empêché un automatisme de partir."));
  }
  body.replaceChildren(stack);
}

async function confirmLogout() {
  if (!await askConfirm({ title: "Se déconnecter ?", text: "Il faudra saisir de nouveau l'identifiant et le mot de passe. D'ici là, cet appareil ne recevra plus de notifications.", action: "Se déconnecter" })) return;
  const done = await api.logout();
  showLogin();
  // La maison ne l'a pas enregistré : l'appareil se désabonne lui-même, pour ne plus rien recevoir.
  if (!done && "serviceWorker" in navigator) {
    loadRegistration().then((registration) => registration?.pushManager && push.forgetHere(registration)).catch(() => {});
  }
}

// ---- Notifications (web push, ticket n° 17) ---------------------------------------------------------
const pushUi = { open: false, registration: null, status: null, mine: null, message: "", busy: false, error: "" };

function pushEnv() {
  return {
    ua: navigator.userAgent,
    touch: navigator.maxTouchPoints > 1,
    standalone: window.matchMedia?.("(display-mode: standalone)").matches || navigator.standalone === true,
    hasNotification: "Notification" in window,
    hasPushManager: "PushManager" in window,
    hasServiceWorker: "serviceWorker" in navigator,
    permission: "Notification" in window ? Notification.permission : "default",
  };
}

/** Sans attente : la demande de permission doit rester la première attente du toucher
 *  (Safari). L'inscription du service worker est chargée à l'ouverture de la page. */
function pushDeps() {
  if (!pushUi.registration) throw new Error("Service worker indisponible : rechargez l'app et réessayez.");
  return {
    Notification: window.Notification,
    registration: pushUi.registration,
    request: api.request,
    publicKey: pushUi.status?.public_key ?? "",
    label: push.deviceLabel(navigator.userAgent, navigator.maxTouchPoints > 1),
  };
}

/** L'inscription du service worker, gardée. Au plus 5 s : sans service worker actif, `ready` ne
 *  se résout jamais. */
async function loadRegistration() {
  if (!pushUi.registration) {
    pushUi.registration = await Promise.race([
      navigator.serviceWorker.ready,
      new Promise((resolve) => { setTimeout(() => resolve(null), 5000); }),
    ]);
  }
  return pushUi.registration;
}

/** Au démarrage : l'abonnement de cet appareil, s'il a été renouvelé, repart au serveur. */
async function syncPush() {
  const session = api.sessionNumber();
  try {
    const permission = "Notification" in window ? Notification.permission : "default";
    const view = await push.syncOnStart(permission, async () => {
      if (!push.pushSupport(pushEnv()).ok) return null;
      const status = await api.request("GET", "/api/push");
      if (session !== api.sessionNumber()) return null;
      pushUi.status = status;
      return (await loadRegistration()) ? pushDeps() : null;
    });
    if (view && session === api.sessionNumber()) pushUi.mine = view;
  } catch { /* serveur ancien ou injoignable : réessayé au prochain démarrage */ }
}

/** La clé du serveur et l'abonnement de cet appareil, chargés avant tout toucher sur « Autoriser » (la
 *  demande de permission doit être la première attente de ce toucher, exigence de Safari). */
async function loadPushState() {
  const session = api.sessionNumber();
  try {
    let status = await api.request("GET", "/api/push");
    if (session !== api.sessionNumber()) return;
    pushUi.status = status;
    const support = push.pushSupport(pushEnv());
    if (support.ok) await loadRegistration();
    const mine = support.ok && pushUi.registration && Notification.permission === "granted"
      ? await push.currentSubscription(pushDeps()).catch(() => null)
      : null;
    if (mine) status = await api.request("GET", "/api/push");
    if (session !== api.sessionNumber()) return;
    pushUi.mine = mine;
    pushUi.status = status;
    pushUi.error = "";
  } catch (error) {
    if (session !== api.sessionNumber()) return;
    pushUi.error = error?.status === 404 ? "Ce serveur ne gère pas encore les notifications : mettez-le à jour." : reasonOf(error, "Réglages indisponibles pour l'instant.");
  }
  if (pushUi.open) renderPush();
  refreshSettingsRoot();
}

async function pushAction(work) {
  if (pushUi.busy) return;
  pushUi.busy = true;
  pushUi.error = "";
  pushUi.message = "";
  renderPush();
  const session = api.sessionNumber();
  try {
    await work();
    const status = await api.request("GET", "/api/push");
    if (session !== api.sessionNumber()) return;
    pushUi.status = status;
  } catch (error) {
    if (session !== api.sessionNumber()) return;
    pushUi.error = error?.status === 0 ? reasonOf(error) : (error?.detail || error?.message || "Échec, réessayez.");
  } finally {
    pushUi.busy = false;
    if (pushUi.open) renderPush();
    refreshSettingsRoot();
  }
}

/** Réglages › Notifications : « Autoriser » est l'abonnement de CET appareil ; quatre cases (cinq avec
 *  les automatismes) disent pour quoi ; « Envoyer un essai ». L'interrupteur du serveur (il coupe tout,
 *  pour tous les appareils) et la liste des appareils abonnés restent en dessous. */
const renderPush = () => keepPlace($("#sheet-body"), drawPush);
function drawPush() {
  const body = $("#sheet-body");
  body.dataset.id = "notifications";
  const stack = make("div", "stack");
  const note = (parent, text, cls = "group-note") => { const p = make("p", cls, text); parent.appendChild(p); return p; };
  const st = pushUi.status;
  if (!st) {
    if (pushUi.error) note(stack, pushUi.error, "group-note error").setAttribute("role", "alert");
    else note(stack, "Chargement…");
    body.replaceChildren(stack);
    return;
  }
  const support = push.pushSupport(pushEnv());
  const mine = pushUi.mine && st.subscriptions.find((s) => s.id === pushUi.mine.id);
  if (pushUi.error) note(stack, pushUi.error, "group-note error").setAttribute("role", "alert");

  // Cet appareil : « mes » notifications, à ne pas confondre avec celles de toute la maison, plus bas.
  const device = make("div", "group");
  device.appendChild(make("h3", "group-title", "Sur cet appareil"));
  const authorize = make("div", "list");
  const blocked = !mine && (!support.ok || !st.public_key);
  authorize.appendChild(switchRow("Autoriser", Boolean(mine), (on) => {
    // La permission est la première chose demandée au toucher (exigence de Safari).
    if (on) {
      pushAction(async () => {
        const result = await push.subscribe(pushDeps());
        if (result.status === "denied") throw new Error("Notifications refusées : réautorisez-les dans Réglages › Notifications › Ostal.");
        pushUi.mine = result.view;
      });
    } else {
      pushAction(async () => {
        await push.unsubscribe(pushDeps(), mine.id);
        pushUi.mine = null;
      });
    }
  }, { disabled: pushUi.busy || blocked }));
  device.appendChild(authorize);
  if (!mine && !support.ok) {
    if (support.steps) {
      // Dans Safari : d'abord ajouter Ostal à l'écran d'accueil.
      const callout = make("div", "callout");
      const steps = make("ol", "steps");
      support.steps.forEach((text, i) => {
        const li = make("li");
        const inner = make("div", "step-body");
        inner.appendChild(make("p", "", text));
        li.append(make("span", "step-n now", String(i + 1)), inner);
        steps.appendChild(li);
      });
      const inner = make("div", "step-body");
      inner.append(make("strong", "", "Ajouter Ostal à l'écran d'accueil"), make("p", "", support.text), steps);
      callout.appendChild(inner);
      device.appendChild(callout);
    } else note(device, support.text, support.reason === "ios-too-old" ? "group-note error" : "group-note");
  } else if (!mine && !st.public_key) {
    note(device, "Le serveur n'a pas encore de clé de notification : redémarrez-le et rouvrez cette page.");
  }
  stack.appendChild(device);

  if (mine) {
    const what = make("div", "group");
    what.appendChild(make("h3", "group-title", "Me prévenir pour"));
    const list = make("div", "list");
    for (const c of push.CATEGORIES) {
      list.appendChild(checkRow(c.label, mine.categories[c.id] !== false, (on) => pushAction(() => api.request("PUT", `/api/push/subscriptions/${mine.id}`, { categories: { ...mine.categories, [c.id]: on } })), { disabled: pushUi.busy }));
    }
    // Visages : seulement quand les détections sont voulues (sinon rien à éviter).
    if (mine.categories.detections !== false) {
      list.appendChild(checkRow(push.HOUSE_SKIP.label, push.houseSkipOn(mine.categories), (on) => pushAction(() => api.request("PUT", `/api/push/subscriptions/${mine.id}`, { categories: { ...mine.categories, skip_house: on } })), { disabled: pushUi.busy }));
    }
    what.appendChild(list);
    if (mine.categories.detections !== false) note(what, push.HOUSE_SKIP.note);
    stack.appendChild(what);
    const test = make("button", "secondary", "Envoyer un essai");
    test.type = "button";
    test.disabled = pushUi.busy || !st.enabled;
    test.addEventListener("click", () => pushAction(async () => {
      await api.request("POST", `/api/push/subscriptions/${mine.id}/test`, undefined, { timeout: 60_000 });
      pushUi.message = "Essai envoyé : il arrive dans quelques secondes.";
    }));
    stack.appendChild(test);
    if (pushUi.message) note(stack, pushUi.message, "group-note center");
    else if (!st.enabled) note(stack, "Rallumez les notifications de la maison pour envoyer un essai.", "group-note center");
  }

  // Pour toute la maison : l'interrupteur du serveur. Coupé, rien n'est envoyé, à aucun appareil.
  const house = make("div", "group");
  house.appendChild(make("h3", "group-title", "Pour toute la maison"));
  const houseList = make("div", "list");
  houseList.appendChild(switchRow("Notifications de la maison", st.enabled, async (on, input) => {
    // Couper prive tout le monde des alertes : on le dit, et on demande.
    if (!on && !await askConfirm({
      title: "Couper les notifications de toute la maison ?",
      text: `Plus personne ne sera prévenu, sur aucun appareil : ni panne, ni passage devant une caméra.${mine ? " Pour ne couper que les vôtres, éteignez « Autoriser »." : ""}`,
      action: "Couper pour tous",
    })) {
      input.checked = true; // l'interrupteur reprend sa place
      return;
    }
    pushAction(() => api.request("PUT", "/api/push", { enabled: on }));
  }, { disabled: pushUi.busy || !state.admin }));
  house.appendChild(houseList);
  if (!state.admin) note(house, "Seul un administrateur de la maison peut changer ce réglage.");
  note(house, st.enabled ? "Coupe ou rallume les notifications de tout le monde." : "Coupées : rien n'est envoyé, à aucun appareil.");
  stack.appendChild(house);

  if (st.subscriptions.length) {
    const subs = make("div", "group");
    subs.appendChild(make("h3", "group-title", "Appareils abonnés"));
    const list = make("div", "list");
    for (const s of st.subscriptions) {
      const row = make("div", "row has-action");
      const text = make("span", "row-text");
      text.appendChild(make("span", "", s.label + (pushUi.mine?.id === s.id ? " (cet appareil)" : "")));
      const parts = [s.service, `depuis le ${push.dateText(s.created_at)}`].filter(Boolean);
      if (s.last_error) parts.push(`dernier envoi : ${s.last_error}`);
      text.appendChild(make("span", "row-sub", parts.join(" · ")));
      const revoke = make("button", "row-action", "Retirer l'accès");
      revoke.type = "button";
      revoke.setAttribute("aria-label", `Retirer l'accès de ${s.label}`);
      revoke.disabled = pushUi.busy;
      revoke.addEventListener("click", async () => {
        if (!await askConfirm({ title: `Retirer l'accès de « ${s.label} » ?`, text: "Il ne recevra plus de notifications, jusqu'à ce qu'on y touche de nouveau « Autoriser ».", action: "Retirer l'accès" })) return;
        pushAction(async () => {
          if (pushUi.mine?.id === s.id) {
            await push.unsubscribe(pushDeps(), s.id);
            pushUi.mine = null;
          } else await api.request("DELETE", `/api/push/subscriptions/${s.id}`);
        });
      });
      row.append(text, revoke);
      list.appendChild(row);
    }
    subs.appendChild(list);
    stack.appendChild(subs);
  }
  body.replaceChildren(stack);
}

// ---- Compte : les connexions ouvertes (GET /api/me/installations), « Retirer l'accès » -----------------
// La connexion de cet appareil n'a pas de bouton : on s'en va par « Se déconnecter ».
const connUi = { open: false, list: null, error: "", busy: false };

async function loadConnections() {
  const session = api.sessionNumber();
  try {
    const view = await api.request("GET", "/api/me/installations");
    if (session !== api.sessionNumber()) return;
    connUi.list = view.connections;
    connUi.error = "";
  } catch (error) {
    if (session !== api.sessionNumber()) return;
    connUi.error = error?.status === 404
      ? "Ce serveur ne gère pas encore les connexions : mettez-le à jour."
      : reasonOf(error, "Liste indisponible pour l'instant.");
  }
  if (connUi.open) renderAccount();
  refreshSettingsRoot();
}

const THIS_DEVICE = { iphone: "Cet iPhone", ipad: "Cet iPad", android: "Ce téléphone", computer: "Cet ordinateur" };

/** Des appareils abonnés avant la mise à jour, jamais rouverts depuis : la coupure les oublie aussi (rien
 *  ne dit de quel appareil ils viennent). */
async function reopenHint() {
  const status = await api.request("GET", "/api/push").catch(() => null);
  const names = (status?.subscriptions ?? []).filter((s) => s.unlinked).map((s) => `« ${s.label} »`);
  return names.length ? ` Pour recevoir encore les alertes, il faudra rouvrir Ostal sur : ${names.join(", ")}.` : "";
}

async function cutConnection(c) {
  const text = `« ${c.name} » est déconnecté tout de suite et ne reçoit plus de notifications. Les raccourcis, le widget et les agents créés depuis cette connexion cessent de marcher.${await reopenHint()}`;
  if (!await askConfirm({ title: `Retirer l'accès de « ${c.name} » ?`, text, action: "Retirer l'accès" })) return;
  connUi.busy = true;
  connUi.error = "";
  renderAccount();
  try {
    await api.request("DELETE", `/api/me/installations/${encodeURIComponent(c.id)}`);
  } catch (error) {
    // Déjà coupée (404) : la liste relue le montre. Le reste est dit.
    if (error?.status !== 404) connUi.error = reasonOf(error, "Échec, réessayez.");
  } finally {
    connUi.busy = false;
  }
  await loadConnections();
}

const renderAccount = () => keepPlace($("#sheet-body"), drawAccount);
function drawAccount() {
  const body = $("#sheet-body");
  body.dataset.id = "account";
  const stack = make("div", "stack");
  if (connUi.error) stack.appendChild(make("p", "group-note error", connUi.error)).setAttribute("role", "alert");
  if (!connUi.list) {
    if (!connUi.error) stack.appendChild(make("p", "group-note", "Chargement…"));
    body.replaceChildren(stack);
    return;
  }
  const group = make("div", "group");
  group.appendChild(make("h3", "group-title", "Connexions ouvertes"));
  const list = make("div", "list");
  for (const c of sortConnections(connUi.list)) {
    const row = make("div", `row${c.current ? "" : " has-action"}`);
    const text = make("span", "row-text");
    text.appendChild(make("span", "", c.current ? (THIS_DEVICE[c.device] ?? "Cet appareil") : c.name));
    text.appendChild(make("span", "row-sub", `${viaShort(c.via)} · ${lastSeenShort(c.last_seen)}`));
    row.appendChild(text);
    if (c.current) {
      const here = make("span", "ok-here");
      here.append(icon("check"), "Cette connexion");
      row.appendChild(here);
    } else {
      const cut = make("button", "row-action", "Retirer l'accès");
      cut.type = "button";
      cut.setAttribute("aria-label", `Retirer l'accès de ${c.name}`);
      cut.disabled = connUi.busy;
      cut.addEventListener("click", () => cutConnection(c));
      row.appendChild(cut);
    }
    list.appendChild(row);
  }
  group.appendChild(list);
  stack.appendChild(group);
  const faceGroup = faceAccountGroup();
  if (faceGroup) stack.appendChild(faceGroup);
  body.replaceChildren(stack);
}

// ---- Visages : reconnaissance des visages de la maison (GET /api/faces/*) ---------------------------
// Réglages › Visages (les gens de la maison, les groupes à nommer, les ignorés), les corrections sur un
// événement et, dans Compte, l'accord de chacun et « Oublier mon visage ». **L'interrupteur ne se règle
// que sur le Mac** : l'app ne fait que le dire. Aucune empreinte ne passe ici, seulement des vignettes.
const facesUi = { open: false, status: null, groups: null, loaded: false, error: "", busy: false, menu: null, adding: false, form: null };
const faceThumbs = faces.createFaceThumbs();
let faceNames = {};
let facesTimer = null;

/** Relit l'état et les groupes ; un serveur sans visages (404) cache la rangée. */
async function loadFaces({ quiet = false } = {}) {
  if (!api.hasToken()) return;
  const session = api.sessionNumber();
  try {
    const [status, groups] = await Promise.all([faces.loadStatus(), faces.loadGroups()]);
    if (session !== api.sessionNumber()) return; // la réponse d'un compte ne sert pas au suivant
    facesUi.status = status;
    facesUi.groups = groups;
    faceNames = faces.namesFrom(groups);
    facesUi.error = "";
  } catch (error) {
    if (session !== api.sessionNumber()) return;
    facesUi.error = reasonOf(error, "Visages indisponibles pour l'instant.");
  }
  facesUi.loaded = true;
  renderFacesEverywhere({ quiet });
}

/** Tout ce qui montre des visages se redessine (page ouverte, événements, fiche d'événement, Compte). `quiet` : une
 *  caméra a vu quelqu'un, personne n'a rien demandé ici. La page Visages attend alors la fin du formulaire de contact
 *  (refaire le champ fermerait le clavier du téléphone au milieu d'un nom) ; « Ajouter » et « Annuler » la refont. */
function renderFacesEverywhere({ quiet = false } = {}) {
  if (facesUi.open && !(quiet && facesUi.adding)) renderFaces();
  if (connUi.open) renderAccount();
  if (tab === "cameras" && camPage === "events") renderEvents();
  if (eventSheet) renderEventFaces();
  refreshSettingsRoot();
}

/** `faces_changed` : plusieurs d'un coup (un passage, puis ses corrections) ne font qu'une lecture. */
function reloadFacesSoon() {
  clearTimeout(facesTimer);
  facesTimer = setTimeout(() => loadFaces({ quiet: true }), 300);
}

async function faceAction(work) {
  if (facesUi.busy) return;
  facesUi.busy = true;
  facesUi.error = "";
  facesUi.menu = null;
  renderFacesEverywhere();
  try {
    await work();
  } catch (error) {
    facesUi.error = faces.errorText(error);
  } finally {
    facesUi.busy = false;
  }
  await loadFaces();
}

const cameraName = (id) => state.cameras.find((c) => String(c.id) === String(id))?.name ?? null;

/** Une vignette (112 × 112, dessinée dans un canvas) ; un bouton si `onClick`. */
function faceThumb(id, { label = "", onClick = null } = {}) {
  const node = make(onClick ? "button" : "span", "face-thumb");
  if (onClick) { node.type = "button"; node.addEventListener("click", onClick); }
  if (label) node.setAttribute("aria-label", label); else node.setAttribute("aria-hidden", "true");
  const canvas = document.createElement("canvas");
  canvas.width = 112; canvas.height = 112;
  node.appendChild(canvas);
  faceThumbs.draw(id, canvas).then((ok) => { if (!ok) node.classList.add("missing"); });
  return node;
}

/** Le menu « C'est… » : les comptes qui ont accepté, puis les autres grisés. `pick(person)` agit. */
function accountMenu(pick, { label = "C'est…" } = {}) {
  const menu = make("div", "list face-menu");
  menu.setAttribute("role", "menu");
  menu.setAttribute("aria-label", label);
  const entries = faces.assignMenu(facesUi.groups);
  if (!entries.length) menu.appendChild(make("p", "group-note", "Aucun compte."));
  for (const entry of entries) {
    const row = make("button", "row");
    row.type = "button";
    row.setAttribute("role", "menuitem");
    row.disabled = !entry.enabled || facesUi.busy;
    const text = make("span", "row-text");
    text.appendChild(make("span", "", entry.label));
    if (entry.note) text.appendChild(make("span", "row-sub", entry.note));
    row.appendChild(text);
    row.addEventListener("click", () => pick(entry.person, entry.label));
    menu.appendChild(row);
  }
  return menu;
}

const renderFaces = () => keepPlace($("#sheet-body"), drawFaces);
function drawFaces() {
  const body = $("#sheet-body");
  body.dataset.id = "faces";
  const stack = make("div", "stack");
  if (facesUi.error) stack.appendChild(make("p", "group-note error", facesUi.error)).setAttribute("role", "alert");
  if (!facesUi.loaded) {
    if (!facesUi.error) stack.appendChild(make("p", "group-note", "Chargement…"));
    body.replaceChildren(stack);
    return;
  }
  if (!facesUi.status) {
    stack.appendChild(make("p", "group-note", "Ce serveur ne gère pas encore la reconnaissance des visages : mettez-le à jour."));
    body.replaceChildren(stack);
    return;
  }
  const callout = make("div", "callout");
  callout.appendChild(make("p", "", faces.statusNote(facesUi.status)));
  stack.appendChild(callout);

  // Les gens de la maison : un compte qui a donné son accord, une carte.
  const people = make("div", "group");
  people.appendChild(make("h3", "group-title", "Les gens de la maison"));
  const known = new Map();
  for (const p of [...(facesUi.groups?.consenting ?? []), ...(facesUi.groups?.people ?? [])]) known.set(p.person, p);
  const consenting = new Set((facesUi.groups?.consenting ?? []).map((p) => p.person));
  const cards = make("div", "list");
  for (const p of [...known.values()].filter((x) => consenting.has(x.person)).sort((a, b) => a.display_name.localeCompare(b.display_name, "fr"))) {
    const mine = (facesUi.groups?.people ?? []).find((x) => x.person === p.person) ?? p;
    const contact = faces.contactsOf(facesUi.groups).find((c) => c.person === p.person);
    const card = make("div", "face-card");
    const head = make("div", "face-head");
    const who = make("strong", "", p.display_name);
    if (contact) who.append(" ", make("span", "face-tag", faces.CONTACT_TAG));
    head.append(who, make("span", "row-value", faces.personCaption(mine)));
    card.appendChild(head);
    if (mine.thumbs?.length) {
      const strip = make("div", "face-thumbs");
      for (const id of mine.thumbs) {
        strip.appendChild(faceThumb(id, {
          label: `Ce n'est pas ${p.display_name} : retirer cette photo`,
          onClick: async () => {
            if (!await askConfirm({ title: `Ce n'est pas ${p.display_name} ?`, text: "Cette photo est retirée de sa fiche et rangée parmi les inconnus.", action: `Ce n'est pas ${p.display_name}` })) return;
            faceAction(() => faces.correctSignature(id, null));
          },
        }));
      }
      card.append(strip, make("p", "face-hint", "Touchez une photo qui n'est pas la bonne."));
    } else {
      card.appendChild(make("p", "face-hint", "Aucune photo pour l'instant : nommez un groupe ci-dessous."));
    }
    if (contact) card.appendChild(contactControls(contact));
    cards.appendChild(card);
  }
  if (!cards.children.length) cards.appendChild(make("p", "group-note", "Personne n'a encore donné son accord. Chacun le fait dans Réglages › Compte."));
  people.appendChild(cards);
  people.appendChild(contactAdder());

  // Comptes désactivés : plus reconnus ; un membre oublie leur visage à leur place.
  const disabledAccounts = faces.disabledOf(facesUi.groups);
  if (disabledAccounts.length) {
    const off = make("div", "group");
    off.appendChild(make("h3", "group-title", "Comptes désactivés"));
    const list = make("div", "list");
    for (const a of disabledAccounts) {
      const row = make("div", "face-card");
      const head = make("div", "face-head");
      head.append(make("strong", "", a.display_name), make("span", "row-value", faces.personCaption(a)));
      row.appendChild(head);
      const forget = make("button", "row danger");
      forget.type = "button";
      forget.disabled = facesUi.busy;
      forget.appendChild(make("span", "row-text", "Oublier son visage"));
      forget.addEventListener("click", async () => {
        const text = `${faces.photosText(a.count)} gardées sur le Mac de la maison sont effacées tout de suite, avec son accord et son nom sur les anciens passages. Cela ne peut pas être annulé.`;
        if (!await askConfirm({ title: `Oublier le visage de ${a.display_name} ?`, text, action: "Oublier son visage" })) return;
        faceAction(() => faces.forgetAccount(a.person));
      });
      row.appendChild(forget);
      list.appendChild(row);
    }
    off.append(list, make("p", "group-note", faces.DISABLED_NOTE));
    people.appendChild(off);
  }

  // À nommer : les groupes d'inconnus.
  const { pending, ignored } = faces.splitGroups(facesUi.groups?.groups);
  const todo = make("div", "group");
  todo.appendChild(make("h3", "group-title", "À nommer"));
  const rows = make("div", "list");
  for (const g of pending) rows.appendChild(faceGroupRow(g, pending));
  if (!pending.length) rows.appendChild(make("p", "group-note", "Aucun visage à nommer."));
  todo.appendChild(rows);

  stack.append(people, todo);
  if (ignored.length) {
    const details = make("details", "face-ignored");
    details.appendChild(make("summary", "", `Ignorés (${ignored.length})`));
    const list = make("div", "list");
    for (const g of ignored) {
      const row = make("div", "face-group");
      const strip = make("div", "face-thumbs");
      for (const id of g.thumbs.slice(0, 4)) strip.appendChild(faceThumb(id));
      const actions = make("div", "face-actions");
      const back = make("button", "btn", "Proposer de nouveau");
      back.type = "button";
      back.disabled = facesUi.busy;
      back.addEventListener("click", () => faceAction(() => faces.ignoreGroup(g.id, false)));
      actions.appendChild(back);
      row.append(strip, make("p", "face-caption", faces.groupCaption(g, cameraName)), actions);
      list.appendChild(row);
    }
    details.appendChild(list);
    details.open = facesUi.ignoredOpen === true;
    details.addEventListener("toggle", () => { facesUi.ignoredOpen = details.open; });
    stack.appendChild(details);
  }
  stack.appendChild(make("p", "group-note center", `${faces.ON_THE_MAC}.`));
  body.replaceChildren(stack);
}

/** Un groupe d'inconnus : 4 vignettes, « 14 photos · Entrée · vu hier 09:12 », puis les trois actions. */
function faceGroupRow(g, pending) {
  const row = make("div", "face-group");
  const strip = make("div", "face-thumbs");
  for (const id of g.thumbs.slice(0, 4)) strip.appendChild(faceThumb(id));
  row.append(strip, make("p", "face-caption", faces.groupCaption(g, cameraName)));
  const actions = make("div", "face-actions");
  const button = (text, kind, onClick, cls = "btn") => {
    const b = make("button", cls, text);
    b.type = "button";
    b.disabled = facesUi.busy;
    b.setAttribute("aria-expanded", String(facesUi.menu?.id === g.id && facesUi.menu.kind === kind));
    b.addEventListener("click", onClick);
    return b;
  };
  const toggle = (kind) => { facesUi.menu = facesUi.menu?.id === g.id && facesUi.menu.kind === kind ? null : { id: g.id, kind }; renderFaces(); };
  actions.append(
    button("C'est…", "assign", () => toggle("assign"), "btn face-accent"),
    button("Fusionner avec…", "merge", () => toggle("merge")),
    button("Ne pas me le proposer", "ignore", () => faceAction(() => faces.ignoreGroup(g.id, true))),
  );
  row.appendChild(actions);
  if (facesUi.menu?.id === g.id && facesUi.menu.kind === "assign") {
    row.appendChild(accountMenu((person) => faceAction(() => faces.assignGroup(g.id, person)), { label: "C'est…" }));
  }
  if (facesUi.menu?.id === g.id && facesUi.menu.kind === "merge") {
    const menu = make("div", "list face-menu");
    const targets = faces.mergeTargets(pending, g.id);
    if (!targets.length) menu.appendChild(make("p", "group-note", "Aucun autre groupe."));
    for (const other of targets) {
      const item = make("button", "row");
      item.type = "button";
      item.disabled = facesUi.busy;
      item.append(faceThumb(other.thumbs[0] ?? ""), make("span", "row-text", faces.groupCaption(other, cameraName)));
      item.addEventListener("click", () => faceAction(() => faces.mergeGroups(g.id, other.id)));
      menu.appendChild(item);
    }
    row.appendChild(menu);
  }
  return row;
}

/** Sous la carte d'un contact sans compte : qui a attesté son accord, la case « gens de la maison », l'oubli. */
function contactControls(contact) {
  const box = make("div", "face-contact");
  box.appendChild(make("p", "face-hint", faces.contactLine(contact)));
  box.appendChild(switchRow(faces.CONTACT_HOUSE, contact.counts_as_house, (checked) => {
    faceAction(() => faces.updateContact(contact.person, { counts_as_house: checked }));
  }, { disabled: facesUi.busy }));
  box.appendChild(make("p", "face-hint", faces.CONTACT_HOUSE_NOTE));
  const forget = make("button", "row danger");
  forget.type = "button";
  forget.disabled = facesUi.busy;
  forget.appendChild(make("span", "row-text", "Oublier ce contact"));
  forget.addEventListener("click", async () => {
    const n = contact.count;
    const text = `${n === 1 ? "1 photo gardée sur le Mac de la maison est effacée" : `${faces.photosText(n)} gardées sur le Mac de la maison sont effacées`} tout de suite, avec son nom, et ses anciens passages repassent à « Personne ». Cela ne peut pas être annulé.`;
    if (!await askConfirm({ title: `Oublier ${contact.display_name} ?`, text, action: "Oublier ce contact" })) return;
    faceAction(() => faces.forgetContact(contact.person));
  });
  box.appendChild(forget);
  return box;
}

/** « Ajouter un contact sans compte » : le bouton, puis le formulaire (nom, accord attesté, enfant, case). */
function contactAdder() {
  const host = make("div", "face-contact-add");
  if (!facesUi.adding) {
    const open = make("button", "btn");
    open.type = "button";
    open.textContent = "Ajouter un contact sans compte";
    open.disabled = facesUi.busy;
    open.addEventListener("click", () => {
      facesUi.adding = true;
      facesUi.form = { name: "", agreed: false, child: false, house: true };
      renderFaces();
    });
    host.appendChild(open);
    return host;
  }
  const form = facesUi.form;
  const box = make("form", "face-contact-form");
  box.addEventListener("submit", (e) => e.preventDefault());
  const label = make("label", "face-field");
  label.appendChild(make("span", "face-hint", "Nom (40 caractères au plus)"));
  const name = make("input");
  name.type = "text";
  name.maxLength = 40;
  name.autocomplete = "off";
  name.value = form.name;
  label.appendChild(name);
  const add = make("button", "btn face-accent", "Ajouter");
  add.type = "submit";
  const sync = () => { add.disabled = facesUi.busy || !faces.contactFormReady(form); };
  name.addEventListener("input", () => { form.name = name.value; sync(); });
  const rows = make("div", "list");
  rows.append(
    checkRow(faces.CONTACT_AGREED, form.agreed, (checked) => { form.agreed = checked; sync(); }),
    checkRow(faces.CONTACT_CHILD, form.child, (checked) => { form.child = checked; }),
    switchRow(faces.CONTACT_HOUSE, form.house, (checked) => { form.house = checked; }),
  );
  const cancel = make("button", "btn", "Annuler");
  cancel.type = "button";
  cancel.addEventListener("click", () => { facesUi.adding = false; facesUi.form = null; renderFaces(); });
  add.addEventListener("click", () => {
    if (!faces.contactFormReady(form)) return;
    facesUi.adding = false;
    facesUi.form = null;
    faceAction(() => faces.addContact(form));
  });
  sync();
  const actions = make("div", "face-actions");
  actions.append(add, cancel);
  box.append(label, rows);
  for (const line of faces.CONTACT_TEXT) box.appendChild(make("p", "face-hint", line));
  box.appendChild(actions);
  host.appendChild(box);
  return host;
}

// ---- La question « Est-ce bien vous ? » (notification `#question=<id>`) -------------------------------------
// Envoyée à la personne reconnue par une caméra quand la maison est en Absent ou Vacances. L'écran montre la
// capture et propose « Passer la maison en Présent » et « Ce n'est pas moi » ; **rien ne change sans un appui**,
// dans cette session, avec les droits que le serveur exige déjà pour changer le mode ou corriger un visage. Il
// n'y a pas de bouton « Éteindre cette caméra » : aucune commande de session n'existe pour cela (les caméras
// se règlent dans Ostal Server, sur le Mac).
const questionUi = { open: false, id: "", event: null, busy: false, error: "", done: "" };

async function openQuestion(id) {
  closeSheet();
  Object.assign(questionUi, { open: true, id, event: null, busy: false, error: "", done: "" });
  const body = $("#sheet-body");
  body.dataset.id = "question";
  $("#sheet-title").textContent = "Est-ce bien vous ?";
  body.replaceChildren(make("p", "group-note", "Chargement…"));
  showSheet();
  try {
    if (!facesUi.loaded) await loadFaces();
    questionUi.event = await api.request("GET", `/api/events/${encodeURIComponent(id)}`);
  } catch (error) {
    // 404 : le passage a été effacé ; toute autre erreur est dite telle quelle.
    if (error?.status === 404) questionUi.event = null;
    else questionUi.error = reasonOf(error, "Le passage n'a pas pu être lu.");
  }
  if (questionUi.open && questionUi.id === id) renderQuestion();
}

function renderQuestion() {
  const body = $("#sheet-body");
  if (!questionUi.open || body.dataset.id !== "question") return;
  const view = faces.questionView(questionUi.event, { me: facesUi.status?.me ?? "", mode: state.mode });
  const stack = make("div", "stack");
  if (!view.gone) {
    const shot = document.createElement("canvas");
    shot.className = "ev-shot";
    stack.appendChild(shot);
    thumbs.draw(questionUi.event.id, shot).then((ok) => { if (!ok) shot.hidden = true; });
  }
  stack.appendChild(make("p", "ev-note", view.intro));
  if (view.warning) stack.appendChild(make("p", "ev-note question-warning", view.warning));
  const note = questionUi.done || (view.gone ? "" : view.note);
  if (note) stack.appendChild(make("p", "ev-note", note));
  if (questionUi.error) stack.appendChild(make("p", "ev-note question-warning", questionUi.error)).setAttribute("role", "alert");
  const actions = make("div", "face-actions question-actions");
  const button = (text, onClick, cls = "btn") => {
    const b = make("button", cls, text);
    b.type = "button";
    b.disabled = questionUi.busy;
    b.addEventListener("click", onClick);
    actions.appendChild(b);
  };
  if (view.canPresent && !questionUi.done) button("Passer la maison en Présent", questionPresent, "btn face-accent");
  if (view.mineSlot !== null && !questionUi.done) button("Ce n'est pas moi", () => questionNotMe(view.mineSlot));
  if (!view.gone) button("Voir le passage", () => openEvent(questionUi.event));
  if (actions.children.length) stack.appendChild(actions);
  body.replaceChildren(stack);
}

async function questionPresent() {
  if (questionUi.busy) return;
  questionUi.busy = true;
  questionUi.error = "";
  renderQuestion();
  try {
    modeRequested = "present";
    const result = await api.request("PUT", "/api/mode", { mode: "present", source: { kind: "web" } });
    if (isMode(result?.mode)) state.mode = result.mode;
    questionUi.done = "La maison est en mode Présent.";
    scheduleRender(true);
  } catch (error) {
    modeRequested = null;
    questionUi.error = error?.status === 0 ? "Mode non changé : plus de connexion à la maison." : reasonOf(error, "Le mode n'a pas pu être changé.");
  } finally {
    questionUi.busy = false;
  }
  renderQuestion();
}

async function questionNotMe(slot) {
  if (questionUi.busy) return;
  questionUi.busy = true;
  questionUi.error = "";
  renderQuestion();
  try {
    await faces.correctEventFace(questionUi.id, slot, null);
    questionUi.event = await api.request("GET", `/api/events/${encodeURIComponent(questionUi.id)}`);
    questionUi.done = "C'est noté : ce visage n'est plus le vôtre. La maison reste comme elle est.";
  } catch (error) {
    questionUi.error = faces.errorText(error);
  } finally {
    questionUi.busy = false;
  }
  renderQuestion();
  loadFaces();
}

// Sur un événement : « Ce n'est pas Anna » et « C'est… » : c'est ici que le serveur apprend.
let eventSheet = null; // { id, menu: rang du visage dont le menu est ouvert | null }

function currentEvent() {
  return eventSheet ? detections.list.find((x) => x.id === eventSheet.id) ?? eventSheet.event : null;
}

function renderEventFaces() {
  const host = $("#ev-faces");
  const ev = currentEvent();
  if (!host || !ev) return;
  host.replaceChildren();
  if (sheetId === null || $("#sheet-body").contains(host)) $("#sheet-title").textContent = `${faces.eventTitle(ev, faceNames) ?? classesText(ev)} · ${ev.camera_name}`;
  if (!ev.faces?.length) { host.hidden = true; return; }
  host.hidden = false;
  host.appendChild(make("h3", "group-title", ev.faces.length > 1 ? "Visages" : "Visage"));
  const list = make("div", "list");
  ev.faces.forEach((face, slot) => {
    const labels = faces.correctionLabels(face, faceNames);
    const row = make("div", "row has-action ev-face");
    const text = make("span", "row-text");
    text.appendChild(make("span", "", face.person ? faces.nameOf(face.person, faceNames) : faces.UNKNOWN));
    text.appendChild(make("span", "row-sub", face.person ? `Reconnu à ${Math.round((face.score ?? 0) * 100)} %` : "Pas reconnu"));
    row.appendChild(text);
    const act = (text_, onClick, cls) => {
      const b = make("button", `row-action${cls ? ` ${cls}` : ""}`, text_);
      b.type = "button";
      b.disabled = facesUi.busy;
      b.addEventListener("click", onClick);
      row.appendChild(b);
    };
    // Un membre ne retire que son propre nom.
    if (labels.not && (state.admin || face.person === facesUi.status?.me)) act(labels.not, () => correctEventFace(ev, slot, null));
    if (state.admin) act(labels.pick, () => { eventSheet.menu = eventSheet.menu === slot ? null : slot; renderEventFaces(); }, "accent");
    list.appendChild(row);
    if (eventSheet.menu === slot) list.appendChild(accountMenu((person) => correctEventFace(ev, slot, person)));
  });
  host.appendChild(list);
  if (facesUi.error) host.appendChild(make("p", "group-note error", facesUi.error)).setAttribute("role", "alert");
}

async function correctEventFace(ev, slot, person) {
  if (facesUi.busy) return;
  facesUi.busy = true;
  facesUi.error = "";
  eventSheet.menu = null;
  renderEventFaces();
  try {
    await faces.correctEventFace(ev.id, slot, person);
    // Le serveur rediffuse l'événement ; on le relit aussi, au cas où la diffusion tarde.
    const fresh = await api.request("GET", `/api/events/${encodeURIComponent(ev.id)}`);
    detections.list = detections.list.map((x) => (x.id === fresh.id ? fresh : x));
    if (eventSheet) eventSheet.event = fresh;
  } catch (error) {
    facesUi.error = faces.errorText(error);
  } finally {
    facesUi.busy = false;
  }
  await loadFaces();
}

/** Compte : l'accord de cette personne et « Oublier mon visage ». */
function faceAccountGroup() {
  const status = facesUi.status;
  if (!status) return null;
  const group = make("div", "group");
  group.appendChild(make("h3", "group-title", "Reconnaissance des visages"));
  const list = make("div", "list");
  list.appendChild(switchRow("M'enregistrer pour la reconnaissance", status.my_consent, async (checked, input) => {
    if (!checked && status.my_signatures > 0) {
      const ok = await askConfirm({ title: "Retirer votre accord ?", text: "Votre visage est effacé en même temps : empreinte, vignettes et nom sur les anciens événements.", action: "Retirer et effacer" });
      if (!ok) { input.checked = true; return; }
    }
    faceAction(() => faces.setConsent(checked));
  }, { disabled: facesUi.busy }));
  if (status.my_consent || status.my_signatures > 0) {
    const forget = make("button", "row danger");
    forget.type = "button";
    forget.disabled = facesUi.busy;
    forget.appendChild(make("span", "row-text", "Oublier mon visage"));
    forget.addEventListener("click", async () => {
      const n = status.my_signatures;
      const text = `${n === 1 ? "1 photo gardée sur le Mac de la maison est effacée" : `${faces.photosText(n)} gardées sur le Mac de la maison sont effacées`} tout de suite, et vos anciens événements repassent à « Personne ». Votre accord reste donné.`;
      if (!await askConfirm({ title: "Oublier mon visage ?", text, action: "Oublier mon visage" })) return;
      faceAction(() => faces.forgetMe());
    });
    list.appendChild(forget);
  }
  group.appendChild(list);
  for (const line of faces.CONSENT_TEXT) group.appendChild(make("p", "group-note", line));
  if (facesUi.error) group.appendChild(make("p", "group-note error", facesUi.error)).setAttribute("role", "alert");
  return group;
}

// ---- Extensions : fonctions facultatives du serveur (GET /api/extensions) ------------------------------
// **En lecture seule** : elles s'activent et se règlent seulement dans Ostal Server, sur le Mac (le
// serveur refuse tout réglage par l'API). La liste avec l'état de chaque extension, puis une page par
// extension : ce qui sort, l'état en une phrase et la ligne qui renvoie au Mac. `textContent` partout.
const extUi = { open: false, list: null, error: "", page: null };

async function loadExtensions() {
  const session = api.sessionNumber();
  try {
    const view = await api.request("GET", "/api/extensions");
    if (session !== api.sessionNumber()) return;
    extUi.list = view.extensions;
    extUi.error = "";
  } catch (error) {
    if (session !== api.sessionNumber()) return;
    extUi.error = ext.errorText(error);
  }
  if (extUi.open) renderExtensions();
  refreshSettingsRoot();
}

function renderWeatherPage(parent, view) {
  parent.appendChild(make("p", "group-note", ext.weatherStatusText(view)));
}

function renderSomfyPage(parent, view) {
  parent.appendChild(make("p", "group-note", ext.somfyStatusText(view)));
  const lastError = ext.somfyLastError(view);
  if (lastError) parent.appendChild(make("p", "group-note error", `Dernier ordre non transmis : ${lastError}`));
  parent.appendChild(make("p", "group-note", "Les volets se pilotent depuis leurs tuiles et le plan : ouvrir et fermer seulement. Un volet RTS ne renvoie pas son état : Ostal affiche le dernier ordre qu'il lui a donné, pas l'état réel. Si vous bougez le volet à la télécommande, Ostal ne le sait pas."));
}

function renderLinkyPage(parent, view) {
  parent.appendChild(make("p", "group-note", en.linkyStatusText(view)));
  parent.appendChild(make("p", "group-note", "La consommation de la veille, jour par jour et à la demi-heure, se voit dans la section « Électricité » de Maison. Le numéro de compteur et le jeton restent sur le Mac : ils ne sont jamais montrés ici."));
}

function renderGazparPage(parent, view) {
  parent.appendChild(make("p", "group-note", en.gazparStatusText(view)));
  parent.appendChild(make("p", "group-note", "La consommation de gaz, jour par jour en kWh et en m³, se voit en fin de Maison et dans la page Consommation. GRDF publie les relevés avec 1 à 2 jours de retard. L'identifiant, le mot de passe et le PCE restent sur le Mac : ils ne sont jamais montrés ici."));
}

function renderBboxPage(parent, view) {
  parent.appendChild(make("p", "group-note", ext.bboxStatusText(view)));
  parent.appendChild(make("p", "group-note", "Ostal lit seulement la liste des appareils connectés à la box (leurs noms, jamais leurs adresses) : c'est ce qui dit quels téléphones sont à la maison. Il ne modifie rien sur la box. Chaque personne associe ensuite son téléphone dans « Mon téléphone »."));
}

function renderExtensions() {
  const body = $("#sheet-body");
  body.dataset.id = "extensions";
  const stack = make("div", "stack");
  const page = extUi.page ? (extUi.list ?? []).find((e) => e.id === extUi.page) : null;
  if (extUi.page && !page && extUi.list) extUi.page = null;
  $("#sheet-title").textContent = page ? page.name : PAGE_TITLES.extensions;
  if (extUi.error) stack.appendChild(make("p", "group-note error", extUi.error)).setAttribute("role", "alert");
  if (!extUi.list) {
    if (!extUi.error) stack.appendChild(make("p", "group-note", "Chargement…"));
    body.replaceChildren(stack);
    return;
  }
  if (!page) {
    const list = make("div", "list");
    for (const view of extUi.list) {
      const row = listRow({ id: `ext-${view.id}`, label: view.name, value: ext.stateLabel(view), onClick: () => { extUi.page = view.id; extUi.error = ""; renderExtensions(); $("#sheet-back").focus(); } });
      list.appendChild(row);
    }
    stack.append(list, make("p", "group-note center", `${ext.ON_THE_MAC}.`));
    body.replaceChildren(stack);
    return;
  }
  // Ce que fait l'extension, avant tout : certaines sortent sur Internet.
  const callout = make("div", "callout");
  callout.appendChild(make("p", "", page.disclosure));
  const state_ = make("div", "list");
  const row = make("div", "row");
  row.append(make("span", "row-text", "État"), make("span", "row-value", ext.stateLabel(page)));
  state_.appendChild(row);
  const detail = make("div", "group");
  if (page.id === "weather") renderWeatherPage(detail, page);
  if (page.id === "somfy") renderSomfyPage(detail, page);
  if (page.id === "bbox") renderBboxPage(detail, page);
  if (page.id === "linky") renderLinkyPage(detail, page);
  if (page.id === "gazpar") renderGazparPage(detail, page);
  stack.append(callout, state_, detail, make("p", "group-note center", `${ext.ON_THE_MAC}.`));
  body.replaceChildren(stack);
}

// ---- Raccourcis et widget -------------------------------------------------------------------------
// Les raccourcis de la personne (« Je pars », « Je rentre », Nuit, Vacances) et son widget Scriptable,
// préparés par le serveur avec l'adresse et un accès à elle (rien à taper sur l'iPhone). Chacun ne
// voit, n'installe et ne retire que les siens.
const widgetsUi = { open: false, tokens: null, links: null, busy: "", message: "", error: "", copied: false };

async function refreshTokens() {
  const session = api.sessionNumber();
  try {
    const view = await api.request("GET", "/api/tokens");
    if (session !== api.sessionNumber()) return;
    widgetsUi.tokens = view;
    state.tokens = widgetsUi.tokens; // la valeur de « Raccourcis et widget » suit les accès
    api.rememberPublicOrigin(widgetsUi.tokens?.public_origin);
  } catch (error) {
    if (session !== api.sessionNumber()) return;
    widgetsUi.tokens = null;
    if (widgetsUi.open && error?.status !== 401) widgetsUi.error = error?.message || "État des accès indisponible.";
  }
  if (widgetsUi.open) renderWidgets();
  refreshSettingsRoot();
}

/** Repli du presse-papiers (`navigator.clipboard` absent ou refusé) : copie d'une zone cachée. */
function execCopy(text) {
  const area = document.createElement("textarea");
  area.value = text;
  area.setAttribute("readonly", "");
  area.className = "offscreen";
  document.body.appendChild(area);
  area.select();
  try { return document.execCommand("copy"); } finally { area.remove(); }
}

const clipboardDeps = () => ({
  write: navigator.clipboard?.write?.bind(navigator.clipboard),
  ClipboardItem: globalThis.ClipboardItem,
  writeText: navigator.clipboard?.writeText?.bind(navigator.clipboard),
  execCopy,
});

async function installShortcuts() {
  if (tokenHere(widgetsUi.tokens, "mode") && !await askConfirm({
    title: "Réinstaller vos raccourcis ?",
    text: "Vos raccourcis déjà installés sur ce téléphone cesseront de marcher : il faut ajouter les nouveaux. Ceux des autres personnes ne changent pas.",
    action: "Continuer",
    plain: true,
  })) return;
  const session = api.sessionNumber();
  widgetsUi.busy = "shortcuts";
  widgetsUi.error = "";
  widgetsUi.message = "Signature des raccourcis sur le Mac…";
  renderWidgets();
  try {
    const links = await prepareShortcuts(api.request, location.origin);
    if (session !== api.sessionNumber()) return; // ces liens portent un accès de la personne
    widgetsUi.links = links;
    widgetsUi.message = "";
  } catch (error) {
    if (session !== api.sessionNumber()) return;
    widgetsUi.message = "";
    widgetsUi.error = error?.message || "Raccourcis indisponibles.";
  }
  widgetsUi.busy = "";
  await refreshTokens();
}

async function installWidget() {
  // Safari : la copie doit partir pendant le geste, avant toute attente (rien d'`await` avant cette ligne).
  const session = api.sessionNumber();
  widgetsUi.busy = "widget";
  widgetsUi.error = "";
  widgetsUi.message = "";
  const pending = prepareWidget(api.request, location.origin);
  renderWidgets();
  let manual = "";
  try {
    const { result, text } = await copyLater(pending, clipboardDeps());
    if (session !== api.sessionNumber()) return;
    widgetsUi.copied = true;
    if (result === "copied") widgetsUi.message = "Widget copié : collez-le dans Scriptable.";
    else {
      widgetsUi.message = "Copie impossible ici : copiez le texte ci-dessous à la main.";
      manual = text;
    }
  } catch (error) {
    if (session !== api.sessionNumber()) return;
    widgetsUi.error = error?.message || "Widget indisponible.";
  }
  widgetsUi.busy = "";
  await refreshTokens();
  if (manual && widgetsUi.open) renderWidgets(manual);
}

/** Retire l'accès d'un des miens (`/api/tokens/{id}`) : les autres, les miens comme ceux des autres
 *  personnes, ne bougent pas. */
async function revokeToken(token) {
  const shortcuts = token.kind === "mode";
  const ok = await askConfirm(shortcuts
    ? { title: "Retirer l'accès des raccourcis ?", text: "Les raccourcis et les automatismes de ce téléphone qui l'utilisent ne marcheront plus.", action: "Retirer l'accès" }
    : { title: "Retirer l'accès du widget ?", text: "Le widget cessera de marcher jusqu'à ce qu'il soit réinstallé.", action: "Retirer l'accès" });
  if (!ok) return;
  const session = api.sessionNumber();
  try {
    await api.request("DELETE", `/api/tokens/${encodeURIComponent(token.id)}`);
    if (session !== api.sessionNumber()) return;
    if (shortcuts) widgetsUi.links = null;
    else widgetsUi.copied = false;
    widgetsUi.error = "";
    widgetsUi.message = shortcuts ? "Accès des raccourcis retiré." : "Accès du widget retiré.";
  } catch (error) {
    if (session !== api.sessionNumber()) return;
    widgetsUi.error = error?.message || "Retrait impossible.";
  }
  await refreshTokens();
}

/** Où l'on trouve Scriptable (le lien est écrit ici et non dans index.html : la coquille ne porte aucune adresse externe). */
const SCRIPTABLE_URL = "https://apps.apple.com/app/scriptable/id1405459188";

function renderWidgets(manualText = "") {
  const body = $("#sheet-body");
  body.dataset.id = "widgets";
  const stack = make("div", "stack");
  const note = (parent, text, cls = "group-note") => { const p = make("p", cls, text); parent.appendChild(p); return p; };
  if (widgetsUi.error) note(stack, widgetsUi.error, "group-note error").setAttribute("role", "alert");
  if (widgetsUi.message) note(stack, widgetsUi.message);
  // Android : ni Raccourcis ni Scriptable ; la présence par le Wi-Fi les remplace.
  if (isAndroid(navigator.userAgent)) {
    note(stack, ANDROID_NOTE);
    body.replaceChildren(stack);
    return;
  }
  const info = originInfo(location, widgetsUi.tokens?.public_origin);
  const busy = widgetsUi.busy !== "";
  const loaded = Boolean(widgetsUi.tokens);

  // « Retirer l'accès » : seulement pour ce qui est installé (rien de grisé) ; plusieurs téléphones, une ligne chacun.
  const removeRows = (list, kind) => {
    const mine = myTokens(widgetsUi.tokens, kind);
    if (mine.length === 1) {
      list.appendChild(listRow({ label: "Retirer l'accès", danger: true, chevron: false, onClick: () => revokeToken(mine[0]) }));
    } else if (mine.length > 1) {
      for (const token of mine) {
        const here = token === tokenHere(widgetsUi.tokens, kind);
        const row = make("div", "row has-action");
        row.appendChild(make("span", "row-text", `${token.label}${here ? " (ce téléphone)" : ""} ${sinceText(token.created)}`.trim()));
        const cut = make("button", "row-action", "Retirer l'accès");
        cut.type = "button";
        cut.setAttribute("aria-label", `Retirer l'accès de ${token.label}`);
        cut.disabled = busy;
        cut.addEventListener("click", () => revokeToken(token));
        row.appendChild(cut);
        list.appendChild(row);
      }
    }
  };

  // Raccourcis : « Je pars » et « Je rentre » disent où vous êtes et changent le mode de la maison.
  const shortcuts = make("div", "group");
  shortcuts.appendChild(make("h3", "group-title", "Raccourcis"));
  const shortcutList = make("div", "list");
  shortcutList.appendChild(listRow({
    id: "row-install-shortcuts", label: "Mes raccourcis",
    value: widgetsUi.busy === "shortcuts" ? "Préparation…" : (loaded ? installedValue(widgetsUi.tokens, "mode") : ""),
    onClick: () => { if (!busy && info.usable) installShortcuts(); },
  }));
  removeRows(shortcutList, "mode");
  if (busy || !info.usable) shortcutList.firstChild.setAttribute("aria-disabled", "true");
  shortcuts.appendChild(shortcutList);
  stack.appendChild(shortcuts);
  if (!info.usable) note(stack, info.warning);

  if (widgetsUi.links) {
    const add = make("div", "group");
    add.appendChild(make("h3", "group-title", "Touchez un raccourci, puis « Ajouter le raccourci »"));
    const list = make("div", "list");
    for (const name of SHORTCUT_NAMES) {
      const found = widgetsUi.links.shortcuts.find((x) => x.name === name);
      if (!found) continue;
      const a = make("a", "row");
      a.href = found.url;
      a.append(make("span", "row-text", name), icon("chevron", "ico chev"));
      list.appendChild(a);
    }
    add.appendChild(list);
    note(add, `Liens valables ${Math.round(widgetsUi.links.expiresInS / 60)} minutes. Si rien ne se passe, ouvrez cette page dans Safari : le téléchargement peut échouer dans l'app installée sur l'écran d'accueil.`);
    stack.appendChild(add);
  }

  // Widget Scriptable.
  const widget = make("div", "group");
  widget.appendChild(make("h3", "group-title", "Widget"));
  const widgetList = make("div", "list");
  widgetList.appendChild(listRow({
    id: "row-install-widget", label: "Mon widget",
    value: widgetsUi.busy === "widget" ? "Préparation…" : (loaded ? installedValue(widgetsUi.tokens, "read") : ""),
    onClick: () => { if (!busy && info.usable) installWidget(); },
  }));
  if (busy || !info.usable) widgetList.firstChild.setAttribute("aria-disabled", "true");
  removeRows(widgetList, "read");
  const store = make("a", "row");
  store.href = SCRIPTABLE_URL;
  store.target = "_blank";
  store.rel = "noopener noreferrer";
  store.append(make("span", "row-text", "Installer Scriptable (App Store, gratuit)"), icon("chevron", "ico chev"));
  widgetList.appendChild(store);
  widget.appendChild(widgetList);
  stack.appendChild(widget);
  if (widgetsUi.copied) {
    const steps = make("div", "group");
    steps.appendChild(make("h3", "group-title", "Dans Scriptable"));
    const list = make("div", "list");
    ["Touchez « + ».", "Collez le script copié.", "Nommez le script « Ostal ».", "Ajoutez le widget Scriptable à l'écran d'accueil et choisissez le script Ostal."]
      .forEach((text, i) => list.appendChild(make("div", "row", `${i + 1}. ${text}`)));
    steps.appendChild(list);
    stack.appendChild(steps);
  }
  if (manualText) {
    const area = make("textarea", "widgets-script");
    area.value = manualText;
    area.readOnly = true;
    area.setAttribute("aria-label", "Script Ostal à copier");
    stack.appendChild(area);
    body.replaceChildren(stack);
    area.focus();
    area.select();
    return;
  }
  body.replaceChildren(stack);
}

/** Le toucher d'une notification : `#evenement=<id>` ouvre la fiche de l'événement, `#question=<id>` l'écran
 *  « Est-ce bien vous ? ». */
async function openFromUrl(url) {
  const hash = new URL(url, location.href).hash;
  const question = push.questionFromHash(hash);
  if (question) {
    history.replaceState(null, "", location.pathname);
    selectTab("cameras");
    openQuestion(question);
    return;
  }
  const id = push.eventFromHash(hash);
  if (!id) return;
  history.replaceState(null, "", location.pathname);
  selectTab("cameras");
  try {
    const ev = await api.request("GET", `/api/events/${encodeURIComponent(id)}`);
    if (ev) openEvent(ev);
  } catch (error) {
    if (error?.status === 401) return;
    // Seul un 404 dit que le passage est effacé ; sinon, il est peut-être toujours là.
    if (error?.status === 404) toast("Cet événement n'existe plus.", { error: true });
    else toast(reasonOf(error, "L'événement n'a pas pu être lu."), { error: true, retry: () => openFromUrl(url) });
  }
}

// ---------------------------------------------------------------------------
// Navigation, connexion, démarrage
// ---------------------------------------------------------------------------
/** Revient sur l'onglet Caméras là où il en était : les vignettes, ou la page des événements. */
const renderCameraTab = () => (camPage === "events" ? renderEvents() : renderCameras());
const TITLES = { devices: "Maison", temps: "Températures", cameras: "Caméras" };

// ---------------------------------------------------------------------------
// Le mode de la maison : la pastille de la rangée de titre (sur les quatre vues) ouvre une feuille avec la
// présence en une ligne et les quatre modes ; elle se ferme au choix.
// ---------------------------------------------------------------------------
const modeChip = $("#mode-chip");
/** Le mode que cette app vient de demander (pas de notification pour lui). */
let modeRequested = null;
const modeUi = { open: false, pending: null };

function renderModeChip() {
  const shown = state.loaded && state.hasMode;
  modeChip.hidden = !shown || (roomEdit.active && tab === "devices");
  const lost = Boolean(state.lostAt);
  const auto = Boolean(state.presence?.auto_mode);
  const key = JSON.stringify([shown, state.mode, lost, auto]);
  if (modeChip._key === key) return;
  modeChip._key = key;
  const present = state.mode === "present";
  const named = presence.modeChipLabel(state.mode, auto);
  const pill = make("span", "mode-pill");
  pill.append(modeLabel(state.mode), icon("chevronDown"));
  modeChip.replaceChildren(pill);
  modeChip.className = `mode-chip${present ? " present" : ""}${lost ? " lost" : ""}`;
  modeChip.setAttribute("aria-label", lost ? `${named}. ${LOST_MODE_NOTE}` : `${named}. Changer de mode`);
}

function openModeSheet() {
  if (!state.loaded || !state.hasMode) return;
  closeSheet();
  modeUi.open = true;
  modeUi.pending = null;
  $("#sheet-title").textContent = "Mode de la maison";
  renderModeSheet();
  showSheet();
}

function renderModeSheet() {
  const body = $("#sheet-body");
  const lost = Boolean(state.lostAt);
  // Qui est là, en une ligne ; la liaison perdue et le mode automatique s'expliquent en dessous.
  const people = presence.presenceLine(state.presence);
  const card = presence.presenceCard(state.presence, state.mode);
  const lines = [people, card?.note, state.presence?.auto_mode ? "Le mode suit la présence des téléphones." : "", lost ? LOST_MODE_NOTE : ""].filter(Boolean);
  // Appelée à chaque changement de la maison : on ne refait la feuille que si elle change (le focus reste en place).
  const key = JSON.stringify([state.mode, lost, modeUi.pending, lines]);
  if (body.dataset.id === "mode" && body._modeKey === key) return;
  body._modeKey = key;
  body.dataset.id = "mode";
  const stack = make("div");
  if (lines.length) stack.appendChild(make("p", "mode-presence", lines.join(" · ")));
  const list = make("div", "list mode-list");
  list.setAttribute("role", "group");
  list.setAttribute("aria-label", "Mode de la maison");
  for (const m of MODES) {
    const active = m.id === state.mode;
    const row = make("button", `row ${m.id === "present" ? "present" : "away"}`);
    row.type = "button";
    row.dataset.mode = m.id;
    row.setAttribute("aria-pressed", String(active));
    row.disabled = lost || modeUi.pending !== null;
    const pic = make("span", "ico");
    pic.innerHTML = modeIcon(m.id);
    const text = make("span", "row-text");
    text.appendChild(make("span", "", m.label));
    // Sous chaque mode, avant de le choisir : quand il sert, puis son effet sur les caméras (jumelle de `HomeMode::effect`).
    text.append(make("span", "mode-effect", whenToUse(m.id)), make("span", "mode-effect", effect(m.id)));
    row.append(pic, text);
    if (modeUi.pending === m.id) { const spin = make("span", "spin"); spin.setAttribute("aria-hidden", "true"); row.appendChild(spin); }
    else if (active) row.appendChild(icon("check", "ico check"));
    row.addEventListener("click", () => chooseMode(m.id));
    list.appendChild(row);
  }
  stack.append(list, make("p", "group-note", CAMERA_WORDS_NOTE));
  body.replaceChildren(stack);
}

/** Demande le changement au serveur. La rangée choisie porte un indicateur le temps de la réponse ; la
 *  feuille se ferme dès que le serveur a confirmé (2 touchers, pas 3). */
async function chooseMode(id) {
  if (modeUi.pending || state.lostAt) return;
  if (id === state.mode) { closeSheet(); return; }
  modeRequested = id;
  modeUi.pending = id;
  renderModeSheet();
  try {
    const result = await api.request("PUT", "/api/mode", { mode: id, source: { kind: "web" } });
    if (isMode(result?.mode)) { state.mode = result.mode; scheduleRender(true); }
    modeUi.pending = null;
    if (modeUi.open) closeSheet();
    return;
  } catch (error) {
    modeRequested = null;
    const text = error?.status === 0 ? "Mode non changé : plus de connexion à la maison." : reasonOf(error, "Le mode n'a pas pu être changé.");
    toast(text, { error: true, retry: () => chooseMode(id) });
  }
  modeUi.pending = null;
  if (modeUi.open) renderModeSheet();
}

modeChip.addEventListener("click", openModeSheet);
$("#settings-open").addEventListener("click", openSettings);

// ---- La ligne d'alerte (44 pt), sous la rangée de titre -------------------------------------------------

/** Une seule ligne, jamais deux : « Plus de connexion à la maison · Réessayer » (liaison perdue après un
 *  premier état, sur toutes les vues), sinon, sur Maison, « Garage ne répond plus · Voir › » ou
 *  « 2 appareils ne répondent plus ». Tout va bien : rien. */
function patchAlert() {
  const slot = $("#alert-slot");
  const lost = state.loaded && Boolean(state.lostAt);
  const alert = lost || !state.loaded ? null
    : tab === "devices" ? (roomEdit.active ? null : alertLine(state.devices, state.plan))
      : tab === "cameras" && camPage === "list" ? cameraAlertNow() : null;
  const retrying = lost && state.connection === "connecting";
  const key = JSON.stringify([lost, retrying, alert?.text ?? null, alert?.ids[0] ?? null, alert ? tab : null]);
  slot.hidden = !lost && !alert;
  if (slot._key === key) return;
  slot._key = key;
  if (lost) {
    const line = make("div", "alert-line");
    line.setAttribute("role", "status");
    const retry = make("button", "alert-action", retrying ? "Nouvelle tentative…" : "Réessayer");
    retry.type = "button";
    retry.disabled = retrying;
    retry.addEventListener("click", retryConnection);
    line.append(make("span", "alert-text", api.LOST_TITLE), retry);
    slot.replaceChildren(line);
  } else if (alert?.info) {
    // Une information, sans suite à donner : « Vidéo non prise en charge · iOS 17 requis ».
    const line = make("div", "alert-line");
    line.setAttribute("role", "status");
    line.append(icon("alert"), make("span", "alert-text", alert.text));
    slot.replaceChildren(line);
  } else if (alert) {
    const line = make("button", "alert-line");
    line.type = "button";
    line.setAttribute("aria-label", `${alert.text}. Voir`);
    line.append(icon("alert"), make("span", "alert-text", alert.text), make("span", "alert-action", "Voir ›"));
    line.addEventListener("click", () => {
      if (alert.onActivate) alert.onActivate();
      else if (alert.ids.length === 1) openDetail(alert.ids[0]);
      else document.querySelector(".room.alert")?.scrollIntoView({ block: "center", behavior: "smooth" });
    });
    slot.replaceChildren(line);
  } else slot.replaceChildren();
}

function retryConnection() {
  state.connection = "connecting";
  patchAlert();
  events?.restart();
}

// ---- Avant le premier état : squelettes pendant 3 s, puis « Plus de connexion à la maison » ------------

let coldTimer = null;

/** Le même rendu pour les quatre vues (Températures, Caméras et Plan n'écrivent plus « Chargement… »). */
function renderUnloaded() {
  const phase = api.coldStartPhase(state.loaded, state.startedAt);
  const key = `unloaded:${phase}`;
  if (view._tab === key) return;
  stopTemps();
  stopPlan();
  stopPlayers();
  view._tab = key;
  view.replaceChildren();
  view.setAttribute("aria-busy", String(phase === "skeleton"));
  if (phase === "skeleton") {
    view.setAttribute("aria-label", "Chargement de la maison");
    // Quatre bandes pleine largeur de 89 (planche Mob-Liaison-perdue : un titre de 44 et une rangée de 45), deux barres carrées, sans animation.
    for (const rows of [1, 1, 1, 1]) {
      const skel = make("div", "skel");
      skel.setAttribute("aria-hidden", "true");
      const band = make("div", "skel-band");
      band.appendChild(make("i"));
      skel.appendChild(band);
      for (let r = 0; r < rows; r++) {
        const row = make("div", "skel-row");
        row.appendChild(make("i"));
        skel.appendChild(row);
      }
      view.appendChild(skel);
    }
    return;
  }
  view.removeAttribute("aria-label");
  const cold = make("div", "cold");
  cold.setAttribute("role", "status");
  const retry = make("button", "primary", "Réessayer");
  retry.type = "button";
  retry.addEventListener("click", retryConnection);
  cold.append(make("h2", "", api.LOST_TITLE), make("p", "", api.houseHint()), retry);
  view.appendChild(cold);
}

function render() {
  renderModeChip();
  patchAlert();
  patchRequests();
  if (modeUi.open && !modeUi.pending) renderModeSheet();
  if (settingsUi.open && settingsUi.page === "rules") renderRules();
  if (camSheet.id) renderCameraSheet();
  if (!state.loaded) { renderUnloaded(); return; }
  view.removeAttribute("aria-busy");
  view.removeAttribute("aria-label");
  if (tab === "devices" && vueUi.vue === "plan" && !roomEdit.active) {
    structureDirty = false;
    renderPlan();
  } else if (tab === "devices") renderDevices();
  else if (tab === "temps") {
    structureDirty = false;
    renderTemps();
  } else if (tab === "cameras" && camPage === "events") {
    structureDirty = false;
    if (view._tab !== "events") renderEvents();
  } else if (tab === "cameras") {
    const signature = camSignature();
    if (fullCam && structureDirty && view._camSignature !== signature) {
      // En plein écran, le changement d'une autre caméra attend la sortie ; seule la disparition
      // ou la panne de la caméra affichée fait sortir tout de suite.
      structureDirty = false;
      const shown = state.cameras.find((c) => c.id === fullCam.id);
      if (!shown || shown.status?.state !== "online" || cameraOff(shown, state.mode)) { exitFull(); renderCameras(); view._camSignature = signature; camsDirty = false; }
      else camsDirty = true;
    } else if (view._tab !== "cameras" || (structureDirty && view._camSignature !== signature)) { structureDirty = false; exitFull(); renderCameras(); view._camSignature = signature; camsDirty = false; }
    else structureDirty = false;
  }
}

// ---- Les onglets : chacun garde son défilement ; un second toucher sur l'actif remonte en haut -----------

const scrollOf = new Map();
const reducedMotion = () => window.matchMedia?.("(prefers-reduced-motion: reduce)").matches === true;

/** Le grand titre se replie en titre de 17 pt au défilement. La rangée garde sa hauteur : rien ne bouge
 *  quand le titre change ; deux seuils (24 et 8 pt) évitent tout clignotement au bord. */
function updateTitleFold() {
  const bar = $("#topbar");
  if (bar.classList.contains("sub")) return; // une page à retour (Événements) garde son grand titre
  const folded = bar.classList.contains("collapsed");
  if (!folded && window.scrollY > 24) bar.classList.add("collapsed");
  else if (folded && window.scrollY < 8) bar.classList.remove("collapsed");
}
window.addEventListener("scroll", updateTitleFold, { passive: true });

function selectTab(name) {
  // Sur Maison, la vue peut être la Liste (« devices ») ou le Plan (« plan »).
  if (tab === name && (view._tab === name || (name === "devices" && view._tab === "plan"))) {
    window.scrollTo({ top: 0, behavior: reducedMotion() ? "auto" : "smooth" });
    return;
  }
  if (tab !== name) scrollOf.set(tab, window.scrollY);
  if (name !== "devices" && roomEdit.active) { roomEdit.active = false; roomEdit.drag = null; }
  tab = name;
  if (name !== "cameras") { exitFull(); stopPlayers(); }
  if (name !== "temps") stopTemps();
  if (name !== "devices") stopPlan();
  if (name !== "devices" && sheetEl.classList.contains("panel")) closeSheet(); // la fiche en panneau est celle de Maison
  camPage = "list";
  syncHeader();
  syncHeaderButtons();
  syncMaisonBar();
  document.querySelectorAll("#tabs [data-tab]").forEach((a) => {
    if (a.dataset.tab === name) a.setAttribute("aria-current", "page"); else a.removeAttribute("aria-current");
  });
  view._tab = null;
  structureDirty = true;
  window.scrollTo(0, 0);
  render();
  const back = scrollOf.get(name);
  if (back) window.scrollTo(0, back);
  updateTitleFold();
}

/** Le message d'erreur sous le mot de passe (avec son icône), ou rien. */
function setLoginError(text) {
  $("#login-error").hidden = !text;
  $("#login-error-text").textContent = text ?? "";
  $("#login-password").setAttribute("aria-invalid", text ? "true" : "false");
}

/** `info` : une information qui prend la place de la phrase d'accueil (« Session expirée »). */
function showLogin(message, info = false) {
  events?.close();
  events = null;
  clearTimeout(coldTimer);
  confirmDone?.(false);
  closeSheet();
  exitFull();
  stopPlayers();
  stopTemps();
  stopPlan();
  document.querySelector(".toast")?.remove();
  $("#login").hidden = false;
  $("#app").hidden = true;
  $("#topbar").hidden = true;
  $("#tabs").hidden = true;
  $("#maison-bar").hidden = true;
  $("#alert-slot").hidden = true;
  $("#alert-slot")._key = null;
  $("#login-info").hidden = !(info && message);
  $("#login-info-text").textContent = info ? (message ?? "") : "";
  setLoginError(info ? "" : message);
  state.devices.clear();
  state.loaded = false;
  state.updatedAt = null;
  state.lostAt = null;
  state.startedAt = null;
  state.tokens = null;
  state.rules = null; // les adresses des webhooks qu'un administrateur a reçues ne restent pas pour le compte suivant
  state.ruleRuns = [];
  state.admin = true;
  clearTimeout(facesTimer);
  Object.assign(facesUi, { open: false, status: null, groups: null, loaded: false, error: "", busy: false, menu: null, adding: false, form: null });
  faceNames = {};
  faceThumbs.clear();
  orders.clear();
  stopPresence();
  stopRequests();
  Object.assign(pick, { asked: false, busy: false, phones: null, choice: "", error: "" });
  Object.assign(pushUi, { mine: null, status: null, message: "", error: "" });
  Object.assign(connUi, { list: null, error: "" });
  Object.assign(extUi, { list: null, error: "", page: null });
  Object.assign(widgetsUi, { tokens: null, links: null, busy: "", message: "", error: "", copied: false });
  modeChip._key = null;
  historyCache.clear();
}

function start() {
  $("#login").hidden = true;
  $("#app").hidden = false;
  $("#topbar").hidden = false;
  $("#tabs").hidden = false;
  mountIcons();
  state.startedAt = Date.now();
  clearTimeout(coldTimer);
  coldTimer = setTimeout(() => scheduleRender(false), api.COLD_START_MS + 50); // 3 s sans premier état : « Plus de connexion à la maison »
  selectTab(tab);
  events = api.connectEvents({
    onHello: (hello) => { state.serverVersion = typeof hello.server_version === "string" ? hello.server_version : ""; refreshSettingsRoot(); loadRights(); },
    onSnapshot: applySnapshot,
    onEvent: applyEvent,
    onStatus: (s) => {
      state.connection = s;
      // La liaison perdue après avoir été établie : la ligne d'alerte reste, sans clignoter à chaque nouvel essai.
      if (s === "connected") state.lostAt = null;
      else if (s === "lost" && state.loaded && !state.lostAt) state.lostAt = Date.now();
      scheduleRender(false);
    },
  });
  loadTokens();
  startPresence();
  startRequests();
  maybeAskPhone();
  // Ouverte depuis une notification (`/app/#evenement=…`) : la fiche de l'événement. Une ancienne adresse de
  // l'onglet Plan (`#plan`) ouvre Maison › Plan.
  if (isPlanHash(location.hash)) openPlanFromHash();
  else if (location.hash) openFromUrl(location.href);
  syncPush();
}

/** Les droits de ce compte, relus à chaque liaison (le serveur la coupe quand le rôle change) et après un refus. */
let rightsAsked = null; // la session dont les droits sont en train d'être lus
async function loadRights() {
  const session = api.sessionNumber();
  if (rightsAsked === session || !api.hasToken()) return;
  rightsAsked = session;
  const admin = await api.loadAdmin(state.admin);
  if (rightsAsked === session) rightsAsked = null;
  if (session !== api.sessionNumber() || admin === state.admin) return;
  state.admin = admin;
  if (!admin && facesUi.open) goPage("root");
  if (pushUi.open) renderPush();
  if (eventSheet) renderEventFaces();
  refreshSettingsRoot();
}

/** Les accès (raccourcis et widget) : la valeur de la rangée « Raccourcis et widget » de Réglages. Un
 *  serveur plus ancien ou injoignable : pas de valeur. */
async function loadTokens() {
  const session = api.sessionNumber();
  try {
    const view = await api.request("GET", "/api/tokens");
    if (session !== api.sessionNumber()) return;
    state.tokens = view;
    api.rememberPublicOrigin(state.tokens?.public_origin);
  } catch {
    if (session !== api.sessionNumber()) return;
    state.tokens = null;
  }
  scheduleRender(false);
}

function loginMessage(error) {
  switch (error.code) {
    case "invalid_credentials": return "Identifiant ou mot de passe incorrect.";
    case "too_many_attempts": return `Trop d'essais. Réessayez dans ${error.retryAfter ?? 30} s.`;
    case "version_incompatible": return "Le serveur et l'app ne parlent pas la même version. Mettez le serveur à jour.";
    case "timeout":
    case "network": return `${api.LOST_TITLE}. ${api.houseHint()}`;
    default: return "Connexion impossible.";
  }
}

$("#login-form").addEventListener("submit", async (event) => {
  event.preventDefault();
  const formEl = event.currentTarget;
  const form = new FormData(formEl);
  const submit = formEl.querySelector("button[type=submit]");
  if (submit.disabled) return; // pas de double envoi
  submit.disabled = true;
  // Dès la première tentative, « Session expirée » s'efface : c'est le résultat de cette tentative (ou
  // rien) qui s'affiche, jamais les deux messages ensemble.
  $("#login-info").hidden = true;
  setLoginError("");
  try {
    await api.login(String(form.get("username")), String(form.get("password")));
    formEl.reset();
    setLoginError("");
    submit.disabled = false;
    start();
  } catch (error) {
    console.error(error);
    setLoginError(loginMessage(error));
    if (error.code === "invalid_credentials") { formEl.elements.password.value = ""; formEl.elements.password.focus(); }
  } finally {
    submit.disabled = false;
  }
});

api.onForbidden(() => loadRights());
api.onUnauthorized(() => showLogin("Session expirée : reconnectez-vous.", true));

$("#tabs").addEventListener("click", (event) => {
  const a = event.target.closest("[data-tab]");
  if (!a) return;
  event.preventDefault();
  selectTab(a.dataset.tab);
});
$("#sheet-close").addEventListener("click", closeSheet);
$("#sheet-back").addEventListener("click", backPage);
$("#pick-confirm").addEventListener("click", confirmPhonePick);
$("#pick-cancel").addEventListener("click", closePhonePick);
$("#sheet-backdrop").addEventListener("click", closeSheet);
document.addEventListener("keydown", (e) => {
  if (confirmDone) {
    // La confirmation est au premier plan : Échap l'annule, Tab reste entre ses deux boutons.
    if (e.key === "Escape") { e.preventDefault(); confirmDone(false); }
    else if (e.key === "Tab") {
      const first = $("#confirm-cancel");
      const last = $("#confirm-ok");
      if (e.shiftKey && document.activeElement === first) { e.preventDefault(); last.focus(); }
      else if (!e.shiftKey && document.activeElement === last) { e.preventDefault(); first.focus(); }
    }
    return;
  }
  if (e.key === "Escape" && fullCam?.mode === "css") { exitFull(); return; }
  if ($("#sheet").hidden) return;
  if (e.key === "Escape") { closeSheet(); return; }
  if (e.key !== "Tab" || sheetEl.classList.contains("panel")) return; // le panneau de bureau n'est pas modal : Tab en sort
  const focusable = [...$("#sheet").querySelectorAll("button, summary, [href], input, [tabindex]:not([tabindex='-1'])")].filter((n) => !n.disabled && n.offsetParent !== null);
  if (!focusable.length) return;
  const first = focusable[0];
  const last = focusable[focusable.length - 1];
  if (e.shiftKey && (document.activeElement === first || document.activeElement === $("#sheet"))) { e.preventDefault(); last.focus(); }
  else if (!e.shiftKey && document.activeElement === last) { e.preventDefault(); first.focus(); }
});

// Maison : toucher une rangée ou une pastille de capteur ouvre la fiche ; les contrôles à droite (interrupteur,
// flèche du volet) commandent, chacun par son propre écouteur (voir `rowElement`). Plus d'appui long.
view.addEventListener("click", (e) => {
  const trouble = e.target.closest("[data-trouble]");
  if (trouble && !fullCam) { openCameraSheet(trouble.dataset.trouble); return; }
  const cam = e.target.closest(".cam");
  if (cam) {
    if (fullCam) { if (e.target.closest(".cam-fs")) exitFull(); } else if (cam.classList.contains("ok")) enterFull(cam.dataset.camera);
    return;
  }
  const open = e.target.closest("[data-open]");
  if (open) { e.preventDefault(); openDetail(open.dataset.open); return; }
  const goto = e.target.closest("[data-goto]");
  if (goto) { e.preventDefault(); selectTab(goto.dataset.goto); }
});

// Réveil de l'appareil : après plus de 15 s cachée, la connexion est probablement morte sans
// que le navigateur le sache ; on repart d'une connexion neuve. Les caméras s'arrêtent tant que
// la page est cachée et reprennent au retour.
let hiddenAt = null;
function wake() {
  if (!api.hasToken()) return;
  events?.restart();
  loadPresence();
  loadWeather();
  loadRequests();
  if (tab === "cameras") renderCameraTab();
}
document.addEventListener("visibilitychange", () => {
  if (document.hidden) {
    hiddenAt = Date.now();
    exitFull();
    stopPlayers();
  } else if (hiddenAt !== null) {
    const away = Date.now() - hiddenAt;
    hiddenAt = null;
    if (away > 15_000) wake();
    else {
      events?.reconnectNow();
      loadRequests();
      if (tab === "cameras") renderCameraTab();
    }
  }
});
window.addEventListener("pageshow", (e) => { if (e.persisted) wake(); });
window.addEventListener("online", () => { if (!document.hidden) wake(); });
setInterval(() => { if (tab === "devices" && !document.hidden) scheduleRender(false); }, 30_000);

if ("serviceWorker" in navigator) {
  // Une nouvelle version s'installe à côté, avec sa copie entière. Elle ne prend la main qu'une fois cette page
  // chargée : une page ne mélange jamais deux versions (sw.js).
  const loaded = new Promise((resolve) => { if (document.readyState === "complete") resolve(); else window.addEventListener("load", resolve, { once: true }); });
  const takeOver = (registration) => loaded.then(() => registration.waiting?.postMessage({ type: "take-over" }));
  navigator.serviceWorker.register("sw.js", { scope: "/app/" }).then((registration) => {
    takeOver(registration);
    registration.addEventListener("updatefound", () => {
      registration.installing?.addEventListener("statechange", () => takeOver(registration));
    });
  }).catch(() => {});
  // Prête dans les 10 s de l'ouverture, avant tout geste : la page se recharge avec elle. Sinon, à la prochaine ouverture.
  let still = Boolean(navigator.serviceWorker.controller) && !location.hash;
  for (const type of ["pointerdown", "keydown"]) window.addEventListener(type, () => { still = false; }, { once: true, capture: true });
  navigator.serviceWorker.addEventListener("controllerchange", () => {
    if (still && !location.hash && performance.now() < 10_000) location.reload();
    still = false;
  });
  // Le toucher d'une notification alors que l'app est déjà ouverte (voir sw.js).
  navigator.serviceWorker.addEventListener("message", (e) => {
    if (e.data?.type === "open" && typeof e.data.url === "string" && api.hasToken()) openFromUrl(e.data.url);
  });
}

mountIcons(); // les pictogrammes de l'écran de connexion (l'erreur, l'information)
if (api.hasToken()) start();
else showLogin();
$("#boot")?.remove(); // l'app s'est lancée : le message de secours de index.html n'a plus lieu d'être
