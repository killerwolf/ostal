// Accès au serveur : même origine (pas de CORS), mêmes routes que le client de bureau.
// Le jeton (jamais le mot de passe) est gardé dans le stockage local de l'app, comme le client
// natif garde le sien dans connexion.json : il est révocable (POST /api/logout) et expire côté
// serveur. Il ne part jamais dans une URL : en-tête Authorization pour le REST, sous-protocole
// WebSocket pour le temps réel (un navigateur ne peut pas poser d'en-tête sur un WebSocket).
import { describeInstallation } from "./connections.js";

// 4 : le login dit quelle connexion se présente (« Mes connexions »). Un serveur d'avant la
// version 4 refuse alors de se connecter : l'app web et le serveur sortent ensemble.
export const PROTOCOL_VERSION = 4;
const KEY = "ostal.session";
const SUBPROTOCOL = "ostal.v1";

// Avant le renommage en Ostal, les clés du stockage local commençaient par « matter-home. » :
// la valeur est déplacée (pas copiée) sous la nouvelle clé, pour qu'une déconnexion ne laisse
// pas l'ancien jeton derrière elle.
export function adoptLegacyKey(key, legacyKey) {
  try {
    const old = localStorage.getItem(legacyKey);
    if (old === null) return;
    if (localStorage.getItem(key) === null) localStorage.setItem(key, old);
    localStorage.removeItem(legacyKey);
  } catch { /* stockage refusé : rien à reprendre */ }
}
adoptLegacyKey(KEY, "matter-home.session");

let token = null;
let accountName = "";
try {
  const saved = JSON.parse(localStorage.getItem(KEY) || "null");
  token = saved?.token ?? null;
  accountName = token && typeof saved?.account === "string" ? saved.account : "";
} catch { token = null; }

export const hasToken = () => token !== null;

/** L'identifiant du compte ouvert sur cet appareil (celui tapé à la connexion), « » s'il n'est pas
 *  connu (session ouverte avant cette version). Le serveur ne le renvoie pas : il reste ici. */
export const account = () => accountName;

let sessions = 0;
/** Le numéro de la session ouverte ici : il change à chaque connexion et déconnexion. Une réponse demandée par une
 *  session ne vaut plus pour la suivante. */
export const sessionNumber = () => sessions;

function save(value, account = "") {
  sessions += 1;
  token = value;
  accountName = value ? account : "";
  try {
    if (value) localStorage.setItem(KEY, JSON.stringify({ token: value, account }));
    else localStorage.removeItem(KEY);
  } catch { /* stockage refusé : la session ne survivra pas à la fermeture */ }
}

/** Quand le serveur ne répond pas : la phrase d'une erreur réseau, suivie du conseil de `houseHint`. */
export const HOUSE_SILENT = "La maison ne répond pas.";
/** Le conseil selon l'endroit d'où l'on joint la maison. « Tailscale » n'est jamais écrit dans l'app web
 *  (lexique) : on dit « l'accès à distance ». */
export const HOUSE_HINT = "Vérifiez que cet appareil a du réseau et que l'accès à distance y est activé. Sinon, le Mac serveur est peut-être éteint ou en veille.";
export const HOUSE_HINT_LOCAL = "Le Mac serveur est éteint, en veille, ou n'est plus sur le Wi-Fi de la maison.";
export const HOUSE_HINT_OFFLINE = "Cet appareil n'a pas de réseau : vérifiez le Wi-Fi ou les données mobiles.";

/** Le titre validé (lexique du 28/11/2026) pour la liaison perdue : l'écran du démarrage à froid, la ligne
 *  d'alerte et l'écran de connexion le reprennent tel quel. */
export const LOST_TITLE = "Plus de connexion à la maison";

/** Démarrage à froid : tant que le premier état n'est pas arrivé, des squelettes pendant 3 s ; passé ce
 *  délai, l'écran « Plus de connexion à la maison » (la reprise automatique continue derrière). */
export const COLD_START_MS = 3000;

/** « ready » : le premier état est là ; « skeleton » : on attend depuis moins de 3 s ; « failed » : plus de 3 s. */
export function coldStartPhase(loaded, startedAt, now = Date.now(), delay = COLD_START_MS) {
  if (loaded) return "ready";
  return startedAt != null && now - startedAt < delay ? "skeleton" : "failed";
}

const PUBLIC_HOST_KEY = "ostal.public-host";
let knownPublicHost = "";

/** Retient l'adresse publique du serveur (`https://nom`, donnée par `GET /api/tokens`) : par ce nom
 *  on joint la maison de loin, et la piste d'une panne est l'accès à distance, pas le Wi-Fi de la maison.
 *  Gardée dans le navigateur pour le jour où le serveur ne répond plus. */
export function rememberPublicOrigin(origin) {
  const host = /^https:\/\/([a-z0-9.-]+)$/i.exec(String(origin ?? ""))?.[1]?.toLowerCase() ?? "";
  knownPublicHost = host;
  try {
    if (host) localStorage.setItem(PUBLIC_HOST_KEY, host);
    else localStorage.removeItem(PUBLIC_HOST_KEY);
  } catch { /* stockage refusé : l'indice reste celui de cette page */ }
}

function publicHost() {
  if (knownPublicHost) return knownPublicHost;
  try { return localStorage.getItem(PUBLIC_HOST_KEY) ?? ""; } catch { return ""; }
}

/** Le conseil quand la maison ne répond pas. Sans réseau du tout (`online` faux), c'est cet appareil. Par
 *  une adresse d'accès à distance (`.ts.net`, 100.64.0.0/10, ou l'adresse publique réglée sur le serveur),
 *  c'est d'abord le réseau de cet appareil et l'accès à distance. Sinon (adresse du réseau local, `.local`),
 *  c'est le Mac et le Wi-Fi de la maison. */
export function houseHint(hostname = globalThis.location?.hostname ?? "", online = globalThis.navigator?.onLine !== false) {
  if (!online) return HOUSE_HINT_OFFLINE;
  const host = String(hostname).toLowerCase();
  const m = /^100\.(\d+)\.\d+\.\d+$/.exec(host);
  const known = publicHost();
  const remote = host.endsWith(".ts.net")
    || (m !== null && Number(m[1]) >= 64 && Number(m[1]) <= 127)
    || (known !== "" && (host === known || host.endsWith(`.${known}`)));
  return remote ? HOUSE_HINT : HOUSE_HINT_LOCAL;
}

export class ApiError extends Error {
  constructor(status, code, detail, retryAfter, hint) {
    super(hint ? `${detail} ${hint}` : detail || code);
    this.hint = hint;
    this.status = status;
    this.code = code;
    this.detail = detail;
    this.retryAfter = retryAfter;
  }
}

const unauthorizedListeners = new Set();
export const onUnauthorized = (fn) => unauthorizedListeners.add(fn);

const forbiddenListeners = new Set();
/** Un refus du serveur (403) : le compte est peut-être devenu membre, l'app relit ses droits. */
export const onForbidden = (fn) => forbiddenListeners.add(fn);

/** Ce compte est-il administrateur ? (`GET /api/me`.) Un serveur d'avant les droits n'a pas la route : tout y est
 *  permis. Sans réponse, un second essai peu après, puis `known` reste vrai : c'est le serveur qui décide de toute façon. */
export async function loadAdmin(known, get = (path) => request("GET", path), wait = () => new Promise((done) => setTimeout(done, 5000)), session = sessionNumber) {
  const mine = session();
  for (let left = 2; ; ) {
    try { return (await get("/api/me")).admin !== false; }
    catch (error) {
      if (error?.status === 404) return true;
      left -= 1;
      // Seulement une coupure ou une panne du serveur, et jamais au nom d'une autre session.
      if (!left || (error?.status > 0 && error.status < 500)) return known;
      await wait();
      if (session() !== mine) return known;
    }
  }
}

/** Le délai d'une requête (réponse lue en entier) : sur un réseau figé, `fetch` attendrait des minutes.
 *  Une route que le Mac met longtemps à servir donne le sien (`{ timeout }`). */
export const REQUEST_TIMEOUT_MS = 30_000;

/** `fetch` avec le jeton et un délai ; `read` lit la réponse, dans ce même délai. Le statut 0 dit « pas de
 *  réponse » : « network » (la connexion a échoué) ou « timeout » (rien n'est venu à temps). */
async function exchange(path, init, timeout, read) {
  const abort = new AbortController();
  const timer = setTimeout(() => abort.abort(), timeout);
  const silent = () => new ApiError(0, abort.signal.aborted ? "timeout" : "network", HOUSE_SILENT, undefined, houseHint());
  const headers = { ...init.headers };
  const session = sessions;
  if (token) headers.Authorization = `Bearer ${token}`;
  try {
    let response;
    try {
      response = await fetch(path, { ...init, headers, cache: "no-store", credentials: "omit", signal: abort.signal });
    } catch {
      throw silent();
    }
    const result = response.ok ? await read(response) : await response.json().catch(() => ({}));
    if (abort.signal.aborted) throw silent(); // coupée pendant la lecture : jamais une réponse à moitié
    if (response.ok) return result;
    const error = result?.error ?? {};
    // Le refus tardif d'une session fermée ne ferme pas la suivante.
    if (response.status === 401 && path !== "/api/login" && session === sessions) {
      save(null);
      unauthorizedListeners.forEach((fn) => fn());
    }
    if (response.status === 403) forbiddenListeners.forEach((fn) => fn());
    throw new ApiError(response.status, error.code ?? "unknown", error.detail, error.retry_after_s);
  } finally {
    clearTimeout(timer);
  }
}

export function request(method, path, body, { timeout = REQUEST_TIMEOUT_MS } = {}) {
  const init = { method, headers: {} };
  if (body !== undefined) {
    init.headers["Content-Type"] = "application/json";
    init.body = JSON.stringify(body);
  }
  return exchange(path, init, timeout, (response) => (response.status === 204 ? null : response.json().catch(() => null)));
}

/**
 * Une ressource binaire (l'image fixe d'une caméra) : même en-tête `Authorization` que le reste,
 * jamais le jeton dans l'URL. Rend un `Blob`.
 */
export function requestBlob(path, { timeout = REQUEST_TIMEOUT_MS } = {}) {
  return exchange(path, { method: "GET" }, timeout, async (response) => {
    try { return await response.blob(); } catch { throw new ApiError(0, "network", HOUSE_SILENT, undefined, houseHint()); }
  });
}

export async function login(username, password) {
  const result = await request("POST", "/api/login", {
    username, password, protocol_version: PROTOCOL_VERSION, installation: describeInstallation(),
  });
  save(result.token, String(username).trim());
}

/** Se déconnecte. `false` : le serveur ne l'a pas enregistré (injoignable, disque plein, ou session déjà
 *  expirée : il enverrait encore des notifications à cet appareil). */
export async function logout() {
  let done = true;
  try { await request("POST", "/api/logout"); } catch { done = false; }
  save(null);
  return done;
}

/**
 * Un WebSocket qui se ferme avant d'avoir rien reçu peut avoir été refusé (jeton expiré ou
 * révoqué : le navigateur ne donne pas le statut HTTP). Une petite route qui exige le jeton le
 * dit : un 401 efface le jeton et renvoie à l'écran de connexion (`onUnauthorized`).
 */
export async function checkSession() {
  try { await request("GET", "/api/cameras", undefined, { timeout: FIRST_STATE_MS }); } catch { /* réseau : on réessaiera */ }
  return hasToken();
}

const wsUrl = (path) => `${location.protocol === "https:" ? "wss:" : "ws:"}//${location.host}${path}`;

/** WebSocket authentifié par sous-protocole (jamais d'URL avec le jeton). */
export function openSocket(path) {
  if (!token) throw new ApiError(401, "unauthorized", "Pas de session.");
  const socket = new WebSocket(wsUrl(path), [SUBPROTOCOL, `bearer.${token}`]);
  socket.binaryType = "arraybuffer";
  return socket;
}

/** Le serveur donne un signe de vie toutes les 20 s (`alive=1`) : sans rien pendant 45 s, la liaison est
 *  figée (Mac endormi, réseau qui perd tout), même si le navigateur la croit ouverte. */
export const SILENCE_MS = 45_000;
/** Une connexion qui n'a pas donné le premier état après ce délai est abandonnée, et reprise. Le délai double à
 *  chaque échec, jusqu'à `FIRST_STATE_MAX_MS` : une liaison lente finit par passer. */
export const FIRST_STATE_MS = 10_000;
const FIRST_STATE_MAX_MS = 40_000;
const WATCH_EVERY_MS = 1000;

/** L'heure du serveur, d'après son dernier état complet (l'horloge du téléphone peut être fausse). */
let serverOffset = 0;
/** Le décalage n'est pas assez sûr : il est mesuré avant le prochain ordre (`measureClock`). */
let clockUnsure = true;
export const serverNow = () => Date.now() / 1000 + serverOffset;

/** Au-delà, une réponse est trop lente pour dire l'heure du serveur. */
const CLOCK_SURE_S = 3;

/**
 * Apprend l'heure du serveur : `time`, écrite entre `asked` (notre question, ms) et maintenant. Le vrai décalage est
 * entre `low` (écrite à l'instant) et `high` (écrite dès la question, puis restée en route). On retient `low` : jamais
 * trop grand, donc jamais un ordre périmé accepté. Une réponse lente ne remplace pas une mesure sûre qu'elle confirme.
 */
function learnClock(time, asked) {
  if (!Number.isFinite(time)) return;
  const low = time - Date.now() / 1000;
  const high = time - asked / 1000;
  const sure = high >= low && high - low <= CLOCK_SURE_S;
  if (!sure && !clockUnsure && serverOffset >= low && serverOffset <= high) return;
  serverOffset = low;
  clockUnsure = !sure;
}

/** Demande l'heure au serveur, tout de suite. Une erreur : la maison ne répond pas. */
async function measureClock() {
  const asked = Date.now();
  let time;
  try { time = (await request("GET", "/api/version", undefined, { timeout: 5000 }))?.server_time; }
  catch (error) { if (error?.status === 0) throw error; }
  if (Number.isFinite(time)) learnClock(time, asked);
  else clockUnsure = false; // un serveur plus ancien ne la dit pas : on garde ce qu'on sait
}

/**
 * Flux d'événements : `hello` (versions, rendu à `onHello`), `snapshot` puis `event`. L'état annoncé à `onStatus` est
 * « connecting », « connected » ou « lost » (la liaison est perdue ou muette ; elle reprend toute seule). Se reconnecte
 * tout seul (attente croissante) ; un trou de `seq` rouvre la connexion, comme le client de bureau.
 */
export function connectEvents({ onSnapshot, onEvent, onStatus, onHello = () => {} }) {
  let socket = null;
  let seq = 0;
  let delay = 1000;
  let patience = FIRST_STATE_MS;
  let closed = false;
  let timer = null;
  let watch = null;

  /** Oublie la connexion en cours : ce qu'elle dirait encore ne compte plus (sa fermeture non plus, qui peut
   *  prendre une minute sur un réseau figé). */
  const drop = () => {
    clearInterval(watch);
    if (!socket) return;
    const old = socket;
    socket = null;
    old._replaced = true;
    old.onmessage = null;
    old.close();
  };
  const retryLater = () => {
    clearTimeout(timer);
    timer = setTimeout(open, delay);
    delay = Math.min(delay * 2, 15000);
  };

  function open() {
    if (closed || !token) return;
    onStatus("connecting");
    let gotSnapshot = false;
    let beats = false; // ce serveur donne un signe de vie (un serveur plus ancien : jamais)
    let heardAt = Date.now();
    const opened = heardAt;
    const current = openSocket(`/api/ws?protocol=${PROTOCOL_VERSION}&alive=1`);
    socket = current;
    clearInterval(watch);
    let tick = Date.now();
    watch = setInterval(() => {
      // La page a été suspendue : ce silence-là n'est pas celui de la maison, on réécoute.
      const jump = Date.now() - tick;
      if (jump > 5 * WATCH_EVERY_MS) heardAt = Date.now();
      // Suspendue, ou l'horloge de l'appareil a changé : l'heure du serveur est à revoir.
      if (jump > 5 * WATCH_EVERY_MS || jump < 0) clockUnsure = true;
      tick = Date.now();
      const silence = tick - heardAt;
      if (gotSnapshot ? !beats || silence < SILENCE_MS : silence < patience) return;
      if (!gotSnapshot) patience = Math.min(patience * 2, FIRST_STATE_MAX_MS);
      drop();
      onStatus("lost");
      retryLater();
    }, WATCH_EVERY_MS);
    current.onmessage = (message) => {
      if (typeof message.data !== "string") return;
      heardAt = Date.now();
      let data;
      try { data = JSON.parse(message.data); } catch { return; }
      if (data.type === "alive") {
        beats = true;
      } else if (data.type === "hello") {
        onHello(data);
      } else if (data.type === "snapshot") {
        gotSnapshot = true;
        seq = data.seq;
        delay = 1000;
        patience = FIRST_STATE_MS;
        learnClock(data.server_time, opened);
        onStatus("connected");
        onSnapshot(data);
      } else if (data.type === "event") {
        if (data.seq !== seq + 1) {
          if (data.seq > seq + 1) { current.close(); return; } // trou : on repart d'un état complet
          return; // déjà vu
        }
        seq = data.seq;
        onEvent(data.event);
      }
    };
    current.onclose = async () => {
      if (closed || current._replaced) return;
      drop();
      onStatus("lost");
      // Fermé avant le premier état : jeton refusé ? Un 401 renvoie à la connexion ; sans
      // jeton on ne reprend pas en boucle.
      if (!gotSnapshot && !(await checkSession())) return;
      if (closed || socket) return;
      retryLater();
    };
    current.onerror = () => {};
  }
  const renew = () => {
    clearTimeout(timer);
    delay = 1000;
    drop();
    open();
  };
  open();
  return {
    /** Réveil de l'appareil, retour du réseau, ordre resté sans réponse : on repart d'une connexion neuve. */
    restart: renew,
    reconnectNow() {
      if (socket && socket.readyState <= 1) return;
      renew();
    },
    close() {
      closed = true;
      clearTimeout(timer);
      drop();
    },
  };
}

// ---------------------------------------------------------------------------
// Les ordres (allumer, ouvrir…) : ce que l'app attend, et ce qu'elle dit quand rien ne vient. Un ordre n'est
// JAMAIS renvoyé tout seul : un volet ou une prise pourrait bouger deux fois, ou bien plus tard.
// ---------------------------------------------------------------------------

/** Sans réponse du serveur après ce délai : « ordre non confirmé ». */
export const ORDER_TIMEOUT_MS = 8000;
/** Le serveur n'exécute pas un ordre qui lui arrive plus tard que cela (il était resté bloqué en route). */
export const ORDER_VALID_S = 20;
/** L'ordre est reçu : la fin (`command_result`) vient en 30 s au plus pour un appareil Matter. */
export const ORDER_RESULT_MS = 40_000;
/** Le serveur, lui, suit l'ordre au plus 90 s (un ordre Somfy attend son tour) : un échec tardif est dit aussi. */
export const ORDER_FORGET_MS = 95_000;
/** L'appareil a obéi mais son nouvel état n'est pas encore là : on montre l'effet attendu. Un appareil lu à
 *  intervalles (30 s) le dit plus tard ; un volet, lui, peut ne pas bouger (déjà ouvert) : on n'insiste pas. */
export const ORDER_REPORT_MS = 35_000;
export const COVER_REPORT_MS = 5000;
/** Un second toucher trop rapproché est ignoré. */
export const ORDER_GUARD_MS = 400;

/**
 * Le suivi des ordres, un par appareil à la fois. `post(id, kind, body)` envoie ; `matches(id, order)` dit si la
 * maison montre l'effet attendu ; `changed(id)` redessine ; `tell(what, id, detail, retry)` parle à la personne :
 * « refused » (l'ordre n'est pas parti, ou le serveur ne l'a pas pris), « failed » (l'appareil a refusé, ou l'ordre
 * n'est jamais parti du serveur ; `detail` dit pourquoi) ou « unconfirmed » (on ne sait pas : aucune réponse à temps).
 * Si l'état attendu est déjà là, rien n'est dit. `retry` refait l'ordre, seulement si la personne le demande.
 */
export function createOrders({ post, matches, changed, tell }) {
  const shown = new Map(); // appareil -> l'ordre dont la tuile montre l'effet attendu
  const waiting = new Map(); // numéro du serveur -> l'ordre accepté dont la fin n'est pas connue
  const early = new Map(); // une fin arrivée avant le « 202 » qui donne son numéro
  let epoch = 0;

  const hide = (o) => {
    clearTimeout(o.timer);
    if (shown.get(o.id) !== o) return;
    shown.delete(o.id);
    changed(o.id);
  };
  const reportDelay = (o) => (o.on == null ? COVER_REPORT_MS : ORDER_REPORT_MS);
  /** Un volet sans retour d'état (Somfy) : rien à voir, seule la fin de l'ordre compte. */
  const blind = (o) => o.on == null && o.motion == null;
  const forget = (o) => {
    clearTimeout(o.timer);
    clearTimeout(o.limit);
    clearTimeout(o.end);
    if (o.command !== null) waiting.delete(o.command);
  };
  const say = (what, o, detail) => tell(what, o.id, detail, () => send(o.id, o.kind, o.value, o.expect));
  const finish = (o, e) => {
    forget(o);
    if (e.ok === true) {
      o.done = true;
      if (shown.get(o.id) === o) { o.timer = setTimeout(() => hide(o), reportDelay(o)); changed(o.id); }
      return;
    }
    // Un ordre plus récent a pris la place de celui-ci : c'est sa fin à lui qui compte.
    const quiet = o.newer || (o.settled && !blind(o));
    hide(o);
    if (!quiet) say(e.unknown === true ? "unconfirmed" : "failed", o, e.detail);
  };

  /** La fin de cet ordre, si elle est arrivée avant son « 202 ». Les autres fins gardées pour cet appareil étaient
   *  celles d'autres personnes : oubliées, elles ne servent jamais à un ordre suivant. */
  const takeEarly = (o, command) => {
    const mine = early.get(command);
    for (const [k, e] of early) if (e.node_id === o.id) early.delete(k);
    return mine?.node_id === o.id ? mine : null;
  };

  async function send(id, kind, command, expect) {
    const before = shown.get(id);
    if (before && (!before.acked || Date.now() - before.at < ORDER_GUARD_MS)) return;
    for (const o of waiting.values()) if (o.id === id) o.newer = true;
    if (before) clearTimeout(before.timer);
    const o = { ...expect, id, kind, value: command, expect, at: Date.now(), acked: false, done: false, newer: false, settled: false, command: null, timer: null, limit: null, end: null };
    const mine = epoch;
    shown.set(id, o);
    changed(id);
    let answer;
    let left = false;
    try {
      if (clockUnsure) await measureClock();
      if (mine !== epoch) return;
      left = true;
      // La date limite compte depuis le geste, pas depuis l'envoi.
      answer = await post(id, kind, { command, valid_until: o.at / 1000 + serverOffset + ORDER_VALID_S });
    } catch (error) {
      if (mine !== epoch) return;
      takeEarly(o);
      hide(o);
      if (error?.status === 0 && o.settled && !blind(o)) return;
      if (error?.status !== 401) say(left && error?.status === 0 ? "unconfirmed" : "refused", o, error?.detail);
      return;
    }
    if (mine !== epoch) return;
    o.acked = true;
    settle(id);
    if (o.settled) hide(o);
    const ended = takeEarly(o, answer?.command);
    if (typeof answer?.command !== "string") {
      // Un serveur plus ancien ne dit pas la fin d'un ordre : l'effet attendu n'est montré qu'un moment.
      o.done = true;
      if (!o.settled) o.timer = setTimeout(() => { hide(o); if (o.on != null) say("unconfirmed", o); }, reportDelay(o));
      return;
    }
    o.command = answer.command;
    if (ended) { finish(o, ended); return; }
    waiting.set(o.command, o);
    const unknown = () => { hide(o); if (!o.newer) say("unconfirmed", o); };
    o.limit = setTimeout(() => { if (!o.settled) unknown(); }, ORDER_RESULT_MS);
    o.end = setTimeout(() => { forget(o); if (blind(o)) unknown(); }, ORDER_FORGET_MS);
    changed(id);
  }

  /** La maison a changé : l'effet attendu est-il là ? (La fin de l'ordre reste attendue.) */
  function settle(id) {
    const o = shown.get(id);
    if (!o || !matches(id, o)) return;
    o.settled = true; // vu même avant le « 202 », qui peut se perdre
    if (o.acked) hide(o);
  }

  return {
    send,
    settle,
    settleAll() { for (const id of [...shown.keys()]) settle(id); },
    /** L'événement `command_result` : la fin d'un ordre, de cette app ou d'une autre (alors ignorée). */
    result(e) {
      const o = waiting.get(e.command);
      if (o?.id === e.node_id) { finish(o, e); return; }
      if (![...shown.values()].some((x) => !x.acked && x.id === e.node_id)) return;
      early.set(e.command, e);
      if (early.size > 20) early.delete(early.keys().next().value);
    },
    /** L'ordre dont l'appareil montre l'effet attendu, ou `null`. */
    of: (id) => shown.get(id) ?? null,
    clear() {
      epoch += 1;
      for (const o of [...shown.values(), ...waiting.values()]) { clearTimeout(o.timer); clearTimeout(o.limit); clearTimeout(o.end); }
      shown.clear();
      waiting.clear();
      early.clear();
    },
  };
}
