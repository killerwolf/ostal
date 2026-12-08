// Essai à la main (non embarqué dans le serveur) : node crates/server/web/cameras.test.mjs
// Les textes d'une vignette de caméra : un état au pied, rien au centre sauf « Connexion… ».
import assert from "node:assert/strict";
import { VIDEO_UNSUPPORTED, cameraAlert, cameraFoot, thumbState } from "./cameras.js";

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
console.log("cameras.test.mjs : ok");
