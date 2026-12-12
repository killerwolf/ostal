// Reconnaissance des visages de la maison (docs/reconnaissance-visages.md) : les phrases, le tri des
// groupes d'inconnus, le menu « C'est… », et les appels à l'API. Sans DOM (sauf les vignettes, dessinées
// dans un canvas comme les captures d'événement), pour l'essayer à la main :
//   node --test crates/server/web/faces.test.mjs
//
// Rien de biométrique ne passe ici : le serveur ne renvoie jamais une signature, seulement des
// identifiants de vignette et des comptes. Les vignettes se chargent avec l'en-tête `Authorization`
// (jamais le jeton dans l'URL), comme les captures.

import { ApiError, request, requestBlob } from "./api.js";
import { whenText } from "./events.js";
import { modeLabel } from "./mode.js";

export const ON_THE_MAC = "La reconnaissance des visages se règle dans Ostal Server, sur le Mac";
export const UNKNOWN = "Inconnu";
export const NO_CONSENT = "pas d'accord donné";

export const CONSENT_TEXT = [
  "Si vous cochez cette case, la maison peut reconnaître votre visage sur ses caméras, pour ne plus vous signaler comme un inconnu.",
  "Ce qui est gardé : une empreinte numérique de votre visage (une suite de 128 nombres, pas une photo) et de petites vignettes, sur le Mac de la maison seulement.",
  "Rien ne part sur Internet, rien n'est envoyé à personne, et ces données ne sont jamais dans une sauvegarde.",
  "Vous pouvez tout effacer quand vous voulez avec « Oublier mon visage » ; décocher la case l'efface aussi.",
];

export const CONTACT_TEXT = [
  "Un contact sans compte (famille, aide à domicile…) est reconnu comme les gens de la maison, sans pouvoir se connecter.",
  "Sa personne doit être d'accord : vous l'attestez en cochant la case, et votre nom est gardé avec. Pour un enfant, c'est un parent qui donne l'accord.",
  "Ses photos et son nom restent sur le Mac de la maison ; « Oublier ce contact » efface tout, tout de suite. Un contact ne reçoit jamais de notification.",
];
export const CONTACT_AGREED = "La personne a donné son accord";
export const CONTACT_CHILD = "C'est un enfant : un parent a donné son accord";
export const CONTACT_HOUSE = "Compter comme gens de la maison";
export const CONTACT_HOUSE_NOTE = "Coché : en Présent ou Nuit, un passage où il est reconnu ne prévient pas (même avec des inconnus), et « quelqu'un de la maison » le compte. Décoché : il ne fait pas taire l'alerte. Ne vaut que pour les passages suivants.";
export const CONTACT_TAG = "sans compte";
export const DISABLED_NOTE = "Ces comptes sont désactivés : ils ne sont plus reconnus (ni comptés parmi les gens de la maison). Leur personne ne peut plus se connecter : vous pouvez oublier son visage à sa place.";

// ---- l'état -------------------------------------------------------------------------------------

/** « Éteinte », « Moteur indisponible » ou « Active » (+ le moteur) : la valeur de la rangée. */
export function statusValue(status) {
  if (!status) return "";
  if (!status.enabled) return "Éteinte";
  return status.available ? "Active" : "Moteur indisponible";
}

/** La phrase sous l'état : ce qui se passe, puis où se règle l'interrupteur. */
export function statusNote(status) {
  if (!status) return "";
  let what;
  if (!status.enabled) what = "La reconnaissance est éteinte : les personnes vues par les caméras restent des inconnues.";
  else if (!status.available) {
    what = `La reconnaissance est allumée, mais son moteur n'est pas prêt${status.engine && status.engine !== "moteur indisponible" ? ` (${status.engine.replace(/^moteur indisponible : /, "")})` : ""} : rien ne tourne.`;
  } else what = `La reconnaissance est active (${status.engine}).`;
  return `${what} ${ON_THE_MAC}.`;
}

// ---- les personnes et les groupes -----------------------------------------------------------------

/** « 1 photo », « 12 photos ». */
export const photosText = (n) => `${n} photo${n > 1 ? "s" : ""}`;

/** « Anna 12 photos » : la phrase d'une carte de personne, pour la lecture d'écran. */
export const personCaption = (p) => photosText(p.count ?? 0);

/** Les groupes à nommer (les plus récemment vus d'abord, puis les plus fournis) et les ignorés. */
export function splitGroups(groups) {
  const order = (a, b) => (b.last_seen - a.last_seen) || (b.count - a.count) || String(a.id).localeCompare(String(b.id));
  const all = Array.isArray(groups) ? groups : [];
  return {
    pending: all.filter((g) => !g.ignored).sort(order),
    ignored: all.filter((g) => g.ignored).sort(order),
  };
}

/** « 14 photos · Entrée, Garage · vu hier 09:12 » ; `cameraName(id)` rend le nom d'une caméra (ou null). */
export function groupCaption(group, cameraName = () => null, now = Date.now()) {
  const names = [...new Set((group.cameras ?? []).map((c) => cameraName(c)).filter(Boolean))];
  const parts = [photosText(group.count ?? 0)];
  if (names.length) parts.push(names.join(", "));
  if (group.last_seen) parts.push(`vu ${whenText(group.last_seen, now)}`);
  return parts.join(" · ");
}

/** Le menu « C'est… » : les comptes qui ont donné leur accord (actifs), puis les autres, grisés. Une entrée
 *  `{ person, label, enabled, note }`, triée par nom. */
export function assignMenu(response) {
  const byName = (a, b) => a.label.localeCompare(b.label, "fr");
  const yes = (response?.consenting ?? []).map((p) => ({ person: p.person, label: p.display_name, enabled: true, note: p.contact ? CONTACT_TAG : "" })).sort(byName);
  const no = (response?.without_consent ?? []).map((p) => ({ person: p.person, label: p.display_name, enabled: false, note: NO_CONSENT })).sort(byName);
  return [...yes, ...no];
}

/** Les groupes avec lesquels on peut en fusionner un autre (tous les autres, ignorés exclus). */
export function mergeTargets(groups, id) {
  return splitGroups(groups).pending.filter((g) => g.id !== id);
}

/** Le nom d'un compte (`names` : { id → nom }). */
export const nameOf = (person, names) => names?.[person] ?? "Quelqu'un";

/** { id de compte ou de contact → nom affiché } à partir de la réponse de GET /api/faces/groups. */
export function namesFrom(response) {
  const out = {};
  for (const list of [response?.people, response?.consenting, response?.without_consent]) {
    for (const p of list ?? []) out[p.person] = p.display_name;
  }
  return out;
}

// ---- les contacts sans compte -----------------------------------------------------------------------

/** Les contacts, par nom. */
export const contactsOf = (response) => [...(response?.contacts ?? [])].sort((a, b) => a.display_name.localeCompare(b.display_name, "fr"));

/** Les comptes désactivés ou disparus dont le serveur garde encore un visage ou un accord, par nom. */
export const disabledOf = (response) => [...(response?.disabled ?? [])].sort((a, b) => a.display_name.localeCompare(b.display_name, "fr"));

/** « Accord attesté par Anna », « Accord attesté par Anna · enfant : accord d'un parent ». */
export function contactLine(contact) {
  const by = contact?.agreed_by || "?";
  return `Accord attesté par ${by}${contact?.child ? " · enfant : accord d'un parent" : ""}`;
}

/** Le formulaire d'ajout est-il complet ? Un nom, et l'accord coché (jamais sans). */
export function contactFormReady(form) {
  const name = (form?.name ?? "").trim();
  return name.length > 0 && name.length <= 40 && form?.agreed === true;
}

/** Le corps de `POST /api/faces/contacts`. */
export const contactBody = (form) => ({
  display_name: form.name.trim(),
  agreed: form.agreed === true,
  child: form.child === true,
  counts_as_house: form.house !== false,
});

// ---- les événements -------------------------------------------------------------------------------

/** Les noms des visages d'un événement, dans l'ordre : « Hamdi », « Inconnu ». */
export function faceNames(event, names) {
  return (event?.faces ?? []).map((f) => (f.person ? nameOf(f.person, names) : UNKNOWN));
}

/** Le titre d'un événement avec visages : « Personne · Anna », « Personnes · Hamdi, Inconnu » ; `null`
 *  sans visage (le titre reste celui des classes). Un même nom n'est écrit qu'une fois. */
export function eventTitle(event, names) {
  const list = [...new Set(faceNames(event, names))];
  if (!list.length) return null;
  return `${list.length > 1 ? "Personnes" : "Personne"} · ${list.join(", ")}`;
}

/** Les boutons de correction d'un visage d'événement (rang `slot`) : « Ce n'est pas Anna » pour un
 *  visage nommé, « C'est… » toujours. */
export function correctionLabels(face, names) {
  return {
    not: face.person ? `Ce n'est pas ${nameOf(face.person, names)}` : null,
    pick: "C'est…",
  };
}

// ---- la question « Est-ce bien vous ? » -----------------------------------------------------------------

/** Ce que l'écran de la question montre et propose. La notification ne porte que l'identifiant du passage :
 *  rien n'agit sans un appui, dans une session connectée (le serveur vérifie les droits).
 *  - `event` : le passage, ou `null` s'il n'existe plus ;
 *  - `me` : l'identifiant du compte connecté ; `mode` : le mode de la maison **maintenant**.
 *  `canPresent` : « Passer la maison en Présent » n'est proposé que si la maison est encore en Absent ou
 *  Vacances (la question périmée le dit et ne propose rien). `mineSlot` : le rang de mon visage dans le
 *  passage (`null` : il n'y est plus, par exemple déjà corrigé). */
export function questionView(event, { me = "", mode = "present", now = Date.now() } = {}) {
  if (!event) {
    return { gone: true, intro: "Cet événement n'existe plus : il n'y a plus rien à décider.", warning: "", note: "", canPresent: false, mineSlot: null };
  }
  const faces = event.faces ?? [];
  const mineSlot = me ? faces.findIndex((f) => f.person === me) : -1;
  const away = mode === "absent" || mode === "vacances";
  const where = `${event.camera_name} · ${whenText(event.start, now)}`;
  return {
    gone: false,
    where,
    intro: mineSlot >= 0
      ? `Une caméra a reconnu votre visage : ${where}.`
      : `Votre visage n'est plus sur ce passage (${where}).`,
    warning: faces.some((f) => !f.person) ? "Une personne inconnue était aussi là." : "",
    note: away
      ? "Rien ne change tant que vous n'appuyez pas sur un bouton."
      : `La maison est maintenant en mode ${modeLabel(mode)} : la question ne se pose plus, rien à changer.`,
    canPresent: away,
    mineSlot: mineSlot >= 0 ? mineSlot : null,
  };
}

// ---- l'API ------------------------------------------------------------------------------------------

/** Les routes absentes d'un serveur plus ancien : `null`. */
async function optional(call) {
  try {
    return await call();
  } catch (error) {
    if (error instanceof ApiError && error.status === 404) return null;
    throw error;
  }
}

export const loadStatus = () => optional(() => request("GET", "/api/faces/status"));
export const loadGroups = () => optional(() => request("GET", "/api/faces/groups"));
export const assignGroup = (id, person) => request("POST", `/api/faces/groups/${encodeURIComponent(id)}/assign`, { person });
export const mergeGroups = (a, b) => request("POST", `/api/faces/groups/${encodeURIComponent(a)}/merge`, { b });
export const ignoreGroup = (id, ignored = true) => request("POST", `/api/faces/groups/${encodeURIComponent(id)}/ignore`, { ignored });
/** Une vignette : « Ce n'est pas lui » (`person: null`) ou « C'est… ». */
export const correctSignature = (signature, person) => request("POST", `/api/faces/${encodeURIComponent(signature)}/assign`, { person });
/** Un visage d'un événement : même chose, et le serveur apprend. */
export const correctEventFace = (eventId, slot, person) => request("POST", `/api/events/${encodeURIComponent(eventId)}/faces/${slot}/assign`, { person });
export const addContact = (form) => request("POST", "/api/faces/contacts", contactBody(form));
export const updateContact = (id, patch) => request("PUT", `/api/faces/contacts/${encodeURIComponent(id)}`, patch);
export const forgetAccount = (id) => request("DELETE", `/api/faces/accounts/${encodeURIComponent(id)}`);
export const forgetContact = (id) => request("DELETE", `/api/faces/contacts/${encodeURIComponent(id)}`);
export const setConsent = (consent) => request("POST", "/api/me/faces/consent", { consent });
export const forgetMe = () => request("DELETE", "/api/me/faces");

/** Les phrases d'erreur : le serveur parle déjà français (`detail`). */
export function errorText(error, fallback = "Échec, réessayez.") {
  return error?.detail || error?.message || fallback;
}

// ---- les vignettes ------------------------------------------------------------------------------------

/** Les vignettes déjà chargées (112 × 112), par identifiant de signature. Une vignette corrigée ou effacée
 *  n'existe plus côté serveur : `forget`/`clear` les libèrent. */
export function createFaceThumbs(max = 120) {
  const bitmaps = new Map();
  const get = async (id) => {
    if (bitmaps.has(id)) return bitmaps.get(id);
    try {
      const bitmap = await createImageBitmap(await requestBlob(`/api/faces/thumb/${encodeURIComponent(id)}`));
      bitmaps.set(id, bitmap);
      while (bitmaps.size > max) {
        const [old] = bitmaps.keys();
        bitmaps.get(old)?.close?.();
        bitmaps.delete(old);
      }
      return bitmap;
    } catch {
      return null;
    }
  };
  return {
    /** Dessine la vignette dans `canvas`. `false` : elle n'existe plus (ou ne se charge pas). */
    async draw(id, canvas) {
      const bitmap = await get(id);
      if (!bitmap) return false;
      canvas.width = bitmap.width;
      canvas.height = bitmap.height;
      canvas.getContext("2d").drawImage(bitmap, 0, 0);
      return true;
    },
    clear() { for (const b of bitmaps.values()) b.close?.(); bitmaps.clear(); },
  };
}
