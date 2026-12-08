//! Maison : la façon de montrer la maison, choisie sur ce Mac (décisions d'Hamdi du 8/12).
//!
//! Le pendant de `crates/server/web/affichage.js` pour l'app de bureau : mêmes réglages (Liste ou
//! Plan, grouper par étage, tri des pièces, dernier étage du plan, Mon ordre) et **mêmes fonctions
//! pures** (`arrange`, `merge_order`, `sort_rooms`, `move_in_floor`, `order_to_save`, `moved_text`).
//! Le test `tests/affichage_parite.rs` lit la même fixture que les tests node
//! (`crates/server/web/fixtures/maison-groupes.json`) et vérifie les mêmes résultats.
//!
//! Les réglages sont écrits dans `affichage.json`, à côté du fichier de connexion
//! (`net::Store::save_affichage`) ; rien ne part au serveur.
//!
//! Entrées des fonctions pures, des données simples comme dans la fixture :
//! - `floors` : les étages `{ id, name }` dans l'ordre du plan ;
//! - `rooms` : les pièces montrées (celles qui ont un appareil) `{ key, title, floor }`, dans
//!   l'ordre du plan ; `key` vaut « étage/pièce » (`room_key`), `floor` l'identifiant de l'étage.

use std::cmp::Ordering;

use serde::{Deserialize, Serialize};

/// Liste ou Plan, le segment de Maison.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Vue {
    #[default]
    Liste,
    Plan,
}

/// Le tri des pièces (menu Affichage).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tri {
    /// Ordre du plan.
    #[default]
    Plan,
    /// Mon ordre (`ordre`, réglé par « Modifier mon ordre… »).
    Perso,
    /// Nom (A → Z).
    Nom,
}

impl Tri {
    pub const ALL: [Tri; 3] = [Tri::Plan, Tri::Perso, Tri::Nom];

    /// Le libellé du menu, le même que dans l'app web.
    pub fn label(self) -> &'static str {
        match self {
            Tri::Plan => "Ordre du plan",
            Tri::Perso => "Mon ordre",
            Tri::Nom => "Nom (A → Z)",
        }
    }
}

/// Les réglages de Maison sur ce Mac. Les noms des champs sont ceux de la clé `ostal.vue` de
/// l'app web (`dernierEtage`), plus `ordre` (la clé `ostal.rooms` du web).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct Affichage {
    pub vue: Vue,
    pub grouper: bool,
    pub tri: Tri,
    /// L'étage choisi dans le Plan (son identifiant) ; `None` : le premier étage non vide.
    #[serde(rename = "dernierEtage")]
    pub dernier_etage: Option<String>,
    /// Mon ordre : les clés des pièces ; `None` quand c'est l'ordre du plan.
    pub ordre: Option<Vec<String>>,
}

impl Affichage {
    /// Ramène un JSON lu (ou n'importe quoi) à des réglages valides : ce qui manque ou ne va pas
    /// prend sa valeur par défaut, champ par champ (comme `normalizeVue`).
    pub fn from_json(value: &serde_json::Value) -> Affichage {
        let Some(obj) = value.as_object() else {
            return Affichage::default();
        };
        let parse = |key: &str| obj.get(key).cloned().unwrap_or(serde_json::Value::Null);
        let ordre = obj.get("ordre").and_then(|v| v.as_array()).map(|a| {
            a.iter()
                .filter_map(|k| k.as_str().map(str::to_owned))
                .collect::<Vec<_>>()
        });
        Affichage {
            vue: serde_json::from_value(parse("vue")).unwrap_or_default(),
            grouper: obj
                .get("grouper")
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
            tri: serde_json::from_value(parse("tri")).unwrap_or_default(),
            dernier_etage: obj
                .get("dernierEtage")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .map(str::to_owned),
            ordre: ordre.filter(|o| !o.is_empty()),
        }
    }

    /// Lit un texte JSON ; illisible : les valeurs par défaut.
    pub fn parse(text: &str) -> Affichage {
        serde_json::from_str::<serde_json::Value>(text)
            .map(|v| Affichage::from_json(&v))
            .unwrap_or_default()
    }
}

/// Un étage, pour les fonctions pures.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct FloorRef {
    pub id: String,
    pub name: String,
}

/// Une pièce montrée, pour les fonctions pures.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct RoomRef {
    pub key: String,
    pub title: String,
    pub floor: String,
}

/// La clé d'une pièce, « étage/pièce » (comme `ostal.rooms` sur le web).
pub fn room_key(floor: u64, room: u64) -> String {
    format!("{floor}/{room}")
}

/// La clé de « Sans pièce » et celle des ponts dans les sections.
pub const LOOSE: &str = "loose";
pub const BRIDGES: &str = "bridges";
/// Le titre de la section qui reçoit Sans pièce et Ponts quand la liste est groupée.
pub const OTHERS_TITLE: &str = "Autres";

/// « Rez-de-chaussée · 3 pièces », « Étage · 1 pièce » : le titre d'un groupe d'étage.
pub fn floor_title(name: &str, count: usize) -> String {
    format!("{name} · {count} pièce{}", if count > 1 { "s" } else { "" })
}

/// « Mon ordre » : l'ordre enregistré appliqué aux pièces montrées. Une clé disparue ou un doublon
/// sont ignorés ; une pièce nouvelle va **à la fin de son étage** (juste après la dernière pièce de
/// son étage dans l'ordre, sinon à la fin), les nouvelles d'un même étage dans l'ordre du plan.
pub fn merge_order(rooms: &[RoomRef], saved: Option<&[String]>) -> Vec<String> {
    let plan_keys: Vec<String> = rooms.iter().map(|r| r.key.clone()).collect();
    let saved = match saved {
        Some(s) if !s.is_empty() => s,
        _ => return plan_keys,
    };
    let floor_of = |key: &str| {
        rooms
            .iter()
            .find(|r| r.key == key)
            .map(|r| r.floor.as_str())
    };
    let mut out: Vec<String> = Vec::new();
    for key in saved {
        if floor_of(key).is_some() && !out.contains(key) {
            out.push(key.clone());
        }
    }
    for key in plan_keys {
        if out.contains(&key) {
            continue;
        }
        let floor = floor_of(&key);
        match out.iter().rposition(|k| floor_of(k) == floor) {
            Some(last) => out.insert(last + 1, key),
            None => out.push(key),
        }
    }
    out
}

/// Une lettre sans accent ni majuscule (les lettres du français et quelques voisines).
fn fold(c: char) -> &'static str {
    match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'À' | 'Á' | 'Â' | 'Ã' | 'Ä' | 'Å' => "a",
        'æ' | 'Æ' => "ae",
        'ç' | 'Ç' => "c",
        'è' | 'é' | 'ê' | 'ë' | 'È' | 'É' | 'Ê' | 'Ë' => "e",
        'ì' | 'í' | 'î' | 'ï' | 'Ì' | 'Í' | 'Î' | 'Ï' => "i",
        'ñ' | 'Ñ' => "n",
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'Ò' | 'Ó' | 'Ô' | 'Õ' | 'Ö' | 'Ø' => "o",
        'œ' | 'Œ' => "oe",
        'ù' | 'ú' | 'û' | 'ü' | 'Ù' | 'Ú' | 'Û' | 'Ü' => "u",
        'ý' | 'ÿ' | 'Ý' | 'Ÿ' => "y",
        _ => "",
    }
}

/// Le nom réduit à sa forme de base : minuscules, sans accents (`localeCompare` avec
/// `sensitivity: "base"`).
fn base(name: &str) -> Vec<char> {
    let mut out = Vec::with_capacity(name.len());
    for c in name.chars() {
        let f = fold(c);
        if f.is_empty() {
            out.extend(c.to_lowercase());
        } else {
            out.extend(f.chars());
        }
    }
    out
}

/// Compare deux noms comme `localeCompare(…, "fr", { sensitivity: "base", numeric: true })` pour
/// des noms de pièces : sans tenir compte des accents ni des majuscules, les nombres par leur
/// valeur (« Chambre 2 » avant « Chambre 10 »). Pas d'ICU : l'ordre des signes de ponctuation peut
/// différer de celui du navigateur.
pub fn compare_names(a: &str, b: &str) -> Ordering {
    let (a, b) = (base(a), base(b));
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        if a[i].is_ascii_digit() && b[j].is_ascii_digit() {
            let (si, sj) = (i, j);
            while i < a.len() && a[i].is_ascii_digit() {
                i += 1;
            }
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
            let na: String = a[si..i].iter().collect::<String>();
            let nb: String = b[sj..j].iter().collect::<String>();
            let (na, nb) = (na.trim_start_matches('0'), nb.trim_start_matches('0'));
            let order = na.len().cmp(&nb.len()).then_with(|| na.cmp(nb));
            if order != Ordering::Equal {
                return order;
            }
            continue;
        }
        let order = a[i].cmp(&b[j]);
        if order != Ordering::Equal {
            return order;
        }
        i += 1;
        j += 1;
    }
    (a.len() - i).cmp(&(b.len() - j))
}

/// Les clés des pièces dans le tri choisi. « Nom » n'efface pas Mon ordre : `saved` n'est jamais
/// modifié.
pub fn sort_rooms(rooms: &[RoomRef], tri: Tri, saved: Option<&[String]>) -> Vec<String> {
    match tri {
        Tri::Plan => rooms.iter().map(|r| r.key.clone()).collect(),
        Tri::Perso => merge_order(rooms, saved),
        Tri::Nom => {
            let mut indexed: Vec<(usize, &RoomRef)> = rooms.iter().enumerate().collect();
            indexed.sort_by(|(ia, a), (ib, b)| compare_names(&a.title, &b.title).then(ia.cmp(ib)));
            indexed.into_iter().map(|(_, r)| r.key.clone()).collect()
        }
    }
}

/// Une section de la Liste : un titre (aucun quand la liste n'est pas groupée) et ses clés, dans
/// l'ordre ; `loose` et `bridges` désignent Sans pièce et les ponts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    /// L'identifiant de l'étage, `all` (non groupé) ou `autres`.
    pub id: String,
    pub title: Option<String>,
    pub keys: Vec<String>,
}

/// Ce que montre la Liste.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Arranged {
    pub grouped: bool,
    pub sections: Vec<Section>,
}

/// Ce qu'il faut pour ranger la Liste.
#[derive(Debug, Clone, Copy)]
pub struct ArrangeInput<'a> {
    pub floors: &'a [FloorRef],
    pub rooms: &'a [RoomRef],
    /// Il y a des appareils sans pièce.
    pub loose: bool,
    /// Il y a des ponts.
    pub bridges: bool,
    pub grouper: bool,
    pub tri: Tri,
    pub saved: Option<&'a [String]>,
}

/// Ce que montre la Liste. Non groupé : une section sans titre avec toutes les pièces triées,
/// puis Sans pièce et Ponts. Groupé : une section par étage qui a des pièces, titrée
/// « Rez-de-chaussée · 3 pièces », le tri s'appliquant dans chaque étage, puis « Autres » avec
/// Sans pièce et Ponts. Un plan à un seul étage groupé garde son titre d'étage.
pub fn arrange(input: ArrangeInput<'_>) -> Arranged {
    let sorted = sort_rooms(input.rooms, input.tri, input.saved);
    let mut tail = Vec::new();
    if input.loose {
        tail.push(LOOSE.to_string());
    }
    if input.bridges {
        tail.push(BRIDGES.to_string());
    }
    if !input.grouper {
        let mut keys = sorted;
        keys.extend(tail);
        return Arranged {
            grouped: false,
            sections: vec![Section {
                id: "all".into(),
                title: None,
                keys,
            }],
        };
    }
    let floor_of = |key: &str| {
        input
            .rooms
            .iter()
            .find(|r| r.key == key)
            .map(|r| r.floor.as_str())
    };
    let mut sections = Vec::new();
    for f in input.floors {
        let keys: Vec<String> = sorted
            .iter()
            .filter(|k| floor_of(k) == Some(f.id.as_str()))
            .cloned()
            .collect();
        if !keys.is_empty() {
            sections.push(Section {
                id: f.id.clone(),
                title: Some(floor_title(&f.name, keys.len())),
                keys,
            });
        }
    }
    // Une pièce dont l'étage n'est pas dans la liste (ne devrait pas arriver) : avec les autres.
    let placed: Vec<&String> = sections.iter().flat_map(|s| &s.keys).collect();
    let mut stray: Vec<String> = sorted
        .iter()
        .filter(|k| !placed.contains(k))
        .cloned()
        .collect();
    if !stray.is_empty() || !tail.is_empty() {
        stray.extend(tail);
        sections.push(Section {
            id: "autres".into(),
            title: Some(OTHERS_TITLE.into()),
            keys: stray,
        });
    }
    Arranged {
        grouped: true,
        sections,
    }
}

/// Glisser une pièce **dans son étage** (Mon ordre, mode groupé) : `from` et `to` sont des rangs
/// dans la liste de cet étage. Les pièces de l'étage se réordonnent dans les places qu'elles
/// occupent déjà ; celles des autres étages gardent leur place absolue. Rend un nouvel ordre.
pub fn move_in_floor(
    order: &[String],
    rooms: &[RoomRef],
    floor: &str,
    from: usize,
    to: usize,
) -> Vec<String> {
    let in_floor = |key: &str| rooms.iter().any(|r| r.key == key && r.floor == floor);
    let slots: Vec<usize> = order
        .iter()
        .enumerate()
        .filter(|(_, k)| in_floor(k))
        .map(|(i, _)| i)
        .collect();
    if from >= slots.len() {
        return order.to_vec();
    }
    let mut keys: Vec<String> = slots.iter().map(|&i| order[i].clone()).collect();
    let target = to.min(keys.len() - 1);
    let key = keys.remove(from);
    keys.insert(target, key);
    let mut out = order.to_vec();
    for (slot, key) in slots.into_iter().zip(keys) {
        out[slot] = key;
    }
    out
}

/// Déplacer une pièce dans la liste complète (non groupé) ; un rang hors de la liste : rien.
pub fn move_item(order: &[String], from: usize, to: usize) -> Vec<String> {
    let mut out = order.to_vec();
    if from >= out.len() {
        return out;
    }
    let target = to.min(out.len() - 1);
    let key = out.remove(from);
    out.insert(target, key);
    out
}

/// L'ordre à enregistrer : `None` (rien d'enregistré) quand il est celui du plan.
pub fn order_to_save(order: &[String], rooms: &[RoomRef]) -> Option<Vec<String>> {
    let same = order.len() == rooms.len() && order.iter().zip(rooms).all(|(k, r)| *k == r.key);
    (!same).then(|| order.to_vec())
}

/// L'annonce après un déplacement : « Cuisine, position 2 sur 3, Rez-de-chaussée » (groupé),
/// sans l'étage sinon.
pub fn moved_text(name: &str, index: usize, count: usize, floor: Option<&str>) -> String {
    match floor {
        Some(f) => format!("{name}, position {} sur {count}, {f}", index + 1),
        None => format!("{name}, position {} sur {count}", index + 1),
    }
}

/// L'étage que le Plan ouvre : celui retenu s'il existe encore, sinon le premier qui a une pièce
/// ou un objet, sinon le premier. `floors` : (identifiant, non vide).
pub fn plan_floor(floors: &[(String, bool)], remembered: Option<&str>) -> usize {
    remembered
        .and_then(|id| floors.iter().position(|(f, _)| f == id))
        .or_else(|| floors.iter().position(|(_, filled)| *filled))
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_ignore_case_and_accents_and_read_numbers() {
        assert_eq!(compare_names("Entrée", "entree"), Ordering::Equal);
        assert_eq!(compare_names("Écurie", "Duo"), Ordering::Greater);
        assert_eq!(compare_names("Chambre 2", "Chambre 10"), Ordering::Less);
        assert_eq!(compare_names("Salle de bain", "Salon"), Ordering::Less);
        assert_eq!(compare_names("Œuf", "Ode"), Ordering::Greater);
    }

    #[test]
    fn settings_fall_back_field_by_field() {
        assert_eq!(Affichage::parse("{pas du json"), Affichage::default());
        assert_eq!(Affichage::parse("[1, 2]"), Affichage::default());
        let a = Affichage::parse(
            r#"{"vue":"plan","grouper":true,"tri":"nom","dernierEtage":"2","ordre":["1/2",3,"1/1"]}"#,
        );
        assert_eq!(a.vue, Vue::Plan);
        assert!(a.grouper);
        assert_eq!(a.tri, Tri::Nom);
        assert_eq!(a.dernier_etage.as_deref(), Some("2"));
        assert_eq!(a.ordre, Some(vec!["1/2".into(), "1/1".into()]));
        let b = Affichage::parse(
            r#"{"vue":"tuiles","grouper":"oui","tri":"allumées","dernierEtage":3}"#,
        );
        assert_eq!(b, Affichage::default());
        // Aller-retour.
        let text = serde_json::to_string(&a).unwrap();
        assert_eq!(Affichage::parse(&text), a);
    }

    #[test]
    fn the_plan_opens_the_remembered_floor_or_the_first_filled_one() {
        let floors = [("1".to_string(), false), ("2".to_string(), true)];
        assert_eq!(plan_floor(&floors, None), 1);
        assert_eq!(plan_floor(&floors, Some("1")), 0);
        assert_eq!(plan_floor(&floors, Some("9")), 1);
        assert_eq!(plan_floor(&[("1".into(), false)], None), 0);
        assert_eq!(plan_floor(&[], None), 0);
    }

    #[test]
    fn moving_in_the_whole_list() {
        let order: Vec<String> = ["a", "b", "c"].iter().map(|s| s.to_string()).collect();
        assert_eq!(move_item(&order, 0, 9), vec!["b", "c", "a"]);
        assert_eq!(move_item(&order, 5, 0), order);
    }
}
