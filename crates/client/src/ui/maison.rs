//! Onglet « Maison », vue Liste : toute la maison en **cartes par pièce** (rayon `group`, 12), en
//! grille adaptée à la largeur (3 colonnes au plus, chacune d'au moins 300 px), comme l'app web
//! (`crates/server/web/app.js`, `tiles.js` : `roomModel`). Chaque carte a une bande d'en-tête (le
//! nom de la pièce, l'étage en petit quand la liste n'est pas groupée, les lectures des capteurs et
//! la température moyenne collée au bord droit) puis une rangée par appareil : icône, nom, valeur
//! et, à droite, sa commande (interrupteur d'une lumière, flèche d'un volet). Un clic sur la rangée
//! ouvre la fiche. Une prise n'a pas d'interrupteur ici (elle alimente parfois un frigo : on
//! l'allume depuis sa fiche), comme sur les anciennes tuiles.
//!
//! Aussi : le segment Liste · Plan, le menu « Affichage » (grouper par étage, trier, « Modifier mon
//! ordre… ») et le mode Modifier mon ordre (glisser par les poignées). Le rangement lui-même est
//! dans `ostal_client::affichage` (fonctions pures, même fixture que l'app web).
//!
//! La partie « quoi afficher » (`room_card`, `bridges_card`, `columns_for`, `card_height`) est pure
//! et testée ; le dessin n'en dépend que par ces résultats.

use std::collections::{BTreeMap, HashMap};
use std::time::Instant;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Rect, RichText, Sense, Stroke, StrokeKind, Ui,
    Vec2,
};
use ostal_client::affichage::{self, Affichage, Arranged, FloorRef, RoomRef, Tri, BRIDGES, LOOSE};
use ostal_client::model::Device;
use protocol::automation::CoverCommand;
use protocol::home::HomePlan;
use protocol::wire::WireStatus;

use super::devices::{self, Expect, Layout, Outcome, TileAction};
use super::theme;
use super::tile_icons::{self, IconKind};

/// Une carte fait au moins 300 px de large ; 3 colonnes au plus (comme l'app web sur bureau).
pub const CARD_MIN_W: f32 = 300.0;
pub const MAX_COLUMNS: usize = 3;
/// Écart entre deux cartes, et entre un titre d'étage et ses cartes.
const GAP: f32 = 12.0;
/// Bande d'en-tête et rangée d'appareil : 44 px (plus un trait de 1 px entre deux).
pub const HEAD_H: f32 = 44.0;
pub const ROW_H: f32 = 44.0;
const LINE: f32 = 1.0;
/// Titre d'étage (liste groupée) : hauteur de sa ligne.
const FLOOR_TITLE_H: f32 = 28.0;
/// Marges intérieures d'une carte.
const PAD: f32 = 14.0;

/// Ce qu'est un appareil dans une carte : l'ordre des rangées suit ce rang (lumières, prises,
/// volets, autres, puis thermomètres et ouvrants quand ils sont en rangées).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Light,
    Plug,
    Cover,
    Info,
    Thermo,
    Door,
}

fn kind_of(icon: IconKind) -> Kind {
    match icon {
        IconKind::LightOn | IconKind::LightOff => Kind::Light,
        IconKind::Plug { .. } => Kind::Plug,
        IconKind::Shutter { .. } => Kind::Cover,
        IconKind::Thermometer => Kind::Thermo,
        IconKind::Opening(_) => Kind::Door,
        IconKind::Button | IconKind::Generic => Kind::Info,
    }
}

/// La couleur d'une valeur.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Normal,
    /// Lumière allumée.
    Lueur,
    /// Ouvert, injoignable, pile faible.
    Warn,
}

/// La commande à droite d'une rangée.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Control {
    None,
    /// L'interrupteur d'une lumière.
    Switch {
        on: bool,
    },
    /// La flèche d'un volet : ouvrir, fermer ou arrêter.
    Cover(CoverCommand),
}

/// Une rangée d'appareil.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub id: u64,
    pub kind: Kind,
    pub name: String,
    pub icon: IconKind,
    pub value: String,
    pub tone: Tone,
    pub control: Control,
    /// Une commande vient de partir : un clic de plus sur la commande est ignoré.
    pub busy: bool,
}

/// Une lecture de la bande d'en-tête (humidité, porte, pile faible…) ; un clic ouvre la fiche.
#[derive(Debug, Clone, PartialEq)]
pub struct Pill {
    pub id: u64,
    pub text: String,
    pub warn: bool,
}

/// Une carte de pièce, prête à dessiner.
#[derive(Debug, Clone, PartialEq)]
pub struct Card {
    pub title: String,
    /// L'étage, en petit à côté du nom (non groupé, à partir de deux étages).
    pub floor: Option<String>,
    pub pills: Vec<Pill>,
    /// Température moyenne de la pièce, collée au bord droit de la bande.
    pub temp: Option<f64>,
    pub rows: Vec<Row>,
    /// Une lumière est allumée : la bande prend un peu de lueur.
    pub lit: bool,
    /// Un appareil ne répond plus : le contour passe en orange.
    pub alert: bool,
}

fn row_of(d: &Device, expect: Option<&Expect>, now: Instant) -> Row {
    let pending = expect.filter(|e| e.pending(d, now));
    let tile = devices::tile_of(d, pending);
    let kind = kind_of(tile.icon);
    let mut value = tile.value.clone().unwrap_or_default();
    let mut tone = if tile.value_warn {
        Tone::Warn
    } else if tile.lit {
        Tone::Lueur
    } else {
        Tone::Normal
    };
    if let Some((severity, small)) = &tile.small {
        if severity.is_some() {
            tone = Tone::Warn;
        }
        value = if value.is_empty() {
            small.clone()
        } else {
            format!("{value} · {small}")
        };
    }
    if let Some(since) = &tile.since {
        value = format!("{value} {since}");
    }
    let control = match tile.action {
        TileAction::Toggle => Control::Switch { on: tile.lit },
        TileAction::Cover(command) => Control::Cover(command),
        TileAction::Detail => Control::None,
    };
    Row {
        id: d.info.node_id,
        kind,
        name: d.info.name.clone(),
        icon: tile.icon,
        value,
        tone,
        control,
        busy: pending.is_some_and(|e| e.blocks_click(now)),
    }
}

fn by_name(a: &Device, b: &Device) -> std::cmp::Ordering {
    a.info
        .name
        .to_lowercase()
        .cmp(&b.info.name.to_lowercase())
        .then(a.info.node_id.cmp(&b.info.node_id))
}

/// La carte d'une pièce. `named` : « Sans pièce » (pas de moyenne ; les capteurs y sont des
/// rangées comme les autres appareils).
pub fn room_card(
    title: &str,
    ids: &[u64],
    devices: &BTreeMap<u64, Device>,
    average: Option<f64>,
    named: bool,
    expect: &HashMap<u64, Expect>,
    now: Instant,
) -> Card {
    let mut list: Vec<&Device> = ids.iter().filter_map(|id| devices.get(id)).collect();
    list.sort_by(|a, b| by_name(a, b));
    let rows_all: Vec<Row> = list
        .iter()
        .map(|d| row_of(d, expect.get(&d.info.node_id), now))
        .collect();
    let is_sensor = |r: &Row| matches!(r.kind, Kind::Thermo | Kind::Door);
    let mut rows: Vec<Row> = rows_all
        .iter()
        .filter(|r| named || !is_sensor(r))
        .cloned()
        .collect();
    rows.sort_by_key(|r| r.kind);
    let sensors: Vec<(&Device, &Row)> = if named {
        Vec::new()
    } else {
        list.iter()
            .copied()
            .zip(&rows_all)
            .filter(|(_, r)| is_sensor(r))
            .collect()
    };
    let door_count = sensors.iter().filter(|(_, r)| r.kind == Kind::Door).count();
    let thermo_count = sensors
        .iter()
        .filter(|(d, r)| r.kind == Kind::Thermo && !devices::is_stale(d))
        .count();
    let (mut alerts, mut doors, mut reads) = (Vec::new(), Vec::new(), Vec::new());
    for (d, r) in &sensors {
        let id = d.info.node_id;
        if devices::is_stale(d) {
            let word = if matches!(d.status, WireStatus::Connecting) {
                "connexion…"
            } else {
                devices::UNREACHABLE
            };
            alerts.push(Pill {
                id,
                text: format!("{} · {word}", d.info.name),
                warn: true,
            });
            continue;
        }
        if d.battery_low() {
            alerts.push(Pill {
                id,
                text: "Pile faible".into(),
                warn: true,
            });
        }
        if r.kind == Kind::Door {
            if let Some(open) = d.open() {
                let word = devices::open_label(open);
                doors.push(Pill {
                    id,
                    text: if door_count > 1 {
                        format!("{} · {word}", d.info.name)
                    } else {
                        word.to_string()
                    },
                    warn: open,
                });
            }
            continue;
        }
        let humidity = d.humidity().map(|h| format!("{:.0} %", h.value));
        if thermo_count > 1 {
            let bits: Vec<String> = d
                .temperature()
                .map(|t| format!("{:.1} °C", t.value).replace('.', ","))
                .into_iter()
                .chain(humidity)
                .collect();
            if !bits.is_empty() {
                reads.push(Pill {
                    id,
                    text: format!("{} : {}", d.info.name, bits.join(" · ")),
                    warn: false,
                });
            }
        } else if let Some(h) = humidity.filter(|_| !d.battery_low()) {
            reads.push(Pill {
                id,
                text: h,
                warn: false,
            });
        }
    }
    let mut pills = alerts;
    pills.extend(doors);
    pills.extend(reads);
    Card {
        title: title.to_string(),
        floor: None,
        pills,
        temp: average,
        lit: rows.iter().any(|r| r.icon == IconKind::LightOn),
        alert: list
            .iter()
            .any(|d| matches!(d.status, WireStatus::Unreachable { .. })),
        rows,
    }
}

/// La carte « Ponts » : une rangée par pont, « 3 appareils » en valeur, sans commande.
pub fn bridges_card(ids: &[u64], devices: &BTreeMap<u64, Device>) -> Card {
    let mut rows: Vec<Row> = ids
        .iter()
        .filter_map(|id| devices.get(id))
        .map(|d| {
            let n = devices
                .values()
                .filter(|o| o.info.bridge.is_some_and(|b| b.node_id == d.info.node_id))
                .count();
            let stale = devices::is_stale(d);
            let (value, tone) = if stale {
                if matches!(d.status, WireStatus::Connecting) {
                    ("connexion…".to_string(), Tone::Normal)
                } else {
                    (devices::UNREACHABLE.to_string(), Tone::Warn)
                }
            } else {
                (
                    format!("{n} appareil{}", if n > 1 { "s" } else { "" }),
                    Tone::Normal,
                )
            };
            Row {
                id: d.info.node_id,
                kind: Kind::Info,
                name: d.info.name.clone(),
                icon: IconKind::Generic,
                value,
                tone,
                control: Control::None,
                busy: false,
            }
        })
        .collect();
    rows.sort_by_key(|r| r.name.to_lowercase());
    Card {
        title: "Ponts".into(),
        floor: None,
        pills: Vec::new(),
        temp: None,
        lit: false,
        alert: ids
            .iter()
            .filter_map(|id| devices.get(id))
            .any(|d| matches!(d.status, WireStatus::Unreachable { .. })),
        rows,
    }
}

/// Colonnes de cartes qui tiennent dans `width` : au moins une, au plus trois.
pub fn columns_for(width: f32) -> usize {
    (((width + GAP + 0.5) / (CARD_MIN_W + GAP)).floor() as usize).clamp(1, MAX_COLUMNS)
}

/// Hauteur d'une carte : la bande, puis ses rangées (un trait de 1 px au-dessus de chacune).
pub fn card_height(rows: usize) -> f32 {
    HEAD_H + rows as f32 * (ROW_H + LINE)
}

/// Les pièces montrées par la Liste (celles qui ont un appareil), dans l'ordre du plan, et les
/// étages : l'entrée des fonctions pures d'`affichage`.
pub fn shown_rooms(plan: &HomePlan, layout: &Layout) -> (Vec<FloorRef>, Vec<RoomRef>) {
    let floors = plan
        .floors
        .iter()
        .map(|f| FloorRef {
            id: f.id.to_string(),
            name: f.name.clone(),
        })
        .collect();
    let rooms = layout
        .groups
        .iter()
        .filter_map(|g| {
            g.key.map(|(floor, room)| RoomRef {
                key: affichage::room_key(floor, room),
                title: g.title.clone(),
                floor: floor.to_string(),
            })
        })
        .collect();
    (floors, rooms)
}

/// Le rangement de la Liste selon les réglages.
pub fn arranged(plan: &HomePlan, layout: &Layout, a: &Affichage) -> Arranged {
    let (floors, rooms) = shown_rooms(plan, layout);
    affichage::arrange(affichage::ArrangeInput {
        floors: &floors,
        rooms: &rooms,
        loose: layout.groups.iter().any(|g| g.key.is_none()),
        bridges: !layout.bridges.is_empty(),
        grouper: a.grouper,
        tri: a.tri,
        saved: a.ordre.as_deref(),
    })
}

/// Ce que la Liste demande à l'application.
#[derive(Debug, Default, PartialEq)]
pub struct ListOutcome {
    pub tiles: Outcome,
    /// La température d'une pièce a été cliquée : ouvrir Températures.
    pub temperatures: bool,
}

/// Dessine la Liste : les sections (titre d'étage en groupé) et leurs cartes en grille.
pub fn show_list(
    ui: &mut Ui,
    devices: &BTreeMap<u64, Device>,
    layout: &Layout,
    arranged: &Arranged,
    expect: &HashMap<u64, Expect>,
    selected: Option<u64>,
) -> ListOutcome {
    let mut out = ListOutcome::default();
    let secondary = theme::palette(ui).text_secondary;
    if devices.is_empty() {
        ui.add_space(theme::tokens().space.xl);
        ui.vertical_centered(|ui| {
            ui.label(RichText::new("Aucun appareil appairé pour l'instant.").color(secondary));
            ui.label(
                RichText::new("Le bouton « + Ajouter » en haut à droite ouvre l'appairage.")
                    .color(secondary),
            );
        });
        return out;
    }
    let now = Instant::now();
    let by_key: HashMap<String, &devices::Group> = layout
        .groups
        .iter()
        .map(|g| {
            (
                g.key
                    .map_or_else(|| LOOSE.to_string(), |(f, r)| affichage::room_key(f, r)),
                g,
            )
        })
        .collect();
    // Non groupé, à partir de deux étages : la petite note d'étage à côté du nom.
    let notes = !arranged.grouped;
    let card_of = |key: &str| -> Option<Card> {
        if key == BRIDGES {
            return Some(bridges_card(&layout.bridges, devices));
        }
        let g = by_key.get(key)?;
        let mut card = room_card(
            &g.title,
            &g.ids,
            devices,
            g.key.and_then(|k| layout.averages.get(&k)).copied(),
            g.key.is_none(),
            expect,
            now,
        );
        if notes {
            card.floor = g.note.clone();
        }
        Some(card)
    };
    egui::ScrollArea::vertical()
        .auto_shrink(false)
        .show(ui, |ui| {
            let width = ui.available_width();
            let columns = columns_for(width);
            let card_w = (width - GAP * (columns as f32 - 1.0)) / columns as f32;
            for section in &arranged.sections {
                if let Some(title) = &section.title {
                    let (rect, _) =
                        ui.allocate_exact_size(Vec2::new(width, FLOOR_TITLE_H), Sense::hover());
                    ui.painter().text(
                        rect.left_center() + Vec2::new(4.0, 2.0),
                        Align2::LEFT_CENTER,
                        title,
                        FontId::proportional(theme::tokens().font.size.body),
                        secondary,
                    );
                }
                let cards: Vec<Card> = section.keys.iter().filter_map(|k| card_of(k)).collect();
                for line in cards.chunks(columns) {
                    let h = line
                        .iter()
                        .map(|c| card_height(c.rows.len()))
                        .fold(0.0, f32::max);
                    let (area, _) = ui.allocate_exact_size(Vec2::new(width, h), Sense::hover());
                    for (i, card) in line.iter().enumerate() {
                        let rect = Rect::from_min_size(
                            area.min + Vec2::new(i as f32 * (card_w + GAP), 0.0),
                            Vec2::new(card_w, card_height(card.rows.len())),
                        );
                        if ui.is_rect_visible(rect) {
                            paint_card(ui, card, rect, selected, &mut out);
                        }
                    }
                    ui.add_space(GAP - ui.spacing().item_spacing.y);
                }
            }
            ui.add_space(theme::tokens().space.lg);
        });
    out
}

/// Un texte sur une ligne, coupé par « … » au-delà de `max_width`.
fn elided(
    painter: &egui::Painter,
    text: &str,
    size: f32,
    color: Color32,
    max_width: f32,
) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::single_section(
        text.to_owned(),
        egui::TextFormat::simple(FontId::proportional(size), color),
    );
    job.wrap.max_width = max_width.max(8.0);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    job.wrap.overflow_character = Some('…');
    painter.layout_job(job)
}

fn paint_card(ui: &mut Ui, card: &Card, rect: Rect, selected: Option<u64>, out: &mut ListOutcome) {
    let t = theme::tokens();
    let p = *theme::palette(ui);
    let r = t.radius.group;
    let painter = ui.painter().clone();
    painter.rect_filled(rect, r, p.surface);
    // La bande d'en-tête : un peu de lueur quand une lumière de la pièce est allumée.
    let head = Rect::from_min_size(rect.min, Vec2::new(rect.width(), HEAD_H));
    let top = CornerRadius {
        nw: r,
        ne: r,
        sw: 0,
        se: 0,
    };
    if card.lit {
        painter.rect_filled(head, top, p.lueur.gamma_multiply(t.tile.on_tint_alpha));
    }
    // La température moyenne, collée au bord droit, sur toute la bande.
    let mut right = head.right();
    if let Some(celsius) = card.temp {
        let text = format!("{celsius:.1} °C").replace('.', ",");
        let galley = painter.layout_no_wrap(
            text.clone(),
            FontId::proportional(t.font.size.title),
            p.text,
        );
        let block = Rect::from_min_max(
            egui::pos2(head.right() - galley.size().x - 2.0 * PAD, head.top()),
            head.right_bottom(),
        );
        let corner = CornerRadius {
            nw: 0,
            ne: r,
            sw: 0,
            se: if card.rows.is_empty() { r } else { 0 },
        };
        let resp = ui
            .interact(
                block,
                ui.make_persistent_id(("room-temp", &card.title)),
                Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text("Voir les températures");
        resp.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Link,
                true,
                format!("{}, {text} : voir les températures", card.title),
            )
        });
        painter.rect_filled(block, corner, theme::temperature_fill(&p, Some(celsius)));
        painter.galley(block.center() - galley.size() / 2.0, galley.clone(), p.text);
        if resp.clicked() {
            out.temperatures = true;
        }
        right = block.left();
    }
    // Les lectures des capteurs, de droite à gauche.
    let mut x = right - PAD;
    let name_min = 80.0;
    for pill in card.pills.iter().rev() {
        let color = if pill.warn { p.warn } else { p.text };
        let galley = painter.layout_no_wrap(
            pill.text.clone(),
            FontId::proportional(t.font.size.body),
            color,
        );
        let w = galley.size().x;
        if x - w < head.left() + PAD + name_min {
            break;
        }
        let pill_rect =
            Rect::from_min_max(egui::pos2(x - w, head.top()), egui::pos2(x, head.bottom()));
        let resp = ui
            .interact(
                pill_rect,
                ui.make_persistent_id(("pill", pill.id)),
                Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, &pill.text));
        painter.galley(
            egui::pos2(x - w, head.center().y - galley.size().y / 2.0),
            galley,
            color,
        );
        if resp.clicked() || resp.secondary_clicked() {
            out.tiles.detail = Some(pill.id);
        }
        x -= w + PAD;
    }
    // Le nom, puis l'étage en petit (il cède la place le premier).
    let name_max = (x - head.left() - PAD).max(name_min);
    let name = elided(&painter, &card.title, t.font.size.body, p.text, name_max);
    let name_w = name.size().x;
    painter.galley(
        egui::pos2(head.left() + PAD, head.center().y - name.size().y / 2.0),
        name,
        p.text,
    );
    if let Some(floor) = &card.floor {
        let left = head.left() + PAD + name_w + 8.0;
        if x - left > 24.0 {
            let g = elided(
                &painter,
                floor,
                t.font.size.caption + 1.0,
                p.text_secondary,
                x - left,
            );
            painter.galley(
                egui::pos2(left, head.center().y - g.size().y / 2.0 + 1.0),
                g,
                p.text_secondary,
            );
        }
    }
    // Les rangées.
    let mut y = head.bottom();
    let count = card.rows.len();
    for (i, row) in card.rows.iter().enumerate() {
        painter.line_segment(
            [
                egui::pos2(rect.left(), y + 0.5),
                egui::pos2(rect.right(), y + 0.5),
            ],
            Stroke::new(LINE, p.line),
        );
        y += LINE;
        let row_rect =
            Rect::from_min_size(egui::pos2(rect.left(), y), Vec2::new(rect.width(), ROW_H));
        let last = i + 1 == count;
        paint_row(ui, row, row_rect, last, selected == Some(row.id), out);
        y += ROW_H;
    }
    // Le contour, par-dessus : orange quand un appareil ne répond plus.
    let border = if card.alert {
        Stroke::new(1.5, p.warn)
    } else {
        Stroke::new(1.0, p.line)
    };
    painter.rect_stroke(rect, r, border, StrokeKind::Inside);
}

fn paint_row(
    ui: &mut Ui,
    row: &Row,
    rect: Rect,
    last: bool,
    selected: bool,
    out: &mut ListOutcome,
) {
    let t = theme::tokens();
    let p = *theme::palette(ui);
    let base = ui.make_persistent_id(("row", row.id));
    // La commande à droite : 44 × 44, à part du reste de la rangée.
    let control_rect = match row.control {
        Control::None => None,
        _ => Some(Rect::from_min_max(
            egui::pos2(rect.right() - PAD - 44.0, rect.top()),
            egui::pos2(rect.right() - PAD + 6.0, rect.bottom()),
        )),
    };
    let open_rect = match control_rect {
        Some(c) => Rect::from_min_max(rect.min, egui::pos2(c.left(), rect.bottom())),
        None => rect,
    };
    let response = ui
        .interact(open_rect, base, Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::Link,
            true,
            format!("{}, {} : ouvrir la fiche", row.name, row.value),
        )
    });
    let painter = ui.painter().clone();
    let r = t.radius.group;
    let bottom = CornerRadius {
        nw: 0,
        ne: 0,
        sw: if last { r } else { 0 },
        se: if last { r } else { 0 },
    };
    if selected {
        painter.rect_filled(rect, bottom, p.accent_soft);
    } else if response.hovered() {
        painter.rect_filled(rect, bottom, t.hover(&p));
    }
    if response.has_focus() {
        painter.rect_stroke(
            rect.shrink(1.0),
            bottom,
            Stroke::new(2.0, p.accent_text),
            StrokeKind::Inside,
        );
    }
    let icon_size = 20.0;
    let icon_center = egui::pos2(rect.left() + PAD + icon_size / 2.0, rect.center().y);
    tile_icons::paint(&painter, icon_center, icon_size, row.icon, &p, 1.0);
    let text_left = rect.left() + PAD + icon_size + 10.0;
    let text_right = control_rect.map_or(rect.right() - PAD, |c| c.left() - 8.0);
    // La valeur à droite, puis le nom dans la place qui reste.
    let value_color = match row.tone {
        Tone::Normal => p.text_secondary,
        Tone::Lueur => p.lueur_text,
        Tone::Warn => p.warn,
    };
    let value_w_max = ((text_right - text_left) * 0.55).max(40.0);
    let value = elided(
        &painter,
        &row.value,
        t.font.size.body,
        value_color,
        value_w_max,
    );
    let value_w = value.size().x;
    painter.galley(
        egui::pos2(text_right - value_w, rect.center().y - value.size().y / 2.0),
        value,
        value_color,
    );
    let name = elided(
        &painter,
        &row.name,
        t.font.size.body,
        p.text,
        text_right - value_w - 12.0 - text_left,
    );
    painter.galley(
        egui::pos2(text_left, rect.center().y - name.size().y / 2.0),
        name,
        p.text,
    );
    if response.clicked() || response.secondary_clicked() {
        out.tiles.detail = Some(row.id);
    }
    let Some(c) = control_rect else { return };
    let control = ui
        .interact(c, base.with("control"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    match row.control {
        Control::Switch { on } => {
            control.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, &row.name)
            });
            paint_switch(
                &painter,
                c.center(),
                on,
                control.hovered(),
                control.has_focus(),
                &p,
            );
            if control.clicked() && !row.busy {
                out.tiles.toggle = Some(row.id);
            }
        }
        Control::Cover(command) => {
            let label = match command {
                CoverCommand::Open => "Ouvrir",
                CoverCommand::Close => "Fermer",
                _ => "Arrêter",
            };
            control.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{label} {}", row.name))
            });
            let face = Rect::from_center_size(c.center(), Vec2::splat(30.0));
            let fill = if control.hovered() {
                t.hover(&p)
            } else {
                p.surface_alt
            };
            painter.rect_filled(face, t.radius.md, fill);
            if control.has_focus() {
                painter.rect_stroke(
                    face.expand(1.0),
                    t.radius.md,
                    Stroke::new(2.0, p.accent_text),
                    StrokeKind::Outside,
                );
            }
            paint_cover_glyph(&painter, face.center(), command, p.text);
            if control.clicked() && !row.busy {
                out.tiles.cover = Some((row.id, command));
            }
        }
        Control::None => {}
    }
}

/// L'interrupteur d'une lumière : piste lueur allumée, `text_secondary` éteinte (3:1 sur surface).
fn paint_switch(
    painter: &egui::Painter,
    center: egui::Pos2,
    on: bool,
    hovered: bool,
    focused: bool,
    p: &theme::Palette,
) {
    let size = Vec2::new(36.0, 20.0);
    let rect = Rect::from_center_size(center, size);
    let h = size.y;
    painter.rect_filled(rect, h / 2.0, if on { p.lueur } else { p.text_secondary });
    if focused {
        painter.rect_stroke(
            rect.expand(2.0),
            h / 2.0 + 2.0,
            Stroke::new(2.0, p.accent_text),
            StrokeKind::Outside,
        );
    } else if hovered {
        painter.rect_stroke(
            rect.expand(1.0),
            h / 2.0 + 1.0,
            Stroke::new(1.0, p.text_secondary),
            StrokeKind::Outside,
        );
    }
    let x = if on {
        rect.right() - h / 2.0
    } else {
        rect.left() + h / 2.0
    };
    painter.circle_filled(egui::pos2(x, rect.center().y), h / 2.0 - 2.0, p.surface);
}

/// Flèche vers le haut (ouvrir), vers le bas (fermer) ou carré (arrêter), dessinée.
fn paint_cover_glyph(
    painter: &egui::Painter,
    c: egui::Pos2,
    command: CoverCommand,
    color: Color32,
) {
    let stroke = Stroke::new(1.8, color);
    match command {
        CoverCommand::Open | CoverCommand::Close => {
            let s = if matches!(command, CoverCommand::Open) {
                -1.0
            } else {
                1.0
            };
            painter.line_segment(
                [c + Vec2::new(0.0, -6.0 * s), c + Vec2::new(0.0, 6.0 * s)],
                stroke,
            );
            painter.line_segment(
                [c + Vec2::new(-5.0, 1.0 * s), c + Vec2::new(0.0, 6.0 * s)],
                stroke,
            );
            painter.line_segment(
                [c + Vec2::new(5.0, 1.0 * s), c + Vec2::new(0.0, 6.0 * s)],
                stroke,
            );
        }
        _ => {
            painter.rect_filled(Rect::from_center_size(c, Vec2::splat(9.0)), 1.5, color);
        }
    }
}

/// Le segment « Liste · Plan » (ou les étages du plan) : un rail arrondi (`group`), le choix en
/// surface. Rend le rang cliqué, s'il change.
pub fn segment(ui: &mut Ui, id: &str, labels: &[&str], selected: usize) -> Option<usize> {
    let t = theme::tokens();
    let p = *theme::palette(ui);
    let font = FontId::proportional(t.font.size.body);
    let galleys: Vec<_> = labels
        .iter()
        .map(|l| {
            ui.painter()
                .layout_no_wrap((*l).to_owned(), font.clone(), p.text)
        })
        .collect();
    let pad = 14.0;
    let h = 28.0;
    let widths: Vec<f32> = galleys.iter().map(|g| g.size().x + 2.0 * pad).collect();
    let total = widths.iter().sum::<f32>() + 4.0;
    let (rail, _) = ui.allocate_exact_size(Vec2::new(total, h + 4.0), Sense::hover());
    let painter = ui.painter().clone();
    painter.rect_filled(rail, t.radius.group, p.surface_alt);
    let mut x = rail.left() + 2.0;
    let mut picked = None;
    for (i, (galley, w)) in galleys.into_iter().zip(widths).enumerate() {
        let rect = Rect::from_min_size(egui::pos2(x, rail.top() + 2.0), Vec2::new(w, h));
        let resp = ui
            .interact(rect, ui.make_persistent_id((id, i)), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let on = i == selected;
        resp.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, labels[i])
        });
        if on {
            painter.rect_filled(rect, t.radius.group - 2, p.surface);
            painter.rect_stroke(
                rect,
                t.radius.group - 2,
                Stroke::new(1.0, p.line),
                StrokeKind::Inside,
            );
        } else if resp.hovered() {
            painter.rect_filled(rect, t.radius.group - 2, t.hover(&p));
        }
        if resp.has_focus() {
            painter.rect_stroke(
                rect.expand(1.0),
                t.radius.group - 1,
                Stroke::new(2.0, p.accent_text),
                StrokeKind::Outside,
            );
        }
        let color = if on { p.text } else { p.text_secondary };
        painter.galley(rect.center() - galley.size() / 2.0, galley, color);
        if resp.clicked() && !on {
            picked = Some(i);
        }
        x += w;
    }
    picked
}

/// Ce que le menu « Affichage » change.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AffichageChange {
    Grouper(bool),
    Tri(Tri),
    /// « Modifier mon ordre… ».
    EditOrder,
}

/// Le menu « Affichage » (`menu_button`) : grouper par étage, trier les pièces, « Modifier mon
/// ordre… » (au moins deux pièces), et ce que deviennent ces réglages.
pub fn affichage_menu(ui: &mut Ui, a: &Affichage, can_reorder: bool) -> Option<AffichageChange> {
    let mut change = None;
    ui.menu_button("Affichage", |ui| {
        let p = *theme::palette(ui);
        ui.set_min_width(260.0);
        let mut grouper = a.grouper;
        if ui.checkbox(&mut grouper, "Grouper par étage").changed() {
            change = Some(AffichageChange::Grouper(grouper));
        }
        ui.label(
            RichText::new("Un titre par étage ; l'ordre choisi s'applique dans chaque étage.")
                .size(theme::tokens().font.size.caption + 1.0)
                .color(p.text_secondary),
        );
        ui.separator();
        ui.label(
            RichText::new("Trier les pièces")
                .strong()
                .color(p.text_secondary),
        );
        for tri in Tri::ALL {
            let label = format!("{} {}", if a.tri == tri { "✓" } else { "   " }, tri.label());
            if ui.selectable_label(a.tri == tri, label).clicked() && a.tri != tri {
                change = Some(AffichageChange::Tri(tri));
            }
        }
        ui.separator();
        if ui
            .add_enabled(
                can_reorder,
                egui::Button::new("Modifier mon ordre…").frame(false),
            )
            .clicked()
        {
            change = Some(AffichageChange::EditOrder);
            ui.close();
        }
        ui.separator();
        ui.label(
            RichText::new("Ces réglages restent sur cet appareil.")
                .size(theme::tokens().font.size.caption + 1.0)
                .color(p.text_secondary),
        );
    });
    change
}

// ---------------------------------------------------------------------------
// Mode « Modifier mon ordre… » : glisser les pièces par leur poignée.
// ---------------------------------------------------------------------------

/// Un glissement en cours : la pièce saisie, sa liste (l'étage en groupé), d'où elle part et où
/// elle irait.
#[derive(Debug, Clone, PartialEq)]
struct Drag {
    key: String,
    list: usize,
    from: usize,
    to: usize,
    start_y: f32,
}

/// L'état du mode Modifier mon ordre.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RoomEdit {
    drag: Option<Drag>,
    /// La dernière annonce (« Cuisine, position 2 sur 3, Rez-de-chaussée »).
    pub announce: Option<String>,
}

/// Ce que le mode Modifier demande à l'application.
#[derive(Debug, Clone, PartialEq)]
pub enum EditAction {
    None,
    /// Un nouvel ordre complet (à enregistrer).
    Order(Vec<String>),
    /// « Rétablir l'ordre du plan ».
    Reset,
    /// « Terminé ».
    Done,
}

const RANK_H: f32 = 44.0;

/// Les listes du mode Modifier : une par étage en groupé (avec le nom de l'étage), sinon une seule.
fn edit_lists<'a>(
    order: &'a [String],
    floors: &'a [FloorRef],
    rooms: &'a [RoomRef],
    grouped: bool,
) -> Vec<(Option<&'a FloorRef>, Vec<String>)> {
    if !grouped {
        return vec![(None, order.to_vec())];
    }
    floors
        .iter()
        .map(|f| {
            let keys: Vec<String> = order
                .iter()
                .filter(|k| rooms.iter().any(|r| &r.key == *k && r.floor == f.id))
                .cloned()
                .collect();
            (Some(f), keys)
        })
        .filter(|(_, keys)| !keys.is_empty())
        .collect()
}

/// Le nouvel ordre quand la pièce de rang `from` va au rang `to` de sa liste.
fn moved_order(
    order: &[String],
    rooms: &[RoomRef],
    floor: Option<&FloorRef>,
    from: usize,
    to: usize,
) -> Vec<String> {
    match floor {
        Some(f) => affichage::move_in_floor(order, rooms, &f.id, from, to),
        None => affichage::move_item(order, from, to),
    }
}

/// Le mode Modifier mon ordre : une rangée par pièce (nom, poignée « ≡ »), glissée à la souris ;
/// les flèches ↑ et ↓ déplacent aussi d'un rang. En groupé, une liste par étage : une pièce ne
/// change pas d'étage. « Sans pièce » reste à la fin.
pub fn show_edit(
    ui: &mut Ui,
    edit: &mut RoomEdit,
    plan: &HomePlan,
    layout: &Layout,
    a: &Affichage,
) -> EditAction {
    let (floors, rooms) = shown_rooms(plan, layout);
    let order = affichage::merge_order(&rooms, a.ordre.as_deref());
    let title_of = |key: &str| {
        rooms
            .iter()
            .find(|r| r.key == key)
            .map_or_else(String::new, |r| r.title.clone())
    };
    let lists = edit_lists(&order, &floors, &rooms, a.grouper);
    let p = *theme::palette(ui);
    let t = theme::tokens();
    let mut action = EditAction::None;
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Modifier mon ordre")
                .size(t.font.size.heading)
                .strong(),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if theme::primary_button(ui, "Terminé").clicked() {
                action = EditAction::Done;
            }
        });
    });
    ui.label(
        RichText::new(if a.grouper {
            "Glissez une pièce par sa poignée. En mode groupé, elle se déplace dans son étage."
        } else {
            "Glissez une pièce par sa poignée."
        })
        .color(p.text_secondary),
    );
    ui.add_space(t.space.sm);
    egui::ScrollArea::vertical()
        .auto_shrink(false)
        .show(ui, |ui| {
            let width = ui.available_width().min(560.0);
            for (n, (floor, keys)) in lists.iter().enumerate() {
                if let Some(f) = floor {
                    ui.label(
                        RichText::new(affichage::floor_title(&f.name, keys.len()))
                            .strong()
                            .color(p.text_secondary),
                    );
                }
                let h = keys.len() as f32 * RANK_H;
                let (area, _) = ui.allocate_exact_size(Vec2::new(width, h), Sense::hover());
                let painter = ui.painter().clone();
                painter.rect_filled(area, t.radius.group, p.surface);
                let drag = edit.drag.clone().filter(|d| d.list == n);
                for (i, key) in keys.iter().enumerate() {
                    // Pendant un glissement : la pièce saisie suit le pointeur, les autres
                    // s'écartent.
                    let mut dy = 0.0;
                    if let Some(d) = &drag {
                        if d.from == i {
                            let pointer = ui.ctx().pointer_latest_pos().map_or(d.start_y, |p| p.y);
                            let max = (keys.len() - 1 - d.from) as f32 * RANK_H;
                            dy = (pointer - d.start_y).clamp(-(d.from as f32) * RANK_H, max);
                        } else if d.from < d.to && i > d.from && i <= d.to {
                            dy = -RANK_H;
                        } else if d.from > d.to && i >= d.to && i < d.from {
                            dy = RANK_H;
                        }
                    }
                    let row = Rect::from_min_size(
                        area.min + Vec2::new(0.0, i as f32 * RANK_H + dy),
                        Vec2::new(width, RANK_H),
                    );
                    let grabbed = drag.as_ref().is_some_and(|d| d.from == i);
                    if grabbed {
                        painter.rect_filled(row, t.radius.group, p.accent_soft);
                    }
                    if i > 0 && !grabbed {
                        painter.line_segment(
                            [row.left_top(), row.right_top()],
                            Stroke::new(LINE, p.line),
                        );
                    }
                    let name = title_of(key);
                    painter.text(
                        row.left_center() + Vec2::new(16.0, 0.0),
                        Align2::LEFT_CENTER,
                        &name,
                        FontId::proportional(t.font.size.body),
                        p.text,
                    );
                    let grip = Rect::from_min_max(
                        egui::pos2(row.right() - 56.0, row.top()),
                        row.right_bottom(),
                    );
                    let resp = ui
                        .interact(
                            grip,
                            ui.make_persistent_id(("grip", key.as_str())),
                            Sense::click_and_drag(),
                        )
                        .on_hover_cursor(egui::CursorIcon::Grab);
                    let label = format!(
                        "Déplacer {}",
                        affichage::moved_text(&name, i, keys.len(), floor.map(|f| f.name.as_str()))
                    );
                    resp.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::Button, true, &label)
                    });
                    let ink = if resp.hovered() || grabbed {
                        p.text
                    } else {
                        p.text_secondary
                    };
                    for k in [-5.0, 0.0, 5.0] {
                        let y = grip.center().y + k;
                        painter.line_segment(
                            [
                                egui::pos2(grip.center().x - 8.0, y),
                                egui::pos2(grip.center().x + 8.0, y),
                            ],
                            Stroke::new(1.6, ink),
                        );
                    }
                    if resp.has_focus() {
                        painter.rect_stroke(
                            grip.shrink(4.0),
                            t.radius.md,
                            Stroke::new(2.0, p.accent_text),
                            StrokeKind::Inside,
                        );
                        // Au clavier : ↑ et ↓ déplacent d'un rang.
                        let (up, down) = ui.input_mut(|inp| {
                            (
                                inp.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp),
                                inp.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown),
                            )
                        });
                        let to = if up && i > 0 {
                            Some(i - 1)
                        } else if down && i + 1 < keys.len() {
                            Some(i + 1)
                        } else {
                            None
                        };
                        if let Some(to) = to {
                            action = EditAction::Order(moved_order(&order, &rooms, *floor, i, to));
                            edit.announce = Some(affichage::moved_text(
                                &name,
                                to,
                                keys.len(),
                                floor.map(|f| f.name.as_str()),
                            ));
                        }
                    }
                    if resp.drag_started() {
                        edit.drag = Some(Drag {
                            key: key.clone(),
                            list: n,
                            from: i,
                            to: i,
                            start_y: resp.interact_pointer_pos().map_or(row.center().y, |p| p.y),
                        });
                    }
                }
                // Où irait la pièce saisie, et la fin du glissement.
                if let Some(d) = edit.drag.as_mut().filter(|d| d.list == n) {
                    let pointer = ui.ctx().pointer_latest_pos().map_or(d.start_y, |p| p.y);
                    let rank = d.from as f32 + (pointer - d.start_y) / RANK_H;
                    d.to = (rank.round().max(0.0) as usize).min(keys.len() - 1);
                    if !ui.input(|i| i.pointer.any_down()) {
                        let d = edit.drag.take().expect("glissement");
                        if d.to != d.from {
                            action = EditAction::Order(moved_order(
                                &order, &rooms, *floor, d.from, d.to,
                            ));
                            edit.announce = Some(affichage::moved_text(
                                &title_of(&d.key),
                                d.to,
                                keys.len(),
                                floor.map(|f| f.name.as_str()),
                            ));
                        }
                    } else {
                        ui.ctx().request_repaint();
                    }
                }
                painter.rect_stroke(
                    area,
                    t.radius.group,
                    Stroke::new(1.0, p.line),
                    StrokeKind::Inside,
                );
                ui.add_space(t.space.sm);
            }
            // « Sans pièce » ne se déplace pas : il reste à la fin.
            if layout.groups.iter().any(|g| g.key.is_none()) {
                if a.grouper {
                    ui.label(
                        RichText::new(affichage::OTHERS_TITLE)
                            .strong()
                            .color(p.text_secondary),
                    );
                }
                ui.label(RichText::new("Sans pièce · reste à la fin").color(p.text_secondary));
                ui.add_space(t.space.sm);
            }
            if affichage::order_to_save(&order, &rooms).is_some()
                && ui
                    .add(
                        egui::Button::new(
                            RichText::new("Rétablir l'ordre du plan").color(p.accent_text),
                        )
                        .frame(false),
                    )
                    .clicked()
            {
                action = EditAction::Reset;
                edit.announce = Some("Ordre du plan rétabli.".into());
            }
            if let Some(text) = &edit.announce {
                ui.label(RichText::new(text).color(p.text_secondary));
            }
        });
    action
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::events::Capabilities;
    use protocol::wire::{DeviceView, LatestReading, Metric, WireNode};

    fn device(id: u64, name: &str, caps: Capabilities, latest: Vec<(Metric, f64)>) -> Device {
        Device::from_view(DeviceView {
            device: WireNode {
                node_id: id,
                name: name.into(),
                device_name: name.into(),
                custom_name: None,
                icon: None,
                vendor: None,
                product: None,
                device_types: vec![],
                caps,
                bridge: None,
            },
            status: WireStatus::Online,
            last_seen: Some(10.0),
            mode: None,
            latest: latest
                .into_iter()
                .map(|(metric, value)| LatestReading {
                    metric,
                    value,
                    at: 10.0,
                })
                .collect(),
            open_since: None,
            cover_motion: None,
        })
    }

    #[test]
    fn three_columns_at_most_each_at_least_300_px() {
        assert_eq!(columns_for(10.0), 1);
        assert_eq!(columns_for(600.0), 1);
        assert_eq!(columns_for(612.0), 2);
        assert_eq!(columns_for(924.0), 3);
        assert_eq!(columns_for(1232.0), 3);
        assert_eq!(columns_for(4000.0), 3);
        assert_eq!(card_height(0), HEAD_H);
        assert_eq!(card_height(2), HEAD_H + 2.0 * (ROW_H + 1.0));
    }

    #[test]
    fn a_room_card_puts_sensors_in_its_band_and_devices_in_rows() {
        let light = Capabilities {
            on_off: true,
            ..Default::default()
        };
        let thermo = Capabilities {
            temperature: true,
            humidity: true,
            ..Default::default()
        };
        let door = Capabilities {
            contact: true,
            ..Default::default()
        };
        let cover = Capabilities {
            cover: true,
            cover_position: true,
            ..Default::default()
        };
        let mut devices = BTreeMap::new();
        let mut lamp = device(1, "Plafonnier", light, vec![(Metric::OnOff, 1.0)]);
        lamp.info.icon = Some(protocol::home::Symbol::Light);
        devices.insert(1, lamp);
        devices.insert(
            2,
            device(
                2,
                "Thermomètre",
                thermo,
                vec![(Metric::Temperature, 21.8), (Metric::Humidity, 46.0)],
            ),
        );
        devices.insert(3, device(3, "Porte", door, vec![(Metric::Open, 1.0)]));
        devices.insert(
            4,
            device(4, "Volet", cover, vec![(Metric::Position, 100.0)]),
        );
        let card = room_card(
            "Salon",
            &[4, 3, 2, 1],
            &devices,
            Some(21.8),
            false,
            &HashMap::new(),
            Instant::now(),
        );
        // Les capteurs dans la bande ; les rangées : la lumière d'abord, puis le volet.
        let rows: Vec<(&str, Kind)> = card
            .rows
            .iter()
            .map(|r| (r.name.as_str(), r.kind))
            .collect();
        assert_eq!(
            rows,
            vec![("Plafonnier", Kind::Light), ("Volet", Kind::Cover)]
        );
        assert!(matches!(card.rows[0].control, Control::Switch { on: true }));
        assert_eq!(card.rows[0].tone, Tone::Lueur);
        assert!(matches!(
            card.rows[1].control,
            Control::Cover(CoverCommand::Close)
        ));
        assert!(card.lit);
        let pills: Vec<&str> = card.pills.iter().map(|p| p.text.as_str()).collect();
        assert_eq!(pills.len(), 2, "{pills:?}");
        assert!(pills.contains(&"46 %"), "{pills:?}");
        assert_eq!(card.temp, Some(21.8));
        // Sans pièce : les capteurs sont des rangées, sans bande de lectures.
        let loose = room_card(
            "Sans pièce",
            &[2, 3],
            &devices,
            None,
            true,
            &HashMap::new(),
            Instant::now(),
        );
        assert!(loose.pills.is_empty());
        assert_eq!(loose.rows.len(), 2);
    }

    #[test]
    fn a_plug_row_has_no_switch_and_opens_its_fiche() {
        let plug = Capabilities {
            on_off: true,
            power: true,
            ..Default::default()
        };
        let mut d = device(
            5,
            "Frigo",
            plug,
            vec![(Metric::OnOff, 1.0), (Metric::Power, 86.0)],
        );
        d.info.icon = Some(protocol::home::Symbol::Plug);
        let mut devices = BTreeMap::new();
        devices.insert(5, d);
        let card = room_card(
            "Cuisine",
            &[5],
            &devices,
            None,
            false,
            &HashMap::new(),
            Instant::now(),
        );
        assert_eq!(card.rows[0].kind, Kind::Plug);
        assert_eq!(card.rows[0].control, Control::None);
        assert_eq!(card.rows[0].value, "86 W");
    }

    #[test]
    fn edit_lists_follow_the_floors_when_grouped() {
        let floors = vec![
            FloorRef {
                id: "1".into(),
                name: "Rez-de-chaussée".into(),
            },
            FloorRef {
                id: "2".into(),
                name: "Étage".into(),
            },
        ];
        let rooms = vec![
            RoomRef {
                key: "1/1".into(),
                title: "Salon".into(),
                floor: "1".into(),
            },
            RoomRef {
                key: "2/2".into(),
                title: "Chambre".into(),
                floor: "2".into(),
            },
            RoomRef {
                key: "1/3".into(),
                title: "Cuisine".into(),
                floor: "1".into(),
            },
        ];
        let order: Vec<String> = vec!["2/2".into(), "1/1".into(), "1/3".into()];
        let lists = edit_lists(&order, &floors, &rooms, true);
        assert_eq!(lists.len(), 2);
        assert_eq!(lists[0].1, vec!["1/1", "1/3"]);
        // Dans le rez-de-chaussée, Cuisine passe en premier : Chambre garde sa place.
        let moved = moved_order(&order, &rooms, lists[0].0, 1, 0);
        assert_eq!(moved, vec!["2/2", "1/3", "1/1"]);
        let flat = edit_lists(&order, &floors, &rooms, false);
        assert_eq!(flat.len(), 1);
        assert_eq!(
            moved_order(&order, &rooms, None, 0, 2),
            vec!["1/1", "1/3", "2/2"]
        );
    }
}
