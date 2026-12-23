//! Cœur du client Ostal, sans interface : la connexion au serveur (`net`), l'état tel
//! que le protocole le décrit (`model`) et les séries lues à la demande (`series`).
//!
//! L'interface (egui) est dans le binaire `ostal`. Cette bibliothèque existe
//! pour que la couche réseau soit testée contre le vrai serveur (`tests/`), sans fenêtre.

pub mod affichage;
pub mod clip;
pub mod faces;
pub mod logging;
pub mod model;
pub mod net;
pub mod requests;
pub mod series;
pub mod temperatures;
pub mod tokens_css;
pub mod video;
