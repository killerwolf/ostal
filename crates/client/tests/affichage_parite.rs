//! Test de parité : le menu Affichage de l'app de bureau (`ostal_client::affichage`) rend la même
//! chose que celui de l'app web (`crates/server/web/affichage.js`). Les deux lisent la même fixture,
//! `crates/server/web/fixtures/maison-groupes.json` (essai node : `affichage.test.mjs`).

use ostal_client::affichage::{
    arrange, merge_order, move_in_floor, moved_text, order_to_save, ArrangeInput, FloorRef,
    RoomRef, Tri,
};
use serde_json::Value;

const FIXTURE: &str = include_str!("../../server/web/fixtures/maison-groupes.json");

fn fixture() -> Value {
    serde_json::from_str(FIXTURE).expect("fixture lisible")
}

fn floors(v: &Value) -> Vec<FloorRef> {
    serde_json::from_value(v.clone()).expect("étages")
}

fn rooms(v: &Value) -> Vec<RoomRef> {
    serde_json::from_value(v.clone()).expect("pièces")
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .expect("liste")
        .iter()
        .map(|k| k.as_str().expect("clé").to_owned())
        .collect()
}

/// `saved` peut contenir autre chose que des textes (3, null) : ignorés, comme sur le web.
fn saved(v: &Value) -> Option<Vec<String>> {
    v.as_array().map(|a| {
        a.iter()
            .filter_map(|k| k.as_str().map(str::to_owned))
            .collect()
    })
}

fn tri(v: &Value) -> Tri {
    match v.as_str() {
        Some("plan") => Tri::Plan,
        Some("perso") => Tri::Perso,
        Some("nom") => Tri::Nom,
        other => panic!("tri inconnu : {other:?}"),
    }
}

#[test]
fn arrange_gives_the_same_sections_as_the_web_app() {
    let fx = fixture();
    let cases = fx["arrange"].as_array().unwrap();
    assert!(cases.len() >= 10, "la fixture couvre les cas annoncés");
    for c in cases {
        let name = c["name"].as_str().unwrap();
        let f = floors(c.get("floors").unwrap_or(&fx["floors"]));
        let r = rooms(c.get("rooms").unwrap_or(&fx["rooms"]));
        let s = saved(&c["saved"]);
        let grouper = c["grouper"].as_bool().unwrap();
        let got = arrange(ArrangeInput {
            floors: &f,
            rooms: &r,
            loose: c["loose"].as_bool().unwrap(),
            bridges: c["bridges"].as_bool().unwrap(),
            grouper,
            tri: tri(&c["tri"]),
            saved: s.as_deref(),
        });
        assert_eq!(got.grouped, grouper, "{name}");
        let want: Vec<(Option<String>, Vec<String>)> = c["sections"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| (s["title"].as_str().map(str::to_owned), strings(&s["keys"])))
            .collect();
        let got: Vec<(Option<String>, Vec<String>)> = got
            .sections
            .into_iter()
            .map(|s| (s.title, s.keys))
            .collect();
        assert_eq!(got, want, "{name}");
    }
}

#[test]
fn moves_inside_a_floor_match_the_web_app() {
    let fx = fixture();
    let r = rooms(&fx["rooms"]);
    let moves = fx["moves"].as_array().unwrap();
    assert!(moves.len() >= 3);
    for m in moves {
        let got = move_in_floor(
            &strings(&m["order"]),
            &r,
            m["floor"].as_str().unwrap(),
            m["from"].as_u64().unwrap() as usize,
            m["to"].as_u64().unwrap() as usize,
        );
        assert_eq!(got, strings(&m["expect"]), "{}", m["name"]);
    }
}

#[test]
fn the_saved_order_matches_the_web_app() {
    let fx = fixture();
    let r = rooms(&fx["rooms"]);
    for v in fx["save"].as_array().unwrap() {
        let want = v["expect"].as_array().map(|_| strings(&v["expect"]));
        assert_eq!(
            order_to_save(&strings(&v["order"]), &r),
            want,
            "{}",
            v["name"]
        );
    }
}

#[test]
fn announcements_match_the_web_app() {
    let fx = fixture();
    for a in fx["announce"].as_array().unwrap() {
        assert_eq!(
            moved_text(
                a["room"].as_str().unwrap(),
                a["index"].as_u64().unwrap() as usize,
                a["count"].as_u64().unwrap() as usize,
                a["floor"].as_str(),
            ),
            a["expect"].as_str().unwrap(),
            "{}",
            a["name"]
        );
    }
}

/// Les propriétés hors fixture de `affichage.test.mjs`.
#[test]
fn round_trip_and_other_floors_keep_their_places() {
    let fx = fixture();
    let r = rooms(&fx["rooms"]);
    let order = merge_order(&r, Some(&["2/6".to_string(), "1/3".to_string()]));
    let moved = move_in_floor(&order, &r, "2", 0, 2);
    assert_eq!(merge_order(&r, Some(&moved)), moved);
    for (i, k) in order.iter().enumerate() {
        if k.starts_with("1/") {
            assert_eq!(&moved[i], k);
        }
    }
    assert_eq!(order_to_save(&merge_order(&r, None), &r), None);
}
