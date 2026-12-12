//! Ostal Server : le serveur Ostal sous forme d'application de la barre de menus.
//!
//! Tout ce qui se décide sans interface (texte d'état, décision de démarrage, LaunchAgent,
//! veille, modèle du menu) est ici et se teste ; `main.rs` ne fait que brancher l'interface
//! (icône de barre de menus et fenêtre egui) sur le [`controller`].

pub mod accounts;
pub mod agent;
pub mod agents;
pub mod cameras;
pub mod confirm;
pub mod controller;
pub mod descriptions;
pub mod dest;
pub mod extensions;
pub mod faces;
pub mod icon;
pub mod journal;
pub mod labels;
pub mod menu;
pub mod overview;
pub mod presence;
pub mod relays;
pub mod signals;
pub mod sleep;
pub mod startup;
pub mod status;
pub mod system;
pub mod tailscale;
pub mod todo;
pub mod version;
pub mod welcome;
