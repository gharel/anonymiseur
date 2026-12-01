//! Raccourcis clavier : la liste, leur libellé (Ctrl sous Windows, Cmd sous
//! macOS) et la lecture des touches au début de chaque image. Aucune touche
//! n'est dessinée sur un bouton : chaque raccourci est dans l'infobulle de son
//! bouton, dans le panneau F1 et dans la palette de commandes.

use egui::{Key, KeyboardShortcut, Modifiers};

/// Action déclenchée par un raccourci.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    /// Ajouter des fichiers au dossier.
    Open,
    /// Ouvrir ou fermer la palette de commandes.
    Palette,
    /// Étape suivante (ou action principale de la dernière étape).
    Next,
    /// Annuler le traitement en cours, sinon revenir.
    Back,
    /// Annuler la dernière décision de vérification.
    Undo,
    /// Rétablir la décision annulée.
    Redo,
    /// Recherche dans le document ou le tableau de vérification.
    Find,
    /// Panneau des raccourcis.
    Help,
}

/// Raccourci : modificateur « commande » (Ctrl ou Cmd), Maj, et touche.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shortcut {
    pub command: bool,
    pub shift: bool,
    pub key: Key,
}

impl Shortcut {
    const fn cmd(key: Key) -> Self {
        Self {
            command: true,
            shift: false,
            key,
        }
    }

    const fn cmd_shift(key: Key) -> Self {
        Self {
            command: true,
            shift: true,
            key,
        }
    }

    const fn plain(key: Key) -> Self {
        Self {
            command: false,
            shift: false,
            key,
        }
    }

    pub fn egui(self) -> KeyboardShortcut {
        let mut m = if self.command {
            Modifiers::COMMAND
        } else {
            Modifiers::NONE
        };
        if self.shift {
            m |= Modifiers::SHIFT;
        }
        KeyboardShortcut::new(m, self.key)
    }

    /// Libellé : « Ctrl+O » (Windows), « Cmd+O » (macOS), « Ctrl+Maj+Z ».
    pub fn label(self) -> String {
        self.label_for(cfg!(target_os = "macos"))
    }

    pub fn label_for(self, mac: bool) -> String {
        let mut s = String::new();
        if self.command {
            s.push_str(if mac { "Cmd+" } else { "Ctrl+" });
        }
        if self.shift {
            s.push_str("Maj+");
        }
        s.push_str(key_name(self.key));
        s
    }
}

fn key_name(key: Key) -> &'static str {
    match key {
        Key::Enter => "Entrée",
        Key::Escape => "Échap",
        Key::Space => "Espace",
        Key::ArrowUp => "↑",
        Key::ArrowDown => "↓",
        Key::F1 => "F1",
        Key::F => "F",
        Key::K => "K",
        Key::O => "O",
        Key::V => "V",
        Key::Y => "Y",
        Key::Z => "Z",
        _ => "?",
    }
}

pub const OPEN: Shortcut = Shortcut::cmd(Key::O);
pub const PALETTE: Shortcut = Shortcut::cmd(Key::K);
pub const NEXT: Shortcut = Shortcut::cmd(Key::Enter);
pub const BACK: Shortcut = Shortcut::plain(Key::Escape);
pub const UNDO: Shortcut = Shortcut::cmd(Key::Z);
pub const REDO: Shortcut = Shortcut::cmd_shift(Key::Z);
/// Autre touche pour rétablir (usage de Windows).
pub const REDO_ALT: Shortcut = Shortcut::cmd(Key::Y);
/// Coller : un texte devient un document du dossier ; une fois les fichiers
/// enregistrés, la réponse de l'IA est collée et restaurée. Le système l'envoie
/// comme un événement « coller », lu par l'application : affiché seulement.
pub const PASTE: Shortcut = Shortcut::cmd(Key::V);
pub const FIND: Shortcut = Shortcut::cmd(Key::F);
pub const HELP: Shortcut = Shortcut::plain(Key::F1);

/// Un groupe du panneau « Raccourcis » : titre et lignes (touches, action).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HelpGroup {
    pub title: &'static str,
    pub rows: Vec<(String, &'static str)>,
}

/// Titres des trois groupes du panneau « Raccourcis ».
pub const GROUP_EVERYWHERE: &str = "Partout";
pub const GROUP_VERIFY: &str = "Pendant la vérification";
pub const GROUP_OTHER_APP: &str = "Depuis une autre application";

/// Groupes affichés dans le panneau « Raccourcis ».
pub fn help_groups() -> Vec<HelpGroup> {
    vec![
        HelpGroup {
            title: GROUP_EVERYWHERE,
            rows: vec![
                (PALETTE.label(), "Palette de commandes : toutes les actions"),
                (OPEN.label(), "Ajouter des fichiers au dossier de travail"),
                (
                    PASTE.label(),
                    "Coller un texte : il devient un document ; une fois les fichiers enregistrés, la réponse de l'IA est collée et restaurée",
                ),
                (UNDO.label(), "Annuler la dernière décision"),
                (
                    format!("{} ou {}", REDO_ALT.label(), REDO.label()),
                    "Rétablir la décision annulée",
                ),
                (FIND.label(), "Rechercher dans le document ou le tableau"),
                (NEXT.label(), "Action principale de l'écran"),
                (
                    BACK.label(),
                    "Arrêter le traitement en cours, sinon revenir",
                ),
                (HELP.label(), "Afficher ces raccourcis"),
            ],
        },
        HelpGroup {
            title: GROUP_VERIFY,
            rows: vec![
                (
                    "M, V".to_owned(),
                    "Masquer, laisser visible la valeur à décider",
                ),
                ("S, P".to_owned(), "Valeur à décider suivante, précédente"),
                (
                    "← → ↑ ↓, Espace".to_owned(),
                    "Parcourir les valeurs du texte ou du tableau, les masquer ou les laisser visibles",
                ),
                (
                    "Maj+← →".to_owned(),
                    "Étendre la sélection d'un mot, pour la masquer partout",
                ),
            ],
        },
        HelpGroup {
            title: GROUP_OTHER_APP,
            rows: vec![
                (
                    super::hotkeys::MASK.label(),
                    "Masquer le texte copié, depuis n'importe quelle application",
                ),
                (
                    super::hotkeys::RESTORE.label(),
                    "Restaurer le texte copié, depuis n'importe quelle application",
                ),
            ],
        },
    ]
}

/// Nombre de lignes du panneau « Raccourcis », titres de groupe compris.
pub fn help_line_count() -> usize {
    help_groups().iter().map(|g| 1 + g.rows.len()).sum()
}

/// Texte d'infobulle avec son raccourci : « Continuer (Ctrl+Entrée) ».
pub fn with_shortcut(text: &str, s: Shortcut) -> String {
    format!("{text} ({})", s.label())
}

/// Lit (et consomme) les raccourcis de cette image.
///
/// - Les raccourcis avec Maj sont lus avant leur forme simple : egui accepte
///   Ctrl+Maj+Z pour Ctrl+Z.
/// - Ctrl+V n'est pas lu ici : le système l'envoie comme un événement
///   « coller », traité par l'application (`take_unrequested_paste`).
/// - Annuler et rétablir ne sont pas pris quand un champ de saisie a le focus :
///   le champ garde son propre historique de saisie.
/// - Échap n'est pris que si aucun champ n'a le focus et qu'aucun menu n'est
///   ouvert : sinon il ferme le menu ou quitte le champ, comme d'habitude.
pub fn read(ctx: &egui::Context) -> Vec<Command> {
    let mut out = Vec::new();
    let popup_open = egui::Popup::is_any_open(ctx);
    let focused = ctx.memory(|m| m.focused().is_some());
    let typing = ctx.text_edit_focused();
    ctx.input_mut(|i| {
        if i.consume_shortcut(&PALETTE.egui()) {
            out.push(Command::Palette);
        }
        if i.consume_shortcut(&OPEN.egui()) {
            out.push(Command::Open);
        }
        if i.consume_shortcut(&NEXT.egui()) {
            out.push(Command::Next);
        }
        if !typing {
            if i.consume_shortcut(&REDO.egui()) || i.consume_shortcut(&REDO_ALT.egui()) {
                out.push(Command::Redo);
            }
            if i.consume_shortcut(&UNDO.egui()) {
                out.push(Command::Undo);
            }
        }
        if i.consume_shortcut(&FIND.egui()) {
            out.push(Command::Find);
        }
        if i.consume_shortcut(&HELP.egui()) {
            out.push(Command::Help);
        }
        if !popup_open && !focused && i.consume_shortcut(&BACK.egui()) {
            out.push(Command::Back);
        }
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Toutes les lignes du panneau, groupes confondus.
    fn rows() -> Vec<(String, &'static str)> {
        help_groups().into_iter().flat_map(|g| g.rows).collect()
    }

    #[test]
    fn labels_follow_the_platform() {
        assert_eq!(OPEN.label_for(false), "Ctrl+O");
        assert_eq!(OPEN.label_for(true), "Cmd+O");
        assert_eq!(NEXT.label_for(false), "Ctrl+Entrée");
        assert_eq!(BACK.label_for(true), "Échap");
        assert_eq!(HELP.label_for(false), "F1");
        assert_eq!(PALETTE.label_for(false), "Ctrl+K");
        assert_eq!(REDO.label_for(false), "Ctrl+Maj+Z");
        assert_eq!(REDO_ALT.label_for(false), "Ctrl+Y");
        assert_eq!(PASTE.label_for(true), "Cmd+V");
        assert_eq!(
            with_shortcut("Continuer", NEXT),
            format!("Continuer ({})", NEXT.label())
        );
    }

    #[test]
    fn help_has_three_titled_groups() {
        let groups = help_groups();
        let titles: Vec<&str> = groups.iter().map(|g| g.title).collect();
        assert_eq!(
            titles,
            [
                "Partout",
                "Pendant la vérification",
                "Depuis une autre application"
            ]
        );
        assert!(groups.iter().all(|g| !g.rows.is_empty()));
        assert_eq!(help_line_count(), 3 + rows().len());
    }

    #[test]
    fn help_lists_every_shortcut() {
        let rows = rows();
        assert_eq!(rows.len(), 15);
        assert!(rows.iter().all(|(k, a)| !k.is_empty() && !a.is_empty()));
        assert!(
            rows.iter().all(|(k, _)| !k.contains('?')),
            "touche sans nom"
        );
        for s in [PALETTE, UNDO, REDO, REDO_ALT, PASTE, NEXT, HELP, OPEN, FIND] {
            assert!(
                rows.iter().any(|(k, _)| k.contains(&s.label())),
                "{} absent du panneau",
                s.label()
            );
        }
        // Touches de la file « À décider » : S, P, M, V ; plus de G, J, K.
        assert!(
            rows.iter()
                .any(|(k, a)| k == "S, P" && a.contains("suivante"))
        );
        assert!(
            rows.iter()
                .any(|(k, a)| k == "M, V" && a.contains("laisser visible"))
        );
        // Plus de Ctrl+Maj+V, de Ctrl+1 à Ctrl+4 ni de « / ».
        assert!(rows.iter().all(|(k, a)| {
            !k.contains("J, K")
                && !k.contains("M, G")
                && !k.contains("Maj+V")
                && !k.contains("1 à")
                && !k.contains('/')
                && !a.to_lowercase().contains("garder")
        }));
        for g in super::super::hotkeys::ALL {
            assert!(
                rows.iter().any(|(k, _)| *k == g.label()),
                "{} absent du panneau",
                g.label()
            );
        }
    }

    fn key(key: Key, modifiers: Modifiers) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    fn read_events(events: Vec<egui::Event>) -> Vec<Command> {
        let ctx = egui::Context::default();
        let input = egui::RawInput {
            events,
            ..Default::default()
        };
        let mut got = Vec::new();
        let mut output = ctx.run_ui(input, |ui| got = read(ui.ctx()));
        // En debug, epaint refuse qu'on abandonne des textures non appliquées (atlas de police).
        output.textures_delta.clear();
        got
    }

    #[test]
    fn shortcuts_are_consumed() {
        let got = read_events(vec![
            key(Key::O, Modifiers::COMMAND),
            key(Key::Escape, Modifiers::NONE),
        ]);
        assert_eq!(got, vec![Command::Open, Command::Back]);
    }

    #[test]
    fn ctrl_y_redoes_like_ctrl_shift_z() {
        let shift = Modifiers::COMMAND | Modifiers::SHIFT;
        assert_eq!(read_events(vec![key(Key::Z, shift)]), vec![Command::Redo]);
        assert_eq!(
            read_events(vec![key(Key::Y, Modifiers::COMMAND)]),
            vec![Command::Redo]
        );
        assert_eq!(
            read_events(vec![key(Key::Z, Modifiers::COMMAND)]),
            vec![Command::Undo]
        );
    }

    #[test]
    fn removed_shortcuts_do_nothing() {
        // Ctrl+Maj+V (remplacé par Ctrl+V), Ctrl+1 à Ctrl+4 et « / » ne
        // déclenchent plus rien : les étapes se cliquent, la recherche est Ctrl+F.
        let shift = Modifiers::COMMAND | Modifiers::SHIFT;
        assert!(read_events(vec![key(Key::V, shift)]).is_empty());
        for n in [Key::Num1, Key::Num2, Key::Num3, Key::Num4] {
            assert!(read_events(vec![key(n, Modifiers::COMMAND)]).is_empty());
        }
        assert!(read_events(vec![key(Key::Slash, Modifiers::NONE)]).is_empty());
        assert_eq!(
            read_events(vec![key(Key::K, Modifiers::COMMAND)]),
            vec![Command::Palette]
        );
    }
}
