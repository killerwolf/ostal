// Extensions et météo extérieure : logique pure et phrases françaises, sans DOM, pour l'essayer à la
// main : node crates/server/web/extensions.test.mjs
//
// Les extensions (Météo extérieure, Volets Somfy, Bbox) s'activent et se règlent seulement dans
// Ostal Server, sur le Mac : l'app web ne fait que les montrer. Routes lues : GET /api/extensions,
// GET /api/weather. Le serveur ne renvoie ni secret, ni identifiant, ni adresse ; tout réglage par
// l'API est refusé (403).

const pad = (n) => String(n).padStart(2, "0");
const clock = (seconds) => {
  const d = new Date(seconds * 1000);
  return `${pad(d.getHours())}:${pad(d.getMinutes())}`;
};
const fr = (value, digits) => value.toLocaleString("fr-FR", { minimumFractionDigits: digits, maximumFractionDigits: digits });

export const isMissingRoute = (error) => error?.status === 404 || error?.status === 405;

/** Les trois grandeurs d'un relevé, dans l'ordre d'affichage : « 7,4 °C », « 82 % », « 1 014 hPa ». */
export function readingParts(reading) {
  if (!reading) return [];
  const parts = [];
  if (Number.isFinite(reading.temperature)) parts.push(`${fr(reading.temperature, 1)} °C`);
  if (Number.isFinite(reading.humidity)) parts.push(`${fr(reading.humidity, 0)} %`);
  if (Number.isFinite(reading.pressure)) parts.push(`${fr(reading.pressure, 0)} hPa`);
  return parts;
}

/** Ce que montrent le plan et l'accueil, ou `null` quand il n'y a rien à dire (extension éteinte,
 *  pas de lieu, pas encore de relevé). Hors ligne, la dernière valeur reste, avec son heure.
 *  - `line` : « 7,4 °C · 82 % · 1 014 hPa » ;
 *  - `note` : « Relevé à 14:30 » ou « Dernier relevé à 14:30 : Open-Meteo ne répond pas » ;
 *  - `stale` : la valeur est celle d'avant l'erreur. */
export function weatherCard(weather) {
  if (!weather?.enabled || !weather.reading) return null;
  const parts = readingParts(weather.reading);
  if (!parts.length) return null;
  const at = clock(weather.reading.at);
  return {
    place: weather.place ?? "",
    line: parts.join(" · "),
    note: weather.failing ? `Dernier relevé à ${at} : Open-Meteo ne répond pas` : `Relevé à ${at}`,
    stale: Boolean(weather.failing),
    aria: `À l'extérieur : ${parts.join(", ")}`,
  };
}

/** La rangée « À l'extérieur » de Températures : seulement quand l'extension Météo fournit déjà une
 *  température (sinon `null`, aucune rangée). `sub` : humidité, pression, et l'heure du relevé quand la
 *  valeur est celle d'avant une erreur. */
export function outsideRow(weather) {
  const card = weatherCard(weather);
  const temperature = weather?.reading?.temperature;
  if (!card || !Number.isFinite(temperature)) return null;
  const rest = readingParts(weather.reading).slice(1);
  if (card.stale) rest.push(card.note);
  return { temperature, sub: rest.join(" · "), stale: card.stale, aria: `À l'extérieur : ${readingParts(weather.reading).join(", ")}` };
}

/** La série horaire de la température extérieure (`weather.hourly` : paires `[t, °C]`, t en secondes Unix)
 *  restreinte à [since, until], triée par t, nombres finis seulement. `[]` quand l'extension est éteinte,
 *  que `weather` est nul ou qu'il n'y a pas de série (serveur plus ancien, pas de lieu, pas de données). */
export function outsideSeries(weather, since, until) {
  if (!weather?.enabled || !Array.isArray(weather.hourly)) return [];
  return weather.hourly
    .filter((p) => Array.isArray(p) && Number.isFinite(p[0]) && Number.isFinite(p[1]) && p[0] >= since && p[0] <= until)
    .map((p) => [p[0], p[1]])
    .sort((a, b) => a[0] - b[0]);
}

/** La ligne qui renvoie au Mac, sur chaque page d'extension. */
export const ON_THE_MAC = "Se règle dans Ostal Server, sur le Mac";

/** L'état d'une extension en un mot, pour la liste. */
export const stateLabel = (view) => (view?.enabled ? "Active" : "Inactive");

/** La valeur de la rangée « Extensions » de Réglages : « 1 active », « 2 actives » ou « Aucune active »
 *  (`""` tant que la liste n'est pas arrivée). */
export function activeValue(list) {
  if (!Array.isArray(list)) return "";
  const n = list.filter((e) => e?.enabled).length;
  if (n === 0) return "Aucune active";
  return n === 1 ? "1 active" : `${n} actives`;
}

/** Ce que dit la page de la météo, d'après `view.status` (lieu, dernier relevé). */
export function weatherStatusText(view) {
  const status = view?.status ?? {};
  if (!view?.enabled) return "Inactive : Ostal n'appelle pas Open-Meteo.";
  if (!status.place) return "Aucun lieu choisi : Ostal ne relève rien tant qu'il n'y en a pas.";
  if (!status.reading) return status.failing ? `${status.place} : Open-Meteo ne répond pas pour l'instant, nouvel essai dans quelques minutes.` : `${status.place} : premier relevé en cours…`;
  const at = clock(status.reading.at);
  return status.failing ? `${status.place} : dernier relevé à ${at} (Open-Meteo ne répond pas pour l'instant).` : `${status.place} : dernier relevé à ${at}.`;
}

/** La phrase d'une erreur de l'API des extensions. */
export function errorText(error) {
  if (error?.detail) return error.detail;
  if (isMissingRoute(error)) return "Ce serveur ne gère pas encore les extensions : mettez-le à jour.";
  return "Échec, réessayez.";
}

// ---------------------------------------------------------------------------
// Volets Somfy (extension « somfy ») : seul l'état (`status`) est montré ; ni l'identifiant ni le
// choix des volets ne quittent le Mac.
// ---------------------------------------------------------------------------

/** La phrase d'état de la page Somfy, d'après `view.status` (jamais d'identifiant ni d'adresse). */
export function somfyStatusText(view) {
  const status = view?.status ?? {};
  const n = status.devices ?? 0;
  const shutters = `${n} volet${n > 1 ? "s" : ""}`;
  switch (status.state) {
    case "off": return "Inactive : Ostal n'appelle pas le cloud de Somfy.";
    case "unconfigured": return "Aucun compte TaHoma : Ostal n'appelle pas Somfy tant qu'il manque.";
    case "waiting": return "Connexion à Somfy en cours…";
    case "offline": return n ? `Somfy ne répond pas pour l'instant : ${shutters} dans Ostal, d'après la dernière liste connue.` : "Somfy ne répond pas pour l'instant : nouvel essai dans quelques minutes.";
    case "rejected": return "Somfy refuse l'identifiant ou le mot de passe. Ostal n'essaiera plus tant qu'ils ne changent pas (réessayer trop souvent risque de bloquer le compte).";
    case "ok": return n ? `Connecté à Somfy : ${shutters} dans Ostal.` : "Connecté à Somfy, mais aucun volet n'est montré dans Ostal.";
    default: return "";
  }
}

/** La dernière erreur d'ordre, ou `null`. */
export const somfyLastError = (view) => view?.status?.last_error ?? null;

// ---------------------------------------------------------------------------
// Bbox (extension « bbox ») : la box de la maison, source de la présence Wi-Fi. Seul l'état
// (`status`) est montré, jamais l'adresse ni le mot de passe.
// ---------------------------------------------------------------------------

/** La phrase d'état de la page Bbox, d'après `view.status` (jamais d'adresse ni de mot de passe). */
export function bboxStatusText(view) {
  const status = view?.status ?? {};
  const n = status.devices ?? 0;
  const seen = n === 0 ? "aucun appareil actif" : `${n} appareil${n > 1 ? "s" : ""} actif${n > 1 ? "s" : ""}`;
  switch (status.state) {
    case "off": return "Inactive : Ostal n'interroge pas la box, la présence ne suit que les raccourcis « Je pars » et « Je rentre ».";
    case "legacy": return "Ancien réglage de la box encore lu tel quel : la reprise dans l'extension a échoué, voir Ostal Server sur le Mac.";
    case "unconfigured": return "Le mot de passe de la box manque : Ostal n'interroge pas la box tant qu'il n'est pas saisi dans Ostal Server.";
    case "waiting": return "Premier relevé en cours…";
    case "unreachable": return "La box ne répond pas pour l'instant : la présence est figée, le mode de la maison ne change pas.";
    case "busy": return "La box n'accepte pas de connexion pour l'instant : la présence est figée, nouvel essai dans moins d'une heure.";
    case "no_session": return "La box n'ouvre pas de session : la présence est figée. Ostal n'essaiera plus tant que la box n'est pas reliée de nouveau dans Ostal Server ; vérifiez son mot de passe.";
    case "refused": return "La box refuse le mot de passe. Ostal n'essaiera plus tant qu'il ne change pas (la box pourrait bloquer l'accès).";
    case "ok": return Number.isFinite(status.last_ok) ? `Box reliée : ${seen} sur le Wi-Fi (relevé à ${clock(status.last_ok)}).` : `Box reliée : ${seen} sur le Wi-Fi.`;
    default: return "";
  }
}
