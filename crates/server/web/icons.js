// Pictogrammes en SVG (traits fins, couleur = currentColor), dessinés à la main comme ceux du
// client : jamais un glyphe de police.
const svg = (inner) =>
  `<svg viewBox="0 0 28 28" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${inner}</svg>`;

export const ICONS = {
  lightOn: svg('<path d="M14 3.5a7 7 0 0 0-4 12.7c.8.7 1.2 1.5 1.2 2.5v.8h5.6v-.8c0-1 .4-1.8 1.2-2.5A7 7 0 0 0 14 3.5z" fill="currentColor" fill-opacity=".25"/><path d="M11.5 23h5M12 20.5h4"/>'),
  lightOff: svg('<path d="M14 3.5a7 7 0 0 0-4 12.7c.8.7 1.2 1.5 1.2 2.5v.8h5.6v-.8c0-1 .4-1.8 1.2-2.5A7 7 0 0 0 14 3.5z"/><path d="M11.5 23h5M12 20.5h4"/>'),
  plugOn: svg('<path d="M10 3.5v5M18 3.5v5M7.5 8.5h13v4a6.5 6.5 0 0 1-13 0z" fill="currentColor" fill-opacity=".25"/><path d="M14 19v5"/>'),
  plugOff: svg('<path d="M10 3.5v5M18 3.5v5M7.5 8.5h13v4a6.5 6.5 0 0 1-13 0z"/><path d="M14 19v5"/>'),
  doorClosed: svg('<rect x="7" y="3.5" width="14" height="21" rx="1.5"/><circle cx="17.5" cy="14.5" r="1" fill="currentColor"/>'),
  doorOpen: svg('<path d="M7 24.5V4.5l10 2.5v17z"/><path d="M17 8.5h4v16"/><circle cx="14.2" cy="15" r=".9" fill="currentColor"/>'),
  windowClosed: svg('<rect x="5" y="4.5" width="18" height="19" rx="1.5"/><path d="M14 4.5v19M5 14h18"/>'),
  windowOpen: svg('<path d="M5 4.5h18v19H5z"/><path d="M14 4.5l7 3v13l-7 3.5"/>'),
  thermometer: svg('<path d="M12 16.2V5.5a2 2 0 0 1 4 0v10.7a4.5 4.5 0 1 1-4 0z"/><path d="M14 10v8"/>'),
  button: svg('<circle cx="14" cy="14" r="9"/><circle cx="14" cy="14" r="3.5" fill="currentColor" fill-opacity=".25"/>'),
  generic: svg('<rect x="5.5" y="5.5" width="17" height="17" rx="4"/><circle cx="14" cy="14" r="2" fill="currentColor"/>'),
  bridge: svg('<rect x="4" y="9" width="20" height="10" rx="2"/><path d="M8 14h.01M12 14h.01M16 14h4"/>'),
  camera: svg('<rect x="3.5" y="8" width="15" height="12" rx="2"/><path d="M18.5 12.5l6-3v9l-6-3"/>'),
  home: svg('<path d="M4 13.5L14 4.5l10 9"/><path d="M6.5 12v11.5h15V12"/><path d="M11.5 23.5v-6h5v6"/>'),
  // Plein écran (⤢) et sortie du plein écran (⤡) : deux flèches qui s'écartent ou se rapprochent.
  fullscreenEnter: svg('<path d="M16.5 4.5h7v7M23.5 4.5l-8 8M11.5 23.5h-7v-7M4.5 23.5l8-8"/>'),
  fullscreenExit: svg('<path d="M23.5 12.5h-7v-7M16.5 12.5l8-8M4.5 15.5h7v7M11.5 15.5l-8 8"/>'),
  plan: svg('<rect x="4" y="5" width="20" height="18" rx="1.5"/><path d="M4 14h9M13 5v18M17 14h7"/>'),
  phone: svg('<rect x="9" y="3.5" width="10" height="21" rx="2.2"/><path d="M13 21.5h2"/>'),
  thermo: svg('<path d="M12 16.2V5.5a2 2 0 0 1 4 0v10.7a4.5 4.5 0 1 1-4 0z"/>'),
};

// Pictogrammes de la charte (grille de 24, trait de 1,8) : barre du bas, modes, états. Aucun
// attribut `style` (la politique de sécurité de la page l'interdit).
const svg24 = (inner, width = 1.75) =>
  `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="${width}" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${inner}</svg>`;

Object.assign(ICONS, {
  tabHome: svg24('<path d="M15 21v-8a1 1 0 0 0-1-1h-4a1 1 0 0 0-1 1v8"/><path d="M3 10a2 2 0 0 1 .709-1.528l7-5.999a2 2 0 0 1 2.582 0l7 5.999A2 2 0 0 1 21 10v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/>', 1.75),
  tabPlan: svg24('<path d="M14.106 5.553a2 2 0 0 0 1.788 0l3.659-1.83A1 1 0 0 1 21 4.619v12.764a1 1 0 0 1-.553.894l-4.553 2.277a2 2 0 0 1-1.788 0l-4.212-2.106a2 2 0 0 0-1.788 0l-3.659 1.83A1 1 0 0 1 3 19.381V6.618a1 1 0 0 1 .553-.894l4.553-2.277a2 2 0 0 1 1.788 0z"/><path d="M15 5.764v15"/><path d="M9 3.236v15"/>', 1.75),
  // Maison : le segment Liste · Plan (la liste à puces ; le Plan reprend la carte pliée de l'ancien onglet).
  viewList: svg24('<path d="M9 6h11"/><path d="M9 12h11"/><path d="M9 18h11"/><path d="M4.5 6h.01"/><path d="M4.5 12h.01"/><path d="M4.5 18h.01"/>', 2),
  sliders: svg24('<path d="M4 7h9"/><path d="M17 7h3"/><circle cx="15" cy="7" r="2"/><path d="M4 12h3"/><path d="M11 12h9"/><circle cx="9" cy="12" r="2"/><path d="M4 17h11"/><path d="M19 17h1"/><circle cx="17" cy="17" r="2"/>', 1.75),
  tabTemp: svg24('<path d="M14 4v10.5a4 4 0 1 1-4 0V4a2 2 0 0 1 4 0Z"/>', 1.75),
  tabCamera: svg24('<path d="m16 13 5.223 3.482a.5.5 0 0 0 .777-.416V7.87a.5.5 0 0 0-.752-.432L16 10.5"/><rect x="2" y="6" width="14" height="12" rx="2"/>', 1.75),
  // Un pictogramme par mode : maison (Présent), porte qui s'ouvre (Absent), lune (Nuit), avion (Vacances).
  modePresent: svg24('<path d="M15 21v-8a1 1 0 0 0-1-1h-4a1 1 0 0 0-1 1v8"/><path d="M3 10a2 2 0 0 1 .709-1.528l7-5.999a2 2 0 0 1 2.582 0l7 5.999A2 2 0 0 1 21 10v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/>', 1.75),
  modeAbsent: svg24('<path d="M9 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h4"/><path d="m16 17 5-5-5-5"/><path d="M21 12H9"/>', 1.75),
  modeNuit: svg24('<path d="M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9Z"/>', 1.75),
  modeVacances: svg24('<path d="M17.8 19.2 16 11l3.5-3.5C21 6 21.5 4 21 3c-1-.5-3 0-4.5 1.5L13 8 4.8 6.2c-.5-.1-.9.1-1.1.5l-.3.5c-.2.5-.1 1 .3 1.3L9 12l-2 3H4l-1 1 3 2 2 3 1-1v-3l3-2 3.5 5.3c.3.4.8.5 1.3.3l.5-.2c.4-.3.6-.7.5-1.2z"/>', 1.75),
  alert: svg24('<path d="M12 4 2.5 20h19z"/><path d="M12 10v4M12 17h.01"/>', 2),
  okCircle: svg24('<circle cx="12" cy="12" r="9"/><path d="M8 12.5l2.5 2.5L16 9.5"/>', 2),
  blocked: svg24('<circle cx="12" cy="12" r="9"/><path d="M5.6 18.4 18.4 5.6"/>', 2.2),
  // ✕ simple (erreur de champ) ; `errorX` est le rond barré (événement critique, notification d'erreur).
  fieldX: svg24('<path d="M18 6 6 18"/><path d="m6 6 12 12"/>', 2.5),
  errorX: svg24('<circle cx="12" cy="12" r="9"/><path d="M9 9l6 6M15 9l-6 6"/>', 2.2),
  info: svg24('<circle cx="12" cy="12" r="9"/><path d="M12 11v5M12 8h.01"/>', 2),
  check: svg24('<path d="M5 12.5l4.5 4.5L19 7.5"/>', 2.6),
  chevron: svg24('<path d="M9 6l6 6-6 6"/>', 2),
  chevronBack: svg24('<path d="M15 6l-6 6 6 6"/>', 2.2),
  chevronDown: svg24('<path d="m6 9 6 6 6-6"/>', 2.5),
  // Événements : l'horloge qui revient en arrière (rangée de titre de Caméras).
  history: svg24('<path d="M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8"/><path d="M3 3v5h5"/><path d="M12 7v5l4 2"/>', 1.75),
  // « ⋯ » : le bouton Réglages de la rangée de titre.
  more: svg24('<circle cx="12" cy="12" r="1"/><circle cx="19" cy="12" r="1"/><circle cx="5" cy="12" r="1"/>', 1.75),
  person: svg24('<circle cx="12" cy="8" r="3.5"/><path d="M5 20c.8-3.8 3.6-6 7-6s6.2 2.2 7 6"/>', 1.6),
  car: svg24('<path d="M4 15l1.5-5A2 2 0 0 1 7.4 8.6h9.2a2 2 0 0 1 1.9 1.4L20 15v3h-2v-1H6v1H4z"/><circle cx="7.5" cy="15.5" r="1"/><circle cx="16.5" cy="15.5" r="1"/>', 1.6),
  paw: svg24('<circle cx="7" cy="10" r="1.6"/><circle cx="12" cy="7" r="1.6"/><circle cx="17" cy="10" r="1.6"/><path d="M8.5 17c0-2.3 1.6-4 3.5-4s3.5 1.7 3.5 4c0 1.4-1.2 2-2.2 2-.5 0-.9-.2-1.3-.2s-.8.2-1.3.2c-1 0-2.2-.6-2.2-2z"/>', 1.6),
});

/** Le pictogramme du mode (maison, porte, lune, avion) ; un mode inconnu prend celui de Présent. */
export const modeIcon = (id) => ({ absent: ICONS.modeAbsent, nuit: ICONS.modeNuit, vacances: ICONS.modeVacances })[id] ?? ICONS.modePresent;

/** Le pictogramme d'un événement de détection d'après sa première classe. */
export const eventIcon = (classes) => ({ personne: ICONS.person, vehicule: ICONS.car, chat: ICONS.paw, chien: ICONS.paw })[classes?.[0]] ?? ICONS.generic;

/** Volet : le rideau descend d'autant que le volet est fermé (`open` en pour cent, ou inconnu). */
export function shutterIcon(open) {
  const closed = open == null ? 0.5 : (100 - Math.max(0, Math.min(100, open))) / 100;
  const h = Math.round(15 * closed);
  const slats = [];
  for (let y = 11; y < 9.5 + h; y += 3) slats.push(`<path d="M7 ${y.toFixed(1)}h14"/>`);
  // Le caisson en haut est toujours plein ; un volet ouvert montre une flèche vers le haut.
  const arrow = open != null && open >= 99 ? '<path d="M10.5 18.5l3.5-3.5 3.5 3.5"/>' : "";
  return svg(`<rect x="5" y="4.5" width="18" height="20" rx="1.5"/><rect x="5" y="4.5" width="18" height="5" rx="1.5" fill="currentColor" fill-opacity=".35"/>${slats.join("")}${arrow}${open == null ? '<path d="M14 17v3" />' : ""}`);
}

// Pictogrammes des rangées de pièce et des fiches (maquettes Mob-Maison, trait de 1,75, grille de 24).
Object.assign(ICONS, {
  rowLight: svg24('<path d="M15 14c.2-1 .7-1.7 1.5-2.5 1-.9 1.5-2.2 1.5-3.5A6 6 0 0 0 6 8c0 1 .2 2.2 1.5 3.5.7.7 1.3 1.5 1.5 2.5"/><path d="M9 18h6"/><path d="M10 22h4"/>', 1.75),
  rowPlug: svg24('<path d="M12 22v-5"/><path d="M9 8V2M15 8V2"/><path d="M18 8v5a4 4 0 0 1-4 4h-4a4 4 0 0 1-4-4V8Z"/>', 1.75),
  rowShutter: svg24('<rect x="3" y="3" width="18" height="18" rx="2"/><path d="M3 8h18M3 13h18M3 18h18"/>', 1.75),
  rowDoor: svg24('<path d="M5 21V4a1 1 0 0 1 1-1h12a1 1 0 0 1 1 1v17"/><path d="M3 21h18"/><path d="M15 12h.01"/>', 1.75),
  rowDoorOpen: svg24('<path d="M5 21V4a1 1 0 0 1 1-1h6l5 2v16"/><path d="M3 21h18"/><path d="M13 12h.01"/>', 1.75),
  rowWindow: svg24('<rect x="5" y="3" width="14" height="18" rx="1"/><path d="M12 3v18M5 12h14"/>', 1.75),
  rowThermo: svg24('<path d="M14 4v10.5a4 4 0 1 1-4 0V4a2 2 0 0 1 4 0Z"/>', 1.75),
  rowHumidity: svg24('<path d="M12 22a7 7 0 0 0 7-7c0-2-1-3.9-3-5.5s-3.5-4-4-6.5c-.5 2.5-2 4.9-4 6.5C6 11.1 5 13 5 15a7 7 0 0 0 7 7z"/>', 1.75),
  rowBattery: svg24('<path d="M22 14v-4"/><path d="M6 14v-4"/><rect x="2" y="6" width="16" height="12" rx="2"/>', 1.75),
  rowBridge: svg24('<rect x="3" y="14" width="18" height="6" rx="2"/><path d="M7 17h.01M12 14v-4"/><path d="M8.5 7.5a5 5 0 0 1 7 0"/>', 1.75),
  rowButton: svg24('<circle cx="12" cy="12" r="8"/><circle cx="12" cy="12" r="2.5"/>', 1.75),
  rowGeneric: svg24('<rect x="5" y="5" width="14" height="14" rx="3"/>', 1.75),
  arrowDown: svg24('<path d="M12 5v14"/><path d="m19 12-7 7-7-7"/>', 1.75),
  arrowUp: svg24('<path d="M12 19V5"/><path d="m5 12 7-7 7 7"/>', 1.75),
  stopSquare: svg24('<rect x="6" y="6" width="12" height="12" rx="1"/>', 1.75),
  chevUp: svg24('<path d="m18 15-6-6-6 6"/>', 1.75),
  chevDown: svg24('<path d="m6 9 6 6 6-6"/>', 1.75),
  // « ≡ » : la poignée du mode Modifier (ordre des pièces).
  grip: svg24('<path d="M4 7h16"/><path d="M4 12h16"/><path d="M4 17h16"/>', 1.75),
  chevRight: svg24('<path d="m9 18 6-6-6-6"/>', 1.75),
});

export function mountIcons(root = document) {
  root.querySelectorAll("[data-ico]").forEach((el) => { el.innerHTML = ICONS[el.dataset.ico] ?? ""; });
}
