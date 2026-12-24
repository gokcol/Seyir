//! Rebind the viewer's single-key actions. Text, native accelerators, hold-to-
//! preview gestures and editor shortcuts retain their platform bindings.
use super::{
    egui::{self, Key, Key::*},
    remember, tr,
};

const FILE: &str = "viewer-shortcuts.json";
const ACTIONS: [(Key, &str); 9] = [
    (G, "Quick Grid"),
    (P, "Pick"),
    (R, "Smart Review"),
    (C, "Compare side by side"),
    (T, "Toggle filmstrip"),
    (I, "Info Overlay"),
    (H, "Focus check"),
    (K, "Color Picker"),
    (Z, "Lock zoom while browsing"),
];
const ALLOWED: [Key; 27] = [
    A, C, D, E, F, G, H, I, J, K, L, N, P, R, S, T, U, V, W, Y, Z, F2, F3, F4, F5, F6, F7,
];

#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) struct Bindings([Key; ACTIONS.len()]);

impl Default for Bindings {
    fn default() -> Self {
        Self(ACTIONS.map(|(key, _)| key))
    }
}
impl Bindings {
    fn valid(&self) -> bool {
        self.0
            .iter()
            .enumerate()
            .all(|(i, k)| ALLOWED.contains(k) && !self.0[..i].contains(k))
    }
    pub(super) fn load() -> Self {
        if cfg!(test) {
            return Self::default();
        }
        remember::load(FILE).filter(Self::valid).unwrap_or_default()
    }
    pub(super) fn key(&self, default: Key) -> Key {
        ACTIONS
            .iter()
            .position(|(k, _)| *k == default)
            .map_or(default, |i| self.0[i])
    }
    pub(super) fn label<'a>(&self, name: &'a str) -> &'a str {
        ACTIONS
            .iter()
            .position(|(k, _)| k.name() == name)
            .map_or(name, |i| self.0[i].name())
    }
    pub(super) fn contains(&self, key: Key) -> bool {
        self.0.contains(&key)
    }
    fn bind(&mut self, i: usize, k: Key) {
        if ALLOWED.contains(&k) && !self.0.contains(&k) {
            self.0[i] = k;
        }
    }
    pub(super) fn settings(&mut self, ui: &mut egui::Ui) {
        ui.collapsing(tr("Keyboard Shortcuts"), |ui| {
            let mut next = *self;
            egui::Grid::new("viewer-keys")
                .num_columns(2)
                .spacing([12., 5.])
                .show(ui, |ui| {
                    for (i, (_, name)) in ACTIONS.iter().enumerate() {
                        ui.label(tr(name));
                        egui::ComboBox::from_id_salt(i)
                            .width(76.)
                            .selected_text(self.0[i].name())
                            .show_ui(ui, |ui| {
                                for k in ALLOWED {
                                    let selected = self.0[i] == k;
                                    if (selected || !self.contains(k))
                                        && ui.selectable_label(selected, k.name()).clicked()
                                    {
                                        next.bind(i, k);
                                    }
                                }
                            });
                        ui.end_row();
                    }
                });
            if ui
                .add_enabled(
                    *self != Self::default(),
                    super::ActionButton::new(super::Glyph::Refresh, "Reset"),
                )
                .clicked()
            {
                next = Self::default();
            }
            if next != *self {
                if let Err(error) = remember::save(FILE, &next) {
                    ui.colored_label(ui.visuals().error_fg_color, error.to_string());
                } else {
                    *self = next;
                }
            }
        });
    }
}

#[test]
fn custom_keys_are_unique_persistent_and_do_not_claim_hold_or_system_keys() {
    let mut keys = Bindings::default();
    assert!(keys.valid());
    keys.bind(0, J);
    keys.bind(1, J);
    keys.bind(1, Q);
    keys.bind(1, F11);
    assert_eq!(keys.key(G), J);
    assert_eq!(keys.key(P), P);
    assert_eq!(keys.label("G"), "J");
    assert_eq!(keys.label("Cmd+G"), "Cmd+G");
    let data = serde_json::to_string(&keys).unwrap();
    assert!(serde_json::from_str::<Bindings>(&data).unwrap() == keys);
    keys.0[1] = J;
    assert!(!keys.valid());
}
