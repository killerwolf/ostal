// Essai à la main (non embarqué dans le serveur) : node crates/server/web/cameras.test.mjs
// Les textes d'une vignette de caméra : un état au pied, rien au centre sauf « Connexion… ».
import assert from "node:assert/strict";
import { VIDEO_UNSUPPORTED, cameraAlert, cameraFoot, cameraTrouble, thumbState } from "./cameras.js";

const modes = { present: "eteinte", absent: "surveillance", nuit: "surveillance", vacances: "surveillance" };
const cam = (name, state = "online", m = modes) => ({ id: name, name, status: { state }, modes: m });

// Le pied : Arrêtée, En direct, Surveillance, Ne répond plus.
{
  assert.deepEqual(cameraFoot(cam("Entrée"), "present"), { text: "Arrêtée", tone: "muted" });
  assert.deepEqual(cameraFoot(cam("Garage", "online", { present: "diffusion" }), "present"), { text: "En direct", tone: "ok" });
  assert.deepEqual(cameraFoot(cam("Garage"), "absent"), { text: "Surveillance", tone: "ok" });
  assert.deepEqual(cameraFoot(cam("Garage", "unreachable", { present: "diffusion" }), "present"), { text: "Ne répond plus", tone: "warn" });
  assert.deepEqual(cameraFoot(cam("Garage", "online", { present: "diffusion" }), "present", { problem: true }), { text: "Ne répond plus", tone: "warn" });
  assert.deepEqual(cameraFoot(cam("Garage", "checking", { present: "diffusion" }), "present"), { text: "Connexion…", tone: "muted" });
  assert.equal(cameraFoot(cam("Garage", "online", { present: "diffusion" }), "present", { still: true }).text, "Image fixe");
  // Aucune image encore : « En direct » au pied d'un cadre vide serait faux.
  assert.deepEqual(cameraFoot(cam("Garage", "online", { present: "diffusion" }), "present", { waiting: "Connexion…" }), { text: "Connexion…", tone: "muted" });
  assert.equal(cameraFoot(cam("Garage", "unreachable", { present: "diffusion" }), "present", { waiting: "Connexion…" }).text, "Ne répond plus");
  // Un serveur plus ancien n'envoie pas les modes : la caméra diffuse.
  assert.equal(cameraFoot({ name: "Vieille", status: { state: "online" } }, "present").text, "En direct");
  // Arrêtée dans ce mode : même hors de portée, on dit « Arrêtée » (rien n'est attendu d'elle).
  assert.equal(cameraFoot(cam("Entrée", "unreachable"), "present").text, "Arrêtée");
}

// Le centre : « Connexion… » et « Reconnexion… » seulement ; jamais « Ne répond plus » (il est au pied et dans la ligne d'alerte).
{
  assert.deepEqual(thumbState({ kind: "live", text: "" }), { center: "", unsupported: false, problem: false });
  assert.equal(thumbState({ kind: "connecting", text: "Image en cours de chargement…" }).center, "Connexion…");
  assert.equal(thumbState({ kind: "retry", text: "Flux interrompu, reprise…" }).center, "Reconnexion…");
  assert.equal(thumbState({ kind: "retry", text: "La caméra ne répond pas." }).center, "Reconnexion…");
  const unsupported = thumbState({ kind: "error", text: "Codec H265 non pris en charge", code: "unsupported" });
  assert.deepEqual(unsupported, { center: "", unsupported: true, problem: false });
  assert.deepEqual(thumbState({ kind: "error", text: "Caméra introuvable" }), { center: "", unsupported: false, problem: true });
  assert.deepEqual(thumbState({ kind: "error", text: "Session terminée", code: "session" }), { center: "", unsupported: false, problem: false });
}

// « Vidéo non prise en charge » : une seule phrase, avec ce qu'il faut faire.
assert.equal(VIDEO_UNSUPPORTED, "Vidéo non prise en charge · iOS 17 requis");

// La ligne d'alerte de l'onglet : une caméra, ou le compte ; les caméras arrêtées dans ce mode n'y comptent pas.
{
  const live = { present: "diffusion" };
  assert.equal(cameraAlert([cam("Garage", "online", live), cam("Jardin", "online", live)], "present"), null);
  const one = cameraAlert([cam("Garage", "unreachable", live), cam("Jardin", "online", live)], "present");
  assert.deepEqual(one, { count: 1, ids: ["Garage"], text: "Garage ne répond plus" });
  const two = cameraAlert([cam("Jardin", "unreachable", live), cam("Garage", "unreachable", live)], "present");
  assert.equal(two.text, "2 caméras ne répondent plus");
  assert.deepEqual(two.ids, ["Garage", "Jardin"], "dans l'ordre alphabétique");
  assert.equal(cameraAlert([cam("Entrée", "unreachable")], "present"), null, "arrêtée : rien à signaler");
  assert.equal(cameraAlert(undefined, "present"), null);
}
// La fiche d'une caméra muette : la cause en clair, le début de la panne seulement s'il est connu.
{
  const now = new Date(2026, 11, 12, 20, 0).getTime();
  const mute = (extra) => ({ id: "7", name: "Garage", status: { state: "unreachable", ...extra } });
  const t = cameraTrouble(mute({ problem: "unauthorized", detail: "401", since: new Date(2026, 11, 11, 18, 2).getTime() / 1000 }), now);
  assert.equal(t.since, "depuis hier 18:02");
  assert.match(t.cause, /mot de passe/);
  assert.equal(cameraTrouble(mute({ problem: "unreachable" }), now).since, null, "date inconnue : rien d'inventé");
  for (const problem of ["unreachable", "unauthorized", "not_found", "protocol", "failed", undefined]) {
    assert.doesNotMatch(JSON.stringify(cameraTrouble(mute({ problem, detail: "détail brut" }), now)), /détail brut|RTSP|IPv6|injoignable/i);
  }
}
console.log("cameras.test.mjs : ok");
