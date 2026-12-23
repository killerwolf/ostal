//! Essais sans fenêtre : des images dessinées par egui, lues par leur arbre d'accessibilité (ce
//! que VoiceOver reçoit), avec de vraies touches et de vraies actions.

use eframe::egui::{self, accesskit};

pub struct Screen {
    pub ctx: egui::Context,
    nodes: std::collections::BTreeMap<accesskit::NodeId, accesskit::Node>,
    tree: accesskit::TreeId,
    focus: accesskit::NodeId,
}

impl Screen {
    pub fn new() -> Self {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        Self {
            ctx,
            nodes: Default::default(),
            tree: accesskit::TreeId::ROOT,
            focus: accesskit::NodeId(0),
        }
    }

    /// Une image de 1200 × 800 px avec ces événements.
    pub fn frame(&mut self, events: Vec<egui::Event>, mut draw: impl FnMut(&mut egui::Ui)) {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1200.0, 800.0),
            )),
            focused: true,
            events,
            ..Default::default()
        };
        let mut out = self.ctx.run_ui(input, |ui| draw(ui));
        out.textures_delta.clear();
        if let Some(update) = out.platform_output.accesskit_update {
            self.tree = update.tree_id;
            self.focus = update.focus;
            self.nodes = update.nodes.into_iter().collect();
        }
    }

    fn text_of(node: &accesskit::Node) -> &str {
        node.label().or_else(|| node.value()).unwrap_or("")
    }

    /// Le premier élément dont le nom est exactement `name`.
    fn find(&self, name: &str) -> Option<accesskit::NodeId> {
        self.nodes
            .iter()
            .find(|(_, n)| Self::text_of(n) == name)
            .map(|(id, _)| *id)
    }

    pub fn has(&self, name: &str) -> bool {
        self.find(name).is_some()
    }

    pub fn disabled(&self, name: &str) -> bool {
        self.find(name)
            .is_some_and(|id| self.nodes[&id].is_disabled())
    }

    /// Les champs de saisie, de haut en bas.
    pub fn fields(&self) -> Vec<accesskit::NodeId> {
        let mut fields: Vec<_> = self
            .nodes
            .iter()
            .filter(|(_, n)| {
                matches!(
                    n.role(),
                    accesskit::Role::TextInput | accesskit::Role::PasswordInput
                )
            })
            .map(|(id, n)| (n.bounds().map_or(0.0, |b| b.y0), *id))
            .collect();
        fields.sort_by(|a, b| a.0.total_cmp(&b.0));
        fields.into_iter().map(|(_, id)| id).collect()
    }

    /// Le nom de l'élément qui a le focus clavier.
    pub fn focused(&self) -> String {
        self.nodes
            .get(&self.focus)
            .map(|n| Self::text_of(n).to_string())
            .unwrap_or_default()
    }

    pub fn action(&self, action: accesskit::Action, node: accesskit::NodeId) -> egui::Event {
        egui::Event::AccessKitActionRequest(accesskit::ActionRequest {
            action,
            target_tree: self.tree,
            target_node: node,
            data: None,
        })
    }

    /// Un clic sur l'élément nommé `name` (VoiceOver : VO + Espace).
    pub fn click(&self, name: &str) -> egui::Event {
        let node = self
            .find(name)
            .unwrap_or_else(|| panic!("élément introuvable : {name}"));
        self.action(accesskit::Action::Click, node)
    }

    /// Donne le focus clavier à l'élément nommé `name`.
    pub fn focus_on(&self, name: &str) -> egui::Event {
        let node = self
            .find(name)
            .unwrap_or_else(|| panic!("élément introuvable : {name}"));
        self.action(accesskit::Action::Focus, node)
    }
}

pub fn key(key: egui::Key) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: Some(key),
        pressed: true,
        repeat: false,
        modifiers: Default::default(),
    }
}
