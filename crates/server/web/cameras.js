// Caméras en direct : le serveur relaie du H.264 (AVCC) en WebSocket binaire, le navigateur le
// décode avec WebCodecs (VideoDecoder, Safari depuis iOS 17) et dessine dans un canvas.
// Messages binaires : 0x01 Config (codec u8, largeur u16, hauteur u16, rapport de pixel n u16 /
// d u16, puis l'avcC) ; 0x02 Frame (drapeaux u8, bit 0 = image clé, horodatage u32 en ms,
// données AVCC). Messages texte : l'état du flux (`unsupported` : codec que le serveur ne relaie
// pas, définitif).
import { ApiError, checkSession, hasToken, openSocket, requestBlob } from "./api.js";
import { cameraBehavior, cameraOff } from "./mode.js";
import { sinceWhen } from "./tiles.js";

export const webCodecsSupported = () => typeof VideoDecoder === "function" && typeof EncodedVideoChunk === "function";

const hex2 = (n) => n.toString(16).padStart(2, "0");

/** Un lecteur : `stop()` ferme tout (WebSocket, décodeur). Rien ne démarre sans jeton. */
export function createPlayer(cameraId, kind, canvas, onState) {
  let socket = null;
  let decoder = null;
  let stopped = false;
  let retry = null;
  let delay = 1000;
  let needKey = true;
  let fatal = false; // codec non pris en charge, ou décodage impossible : inutile de réessayer
  let configToken = 0;
  let shown = false; // une image de cette liaison est à l'écran : avant, « en direct » serait faux

  const ctx = canvas.getContext("2d");
  const closeDecoder = () => {
    configToken++;
    try { decoder?.close(); } catch { /* déjà fermé */ }
    decoder = null;
  };
  // `code` : « unsupported » (la vidéo ne peut pas être décodée ici : définitif, sans panne de la caméra).
  const fail = (text, code) => {
    fatal = true;
    onState({ kind: "error", text, code });
    closeDecoder();
    try { socket?.close(); } catch { /* déjà fermé */ }
  };

  const configure = async (bytes) => {
    const view = new DataView(bytes);
    const width = view.getUint16(2);
    const height = view.getUint16(4);
    const parN = view.getUint16(6) || 1;
    const parD = view.getUint16(8) || 1;
    const avcc = new Uint8Array(bytes.slice(10));
    if (avcc.length < 4) return;
    closeDecoder();
    const mine = configToken;
    // Rapport d'aspect des pixels : la largeur affichée est largeur × n/d (l'image est
    // étirée en conséquence en la dessinant).
    canvas.width = Math.max(1, Math.round((width * parN) / parD));
    canvas.height = height;
    const config = {
      codec: `avc1.${hex2(avcc[1])}${hex2(avcc[2])}${hex2(avcc[3])}`,
      codedWidth: width,
      codedHeight: height,
      description: avcc,
      optimizeForLatency: true,
    };
    try {
      const support = await VideoDecoder.isConfigSupported(config);
      if (mine !== configToken || stopped) return;
      if (!support.supported) { fail("Ce navigateur ne décode pas ce flux vidéo.", "unsupported"); return; }
      decoder = new VideoDecoder({
        output: (frame) => {
          ctx.drawImage(frame, 0, 0, canvas.width, canvas.height);
          frame.close();
          if (!shown && !stopped) { shown = true; onState({ kind: "live", text: "" }); }
        },
        error: () => { fail("Erreur de décodage de la vidéo.", "unsupported"); },
      });
      decoder.configure(config);
      needKey = true;
    } catch {
      fail("Ce navigateur ne décode pas ce flux vidéo.", "unsupported");
    }
  };

  const frame = (bytes) => {
    if (!decoder || decoder.state !== "configured") return;
    const view = new DataView(bytes);
    const key = (view.getUint8(1) & 1) === 1;
    if (needKey && !key) return;
    needKey = false;
    // Un décodeur qui prend du retard : on saute jusqu'à la prochaine image clé.
    if (decoder.decodeQueueSize > 8 && !key) { needKey = true; return; }
    try {
      decoder.decode(new EncodedVideoChunk({
        type: key ? "key" : "delta",
        timestamp: view.getUint32(2) * 1000,
        data: new Uint8Array(bytes, 6),
      }));
    } catch {
      fail("Erreur de décodage de la vidéo.", "unsupported");
    }
  };

  const open = () => {
    if (stopped || fatal || !hasToken()) return;
    shown = false;
    onState({ kind: "connecting", text: "Connexion…" });
    let received = false;
    const current = openSocket(`/api/cameras/${cameraId}/stream?kind=${kind}`);
    socket = current;
    current.onmessage = (message) => {
      received = true;
      if (typeof message.data === "string") {
        let status;
        try { status = JSON.parse(message.data); } catch { return; }
        const state = status.state;
        // « live » : le serveur a le flux, l'image n'est pas encore décodée ; c'est la première image qui le dira (`output`).
        if (state === "live") { if (shown) onState({ kind: "live", text: "" }); }
        else if (state === "connecting") { shown = false; onState({ kind: "connecting", text: "Connexion…" }); }
        else if (state === "retrying") { shown = false; onState({ kind: "retry", text: "Flux interrompu, reprise…" }); }
        else if (state === "unsupported") fail(`Codec ${String(status.codec ?? "").toUpperCase()} non pris en charge`, "unsupported");
        return;
      }
      delay = 1000;
      const tag = new Uint8Array(message.data)[0];
      if (tag === 1) configure(message.data);
      else if (tag === 2) frame(message.data);
    };
    current.onclose = async () => {
      if (socket === current) socket = null;
      closeDecoder();
      if (stopped || fatal) return;
      onState({ kind: "retry", text: "Reconnexion…" });
      // Refusé avant le moindre message : jeton expiré ou révoqué ? On le vérifie, et sans jeton
      // on s'arrête (l'app revient à l'écran de connexion).
      if (!received && !(await checkSession())) { onState({ kind: "error", text: "Session terminée", code: "session" }); return; }
      if (stopped || fatal) return;
      retry = setTimeout(open, delay);
      delay = Math.min(delay * 2, 15000);
    };
    current.onerror = () => {};
  };
  open();
  return {
    stop() {
      stopped = true;
      clearTimeout(retry);
      try { socket?.close(); } catch { /* déjà fermé */ }
      closeDecoder();
    },
  };
}

const SNAPSHOT_EVERY = 20000; // une image fixe toutes les 20 s (le serveur la partage et la garde 15 s)
const SNAPSHOT_RETRY = 30000; // après un échec passager

/**
 * Image fixe d'une caméra (vignette sans flux lu : pas de flux réduit, ou au-delà du plafond) :
 * `GET /api/cameras/{id}/snapshot` par `fetch` avec l'en-tête `Authorization`, puis blob, puis
 * `createImageBitmap` et dessin dans le canvas. Aucune URL `blob:` n'est jamais chargée par la page :
 * la politique de sécurité (`img-src 'self'`) n'a pas à changer. `stop()` arrête tout.
 */
export function createSnapshot(cameraId, canvas, onState) {
  let stopped = false;
  let timer = null;
  const ctx = canvas.getContext("2d");
  const next = (ms) => { if (!stopped) timer = setTimeout(load, ms); };
  const load = async () => {
    if (stopped || !hasToken()) return;
    if (document.hidden) { next(2000); return; } // onglet caché : on ne dérange pas la caméra
    try {
      const blob = await requestBlob(`/api/cameras/${cameraId}/snapshot`);
      const bitmap = await createImageBitmap(blob);
      if (stopped) { bitmap.close?.(); return; }
      canvas.width = bitmap.width;
      canvas.height = bitmap.height;
      ctx.drawImage(bitmap, 0, 0);
      bitmap.close?.();
      onState({ kind: "live", text: "" });
      next(SNAPSHOT_EVERY);
    } catch (error) {
      if (stopped) return;
      if (error instanceof ApiError && error.status === 404 && !error.detail) {
        onState({ kind: "error", text: "Serveur trop ancien pour les images fixes" }); // définitif
        return;
      }
      if (error instanceof ApiError && error.status === 401) return; // session finie : l'app revient à la connexion
      if (error instanceof ApiError && error.status === 404) { onState({ kind: "error", text: "Caméra introuvable" }); return; } // supprimée entre-temps
      onState({ kind: "retry", text: error instanceof ApiError && error.detail ? error.detail : "Pas d'image pour l'instant" });
      next(SNAPSHOT_RETRY);
    }
  };
  onState({ kind: "connecting", text: "Image en cours de chargement…" });
  load();
  return { stop() { stopped = true; clearTimeout(timer); } };
}

// ---------------------------------------------------------------------------
// Les textes d'une vignette (refonte mobile) : quatre états seulement. Le centre ne dit que « Connexion… »
// ou « Reconnexion… » ; l'état durable (En direct, Surveillance, Arrêtée, Ne répond plus) est au pied de
// la vignette ; « Vidéo non prise en charge » est dite une fois, dans la ligne d'alerte.
// ---------------------------------------------------------------------------

export const VIDEO_UNSUPPORTED = "Vidéo non prise en charge · iOS 17 requis";

/** Ce que fait un état du lecteur (`{ kind, text, code }`) à la vignette : le message du centre, et si la
 *  vidéo n'est pas prise en charge ici ou si la caméra a un problème. */
export function thumbState(st) {
  if (st.kind === "connecting") return { center: "Connexion…", unsupported: false, problem: false };
  if (st.kind === "retry") return { center: "Reconnexion…", unsupported: false, problem: false };
  if (st.kind === "error") {
    if (st.code === "unsupported") return { center: "", unsupported: true, problem: false };
    if (st.code === "session") return { center: "", unsupported: false, problem: false }; // l'app revient à la connexion
    return { center: "", unsupported: false, problem: true };
  }
  return { center: "", unsupported: false, problem: false };
}

/** Le pied d'une vignette : l'état en un mot et sa teinte (« ok », « warn », « muted »). `problem` : le
 *  lecteur a échoué ; `still` : une image fixe tient lieu de direct ; `waiting` : « Connexion… » ou « Reconnexion… »,
 *  tant qu'aucune image n'est arrivée (« En direct » au pied d'un cadre vide serait faux). */
export function cameraFoot(cam, mode, { problem = false, still = false, waiting = "" } = {}) {
  if (cameraOff(cam, mode)) return { text: "Arrêtée", tone: "muted" };
  const state = cam?.status?.state;
  if (state === "unreachable" || problem) return { text: "Ne répond plus", tone: "warn" };
  if (state !== "online") return { text: "Connexion…", tone: "muted" };
  if (waiting) return { text: waiting, tone: "muted" };
  if (still) return { text: "Image fixe", tone: "muted" };
  return cameraBehavior(cam, mode) === "surveillance" ? { text: "Surveillance", tone: "ok" } : { text: "En direct", tone: "ok" };
}

const CAMERA_CAUSES = {
  unreachable: "Elle n'envoie plus rien : elle est peut-être débranchée ou hors du réseau de la maison.",
  unauthorized: "Elle refuse l'identifiant ou le mot de passe enregistré : corrigez-le dans Ostal Server, sur le Mac.",
  not_found: "Elle répond, mais pas à l'adresse enregistrée : corrigez-la dans Ostal Server, sur le Mac.",
  protocol: "Elle répond, mais pas comme une caméra : vérifiez son adresse dans Ostal Server, sur le Mac.",
};

/** La fiche d'une caméra muette : { title, since, cause, note }. `since` (« depuis hier 18:02 ») vaut `null` quand le
 *  serveur ne sait pas depuis quand : c'est le début de la panne, pas le dernier contact, on ne le dit donc pas comme tel.
 *  Pas de « Vérifier maintenant » : aucune route ne le permet, le serveur la revérifie seul (`MONITOR_EVERY`, 60 s). */
export function cameraTrouble(cam, now = Date.now()) {
  const st = cam.status ?? {};
  return {
    title: cam.name,
    since: sinceWhen(st.since, now),
    cause: CAMERA_CAUSES[st.problem] ?? "Le Mac n'arrive pas à s'y connecter.",
    note: "Le Mac la revérifie tout seul, toutes les minutes environ.",
  };
}

/** La ligne d'alerte de l'onglet Caméras : « Garage ne répond plus » ou « 2 caméras ne répondent plus »
 *  (les caméras arrêtées dans ce mode n'y comptent pas) ; `null` quand tout répond. `ids` : les caméras. */
export function cameraAlert(cameras, mode) {
  const down = (cameras ?? []).filter((c) => !cameraOff(c, mode) && c.status?.state === "unreachable").sort((a, b) => a.name.localeCompare(b.name, "fr"));
  if (!down.length) return null;
  return { count: down.length, ids: down.map((c) => c.id), text: down.length === 1 ? `${down[0].name} ne répond plus` : `${down.length} caméras ne répondent plus` };
}
