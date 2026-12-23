//! Palette de commandes (Ctrl+K) : toutes les actions de l'application,
//! trouvées par une recherche tolérante (sans accents ni majuscules, mots
//! dans n'importe quel ordre), choisies aux flèches, lancées par Entrée.
//! Sans egui : la liste, le filtre et la sélection se testent seuls.

use super::anonymize::fold;
use super::express;
use super::workspace::{FolderFacts, Screen, Step, blocker};
use crate::ui::hotkeys;
use crate::ui::prefs::{ZOOM_DEFAULT, ZOOM_MAX, ZOOM_MIN};
use crate::ui::shortcuts::{self, Shortcut};
use crate::ui::theme::ThemeChoice;
use anon_core::{Goal, Recipient};

/// Action proposée par la palette.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    GoTo(Step),
    Next,
    Home,
    AddFiles,
    PasteText,
    OpenKey,
    Examples,
    SetGoal(Goal),
    SetRecipient(Recipient),
    Theme(ThemeChoice),
    Undo,
    Redo,
    PasteResponse,
    CopyInstruction,
    Find,
    Shortcuts,
    /// Ouvrir le panneau « Bibliothèque de termes ».
    Library,
    /// Ouvrir « À propos d'Anonymiseur ».
    About,
    /// Fenêtre « Notes de version ».
    Notes,
    /// Ouvrir « Mes clés de restauration ».
    Keys,
    /// Fermer le dossier (après confirmation) : l'accueil, sans décision ni clé.
    CloseDossier,
    /// Bilan : appliquer toutes les corrections proposées.
    FixAll,
    /// Presse-papiers express : masquer ou restaurer le texte copié.
    Clipboard(express::Action),
    /// Activer (`true`) ou désactiver les raccourcis globaux du presse-papiers.
    GlobalHotkeys(bool),
    /// Agrandir (`1`) ou réduire (`-1`) toute l'interface d'un pas de 10 %.
    Zoom(i32),
    /// Revenir à la taille normale de l'interface.
    ZoomReset,
}

/// Une ligne de la palette.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub action: Action,
    pub label: String,
    /// Mots supplémentaires pour la recherche (synonymes), jamais affichés.
    pub keywords: &'static str,
    /// Raccourci affiché à droite.
    pub shortcut: Option<String>,
    /// Action impossible pour l'instant : la raison, affichée sous le libellé.
    pub blocker: Option<&'static str>,
}

impl Entry {
    fn new(action: Action, label: impl Into<String>, keywords: &'static str) -> Self {
        Self {
            action,
            label: label.into(),
            keywords,
            shortcut: None,
            blocker: None,
        }
    }

    fn key(mut self, s: Shortcut) -> Self {
        self.shortcut = Some(s.label());
        self
    }

    fn blocked(mut self, why: Option<&'static str>) -> Self {
        self.blocker = why;
        self
    }

    pub fn enabled(&self) -> bool {
        self.blocker.is_none()
    }
}

/// État de l'application utile à la palette.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Context {
    pub screen: Screen,
    pub step: Step,
    pub goal: Goal,
    pub recipient: Recipient,
    pub theme: ThemeChoice,
    pub facts: FolderFacts,
    pub can_undo: bool,
    pub can_redo: bool,
    /// Ce qui empêche « Tout corriger » ; `None` : des corrections sont proposées.
    pub fix_all: Option<&'static str>,
    /// Raccourcis globaux du presse-papiers activés (préférence).
    pub global_hotkeys: bool,
    /// Raccourcis globaux interdits par les réglages d'organisation.
    pub hotkeys_fixed: bool,
    /// Une clé est ouverte : le presse-papiers peut être restauré.
    pub key_open: bool,
    /// Échelle actuelle de l'interface, en pour cent (100 : taille normale).
    pub zoom_percent: u32,
}

const NOTHING_TO_UNDO: &str = "Aucune décision à annuler.";
const NOTHING_TO_REDO: &str = "Aucune décision à rétablir.";
const FIND_ONLY_IN_VERIFY: &str = "La recherche porte sur le tableau de l'étape Vérifier.";
const ALREADY_HOME: &str = "Vous êtes déjà à l'accueil.";
/// Raison : aucun dossier à fermer.
pub const NO_DOSSIER: &str = "Aucun dossier ouvert.";
/// Copie de la phrase à joindre aux fichiers envoyés à l'IA (écran Envoyé et
/// palette), et sa notification.
pub const COPY_INSTRUCTION: &str = "Copier la phrase à joindre aux fichiers";
pub const INSTRUCTION_COPIED: &str = "Phrase à joindre copiée";
/// Raison : le bilan ne propose aucune correction.
pub const NOTHING_TO_FIX: &str = "Le bilan ne propose aucune correction.";
/// Raison : raccourcis globaux interdits par l'organisation.
pub const HOTKEYS_FIXED: &str = "Fixé par votre organisation : raccourcis globaux désactivés.";
/// Raison : aucune clé ouverte pour restaurer le presse-papiers.
pub const NO_OPEN_KEY: &str = "Aucune clé ouverte : masquez d'abord un texte copié.";

/// Échelle de l'interface en pour cent, arrondie.
pub fn zoom_percent(zoom: f32) -> u32 {
    (zoom * 100.0).round().max(0.0) as u32
}

/// Raisons : l'échelle est déjà à sa borne.
pub const ZOOM_AT_MAX: &str = "L'interface est déjà à sa taille maximale (200 %).";
pub const ZOOM_AT_MIN: &str = "L'interface est déjà à sa taille minimale (80 %).";
pub const ZOOM_AT_DEFAULT: &str = "L'interface est déjà à sa taille normale.";

/// Toutes les actions, dans l'ordre d'affichage, avec leur état.
pub fn entries(c: &Context) -> Vec<Entry> {
    let f = &c.facts;
    let busy = f.busy.then_some(super::workspace::BUSY);
    let mut v = Vec::new();
    for step in Step::ALL {
        v.push(
            Entry::new(
                Action::GoTo(step),
                format!("Aller à l'étape {}", step.label()),
                "étape aller dossier",
            )
            .blocked(blocker(step, c.goal, f)),
        );
    }
    let next = match c.screen {
        Screen::Folder => c
            .step
            .next()
            .map_or(Some("Réponse est la dernière étape."), |s| {
                blocker(s, c.goal, f)
            }),
        Screen::Home => {
            Some("Ouvrez d'abord un dossier : déposez des fichiers ou collez un texte.")
        }
    };
    v.push(
        Entry::new(Action::Next, "Étape suivante", "continuer suivant avancer")
            .key(shortcuts::NEXT)
            .blocked(next),
    );
    v.push(
        Entry::new(
            Action::Home,
            "Revenir à l'accueil",
            "accueil début objectif",
        )
        .blocked((c.screen == Screen::Home).then_some(ALREADY_HOME).or(busy)),
    );
    v.push(
        Entry::new(
            Action::AddFiles,
            "Ajouter des fichiers",
            "ouvrir déposer documents choisir importer",
        )
        .key(shortcuts::OPEN)
        .blocked(busy),
    );
    v.push(
        Entry::new(
            Action::PasteText,
            "Coller un texte comme document",
            "presse-papiers texte libre coller",
        )
        .key(shortcuts::PASTE)
        .blocked(busy),
    );
    v.push(
        Entry::new(
            Action::OpenKey,
            "Ouvrir une clé de restauration",
            "anonmap restaurer réponse table correspondance",
        )
        .blocked(busy),
    );
    v.push(
        Entry::new(
            Action::Examples,
            "Essayer avec des exemples",
            "démonstration fictifs essai",
        )
        .blocked(busy),
    );
    for g in Goal::ALL {
        let same = (c.goal == *g).then_some("C'est déjà l'objectif choisi.");
        v.push(
            Entry::new(
                Action::SetGoal(*g),
                format!("Objectif : {}", g.label()),
                "objectif but mode réversible irréversible",
            )
            .blocked(same.or(busy)),
        );
    }
    for r in Recipient::ALL {
        let same = (c.recipient == *r).then_some("C'est déjà le destinataire choisi.");
        v.push(
            Entry::new(
                Action::SetRecipient(*r),
                format!("Destinataire : {}", r.label()),
                "destinataire pour envoi partage",
            )
            .blocked(same),
        );
    }
    for t in ThemeChoice::ALL {
        let same = (c.theme == t).then_some("C'est déjà le thème choisi.");
        v.push(
            Entry::new(
                Action::Theme(t),
                format!("Thème : {}", t.label().to_lowercase()),
                "thème apparence mode couleurs sombre clair",
            )
            .blocked(same),
        );
    }
    let (min, max) = (zoom_percent(ZOOM_MIN), zoom_percent(ZOOM_MAX));
    v.push(
        Entry::new(
            Action::Zoom(1),
            "Agrandir",
            "zoom taille texte plus grand loupe accessibilité échelle",
        )
        .key(shortcuts::ZOOM_IN)
        .blocked((c.zoom_percent >= max).then_some(ZOOM_AT_MAX)),
    );
    v.push(
        Entry::new(
            Action::Zoom(-1),
            "Réduire",
            "zoom taille texte plus petit échelle",
        )
        .key(shortcuts::ZOOM_OUT)
        .blocked((c.zoom_percent <= min).then_some(ZOOM_AT_MIN)),
    );
    v.push(
        Entry::new(
            Action::ZoomReset,
            "Taille normale",
            "zoom taille texte normale 100 réinitialiser échelle",
        )
        .key(shortcuts::ZOOM_RESET)
        .blocked((c.zoom_percent == zoom_percent(ZOOM_DEFAULT)).then_some(ZOOM_AT_DEFAULT)),
    );
    v.push(
        Entry::new(
            Action::Undo,
            "Annuler la dernière décision",
            "annuler défaire retour",
        )
        .key(shortcuts::UNDO)
        .blocked((!c.can_undo).then_some(NOTHING_TO_UNDO).or(busy)),
    );
    v.push(
        Entry::new(
            Action::Redo,
            "Rétablir la décision annulée",
            "rétablir refaire",
        )
        .key(shortcuts::REDO_ALT)
        .blocked((!c.can_redo).then_some(NOTHING_TO_REDO).or(busy)),
    );
    v.push(
        Entry::new(
            Action::FixAll,
            "Tout corriger",
            "bilan corrections corriger évaluation reconnaissable",
        )
        .blocked(busy.or(c.fix_all)),
    );
    v.push(
        Entry::new(
            Action::PasteResponse,
            "Coller la réponse de l'IA et la restaurer",
            "réponse restaurer coller presse-papiers",
        )
        .key(shortcuts::PASTE)
        .blocked(blocker(Step::Response, c.goal, f)),
    );
    v.push(Entry::new(
        Action::CopyInstruction,
        COPY_INSTRUCTION,
        "explication phrase joindre fichiers consigne prompt instructions balises",
    ));
    let find = (c.screen != Screen::Folder || c.step != Step::Verify || !f.analyzed)
        .then_some(FIND_ONLY_IN_VERIFY);
    v.push(
        Entry::new(
            Action::Find,
            "Rechercher dans le tableau",
            "chercher filtrer valeur",
        )
        .key(shortcuts::FIND)
        .blocked(find),
    );
    v.push(
        Entry::new(
            Action::Shortcuts,
            "Afficher les raccourcis clavier",
            "aide clavier touches",
        )
        .key(shortcuts::HELP),
    );
    v.push(Entry::new(
        Action::Library,
        "Ouvrir la bibliothèque de termes",
        "toujours masquer ne jamais masquer liste termes mots chiffrée conserver partager importer exporter collègue",
    ));
    v.push(Entry::new(
        Action::About,
        "À propos d'Anonymiseur",
        "version édition lite complète licence publications mises à jour limites organisation réglages",
    ));
    v.push(Entry::new(
        Action::Notes,
        "Voir les notes de version",
        "nouveautés changements version mise à jour quoi de neuf",
    ));
    v.push(Entry::new(
        Action::Keys,
        "Voir mes clés de restauration",
        "clés liste échéance conservation échue détruire supprimer dossier des clés",
    ));
    v.push(
        Entry::new(
            Action::CloseDossier,
            "Fermer le dossier",
            "recommencer vider oublier effacer nouveau dossier clé mémoire",
        )
        .blocked(busy.or((f.documents == 0 && !f.key).then_some(NO_DOSSIER))),
    );
    for a in express::Action::ALL {
        let mut e = Entry::new(
            Action::Clipboard(a),
            a.label(),
            "presse-papiers express texte copié coller global",
        );
        if c.global_hotkeys {
            e.shortcut = Some(hotkeys::shortcut(a).label());
        }
        let why = match a {
            express::Action::Mask => busy,
            express::Action::Restore => (!c.key_open).then_some(NO_OPEN_KEY),
        };
        v.push(e.blocked(why));
    }
    let toggle = if c.global_hotkeys {
        "Désactiver les raccourcis globaux du presse-papiers"
    } else {
        "Activer les raccourcis globaux du presse-papiers"
    };
    v.push(
        Entry::new(
            Action::GlobalHotkeys(!c.global_hotkeys),
            toggle,
            "raccourcis globaux presse-papiers clavier réglage préférence ctrl alt",
        )
        .blocked(c.hotkeys_fixed.then_some(HOTKEYS_FIXED)),
    );
    v
}

/// Vrai si chaque mot de `query` se trouve dans le libellé ou les mots-clés,
/// sans tenir compte des accents ni des majuscules.
pub fn matches(query: &str, label: &str, keywords: &str) -> bool {
    let hay = fold(&format!("{label} {keywords}"));
    fold(query)
        .split(|c: char| c.is_whitespace() || c == '\'' || c == '’')
        .filter(|w| !w.is_empty())
        .all(|w| hay.contains(w))
}

/// Indices des lignes qui correspondent à `query` : celles dont le libellé
/// contient la recherche d'abord, puis celles trouvées par les mots-clés.
pub fn filter(list: &[Entry], query: &str) -> Vec<usize> {
    let q = fold(query.trim());
    let mut in_label = Vec::new();
    let mut by_keyword = Vec::new();
    for (i, e) in list.iter().enumerate() {
        if !matches(&q, &e.label, e.keywords) {
            continue;
        }
        if matches(&q, &e.label, "") {
            in_label.push(i);
        } else {
            by_keyword.push(i);
        }
    }
    in_label.extend(by_keyword);
    in_label
}

/// Palette ouverte ou fermée, recherche, ligne choisie.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PaletteState {
    pub open: bool,
    pub query: String,
    /// Position dans la liste filtrée.
    pub selected: usize,
}

impl PaletteState {
    pub fn open(&mut self) {
        self.open = true;
        self.query.clear();
        self.selected = 0;
    }

    pub fn close(&mut self) {
        self.open = false;
        self.query.clear();
        self.selected = 0;
    }

    pub fn toggle(&mut self) {
        if self.open {
            self.close();
        } else {
            self.open();
        }
    }

    /// La recherche a changé : retour à la première ligne.
    pub fn query_changed(&mut self) {
        self.selected = 0;
    }

    /// Flèches : ligne suivante ou précédente, en boucle sur `len` lignes.
    pub fn move_by(&mut self, delta: isize, len: usize) {
        if len == 0 {
            self.selected = 0;
            return;
        }
        let cur = self.selected.min(len - 1) as isize;
        let len_i = len as isize;
        self.selected = (cur + delta).rem_euclid(len_i) as usize;
    }

    /// Action de la ligne choisie, si elle est possible.
    pub fn chosen(&self, list: &[Entry]) -> Option<Result<Action, &'static str>> {
        let shown = filter(list, &self.query);
        let i = shown.get(self.selected.min(shown.len().saturating_sub(1)))?;
        let e = list.get(*i)?;
        Some(match e.blocker {
            Some(why) => Err(why),
            None => Ok(e.action),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx() -> Context {
        Context {
            screen: Screen::Folder,
            step: Step::Verify,
            goal: Goal::Mask,
            recipient: Recipient::PublicAi,
            theme: ThemeChoice::System,
            facts: FolderFacts {
                documents: 4,
                analyzed: true,
                selected: 10,
                ..Default::default()
            },
            can_undo: true,
            can_redo: false,
            fix_all: Some(NOTHING_TO_FIX),
            global_hotkeys: true,
            hotkeys_fixed: false,
            key_open: false,
            zoom_percent: 100,
        }
    }

    fn labels(list: &[Entry], query: &str) -> Vec<String> {
        filter(list, query)
            .into_iter()
            .map(|i| list[i].label.clone())
            .collect()
    }

    #[test]
    fn search_ignores_accents_case_and_word_order() {
        let list = entries(&ctx());
        assert_eq!(labels(&list, "REPONSE")[0], "Aller à l'étape Réponse");
        assert_eq!(labels(&list, "etape bilan"), ["Aller à l'étape Bilan"]);
        assert_eq!(labels(&list, "bilan étape"), ["Aller à l'étape Bilan"]);
        // Le libellé d'abord, puis les lignes trouvées par leurs mots-clés.
        assert_eq!(labels(&list, "sombre")[0], "Thème : sombre");
        assert_eq!(labels(&list, "exemples"), ["Essayer avec des exemples"]);
        // Par un synonyme : « anonmap » trouve la clé.
        assert_eq!(labels(&list, "anonmap"), ["Ouvrir une clé de restauration"]);
        assert!(labels(&list, "xyz introuvable").is_empty());
        // Recherche vide : tout.
        assert_eq!(filter(&list, "").len(), list.len());
    }

    #[test]
    fn library_and_about_are_found_by_their_words() {
        let list = entries(&ctx());
        assert_eq!(
            labels(&list, "bibliothèque"),
            ["Ouvrir la bibliothèque de termes"]
        );
        assert_eq!(
            labels(&list, "toujours masquer"),
            ["Ouvrir la bibliothèque de termes"]
        );
        assert_eq!(labels(&list, "ne jamais masquer").len(), 1);
        assert_eq!(labels(&list, "propos"), ["À propos d'Anonymiseur"]);
        assert_eq!(labels(&list, "édition lite"), ["À propos d'Anonymiseur"]);
        // Toujours possibles : un dossier ouvert ou non, occupé ou non.
        let mut busy = ctx();
        busy.facts.busy = true;
        for c in [ctx(), busy] {
            for a in [Action::Library, Action::About, Action::Notes, Action::Keys] {
                assert!(entries(&c).iter().any(|e| e.action == a && e.enabled()));
            }
        }
    }

    /// Agrandir, Réduire, Taille normale : avec leur raccourci, bloquées à leur borne.
    #[test]
    fn zoom_entries_with_shortcuts_and_bounds() {
        let at = |zoom: f32| {
            let mut c = ctx();
            c.zoom_percent = zoom_percent(zoom);
            entries(&c)
        };
        let get = |list: &[Entry], a: Action| list.iter().find(|e| e.action == a).cloned();
        let normal = at(1.0);
        let bigger = get(&normal, Action::Zoom(1)).expect("Agrandir");
        assert_eq!(bigger.label, "Agrandir");
        assert_eq!(bigger.shortcut, Some(shortcuts::ZOOM_IN.label()));
        assert!(bigger.enabled());
        let smaller = get(&normal, Action::Zoom(-1)).expect("Réduire");
        assert_eq!(smaller.label, "Réduire");
        assert_eq!(smaller.shortcut, Some(shortcuts::ZOOM_OUT.label()));
        let reset = get(&normal, Action::ZoomReset).expect("Taille normale");
        assert_eq!(reset.label, "Taille normale");
        assert_eq!(reset.blocker, Some(ZOOM_AT_DEFAULT));
        let max = at(2.0);
        assert_eq!(
            get(&max, Action::Zoom(1)).and_then(|e| e.blocker),
            Some(ZOOM_AT_MAX)
        );
        assert!(get(&max, Action::ZoomReset).is_some_and(|e| e.enabled()));
        let min = at(0.8);
        assert_eq!(
            get(&min, Action::Zoom(-1)).and_then(|e| e.blocker),
            Some(ZOOM_AT_MIN)
        );
        // Trouvées par « zoom » et par « taille ».
        assert_eq!(labels(&normal, "zoom").len(), 3);
        assert!(labels(&normal, "taille").contains(&"Taille normale".to_owned()));
    }

    #[test]
    fn label_matches_come_before_keyword_matches() {
        let list = entries(&ctx());
        let found = labels(&list, "restaurer");
        assert_eq!(found[0], "Coller la réponse de l'IA et la restaurer");
        assert!(found.contains(&"Ouvrir une clé de restauration".to_owned()));
    }

    #[test]
    fn every_action_is_listed_with_its_shortcut() {
        let list = entries(&ctx());
        let find = |a: Action| list.iter().find(|e| e.action == a);
        for a in [
            Action::GoTo(Step::Verify),
            Action::GoTo(Step::Bilan),
            Action::GoTo(Step::Send),
            Action::GoTo(Step::Response),
            Action::Next,
            Action::Home,
            Action::AddFiles,
            Action::PasteText,
            Action::OpenKey,
            Action::Examples,
            Action::SetGoal(Goal::Mask),
            Action::SetGoal(Goal::Anonymize),
            Action::SetRecipient(Recipient::Publication),
            Action::Theme(ThemeChoice::Dark),
            Action::Undo,
            Action::Redo,
            Action::PasteResponse,
            Action::CopyInstruction,
            Action::Find,
            Action::Shortcuts,
            Action::Library,
            Action::About,
            Action::Notes,
            Action::Keys,
            Action::CloseDossier,
            Action::FixAll,
            Action::Clipboard(express::Action::Mask),
            Action::Clipboard(express::Action::Restore),
            Action::GlobalHotkeys(false),
        ] {
            assert!(find(a).is_some(), "{a:?} absente");
        }
        assert_eq!(
            find(Action::Undo).and_then(|e| e.shortcut.clone()),
            Some(shortcuts::UNDO.label())
        );
        // Plus de raccourci pour aller à une étape : les étapes se cliquent.
        assert!(
            Step::ALL
                .iter()
                .all(|s| find(Action::GoTo(*s)).is_some_and(|e| e.shortcut.is_none()))
        );
        assert_eq!(
            find(Action::Redo).and_then(|e| e.shortcut.clone()),
            Some(shortcuts::REDO_ALT.label())
        );
        // Ctrl+V : un texte devient un document, ou la réponse de l'IA.
        for a in [Action::PasteText, Action::PasteResponse] {
            assert_eq!(
                find(a).and_then(|e| e.shortcut.clone()),
                Some(shortcuts::PASTE.label())
            );
        }
        assert!(list.iter().all(|e| !e.label.contains("anonyme")));
        assert_eq!(
            find(Action::Clipboard(express::Action::Mask)).and_then(|e| e.shortcut.clone()),
            Some(hotkeys::MASK.label())
        );
    }

    #[test]
    fn clipboard_actions_and_global_hotkeys_setting() {
        let mut c = ctx();
        let list = entries(&c);
        let get = |l: &[Entry], a: Action| l.iter().find(|e| e.action == a).cloned();
        assert_eq!(
            labels(&list, "presse papiers masquer")[0],
            "Masquer le presse-papiers"
        );
        assert_eq!(
            get(&list, Action::Clipboard(express::Action::Restore)).and_then(|e| e.blocker),
            Some(NO_OPEN_KEY)
        );
        assert!(
            get(&list, Action::GlobalHotkeys(false))
                .is_some_and(|e| e.label.starts_with("Désactiver") && e.enabled())
        );
        // Désactivés : l'action reste, sans raccourci affiché ; on peut les réactiver.
        c.global_hotkeys = false;
        c.key_open = true;
        let list = entries(&c);
        let mask = get(&list, Action::Clipboard(express::Action::Mask));
        assert!(mask.is_some_and(|e| e.shortcut.is_none() && e.enabled()));
        assert!(
            get(&list, Action::Clipboard(express::Action::Restore)).is_some_and(|e| e.enabled())
        );
        assert!(
            get(&list, Action::GlobalHotkeys(true)).is_some_and(|e| e.label.starts_with("Activer"))
        );
        assert_eq!(
            labels(&list, "raccourcis globaux")[0],
            "Activer les raccourcis globaux du presse-papiers"
        );
        // Interdits par l'organisation : l'action dit pourquoi.
        c.hotkeys_fixed = true;
        let list = entries(&c);
        assert_eq!(
            get(&list, Action::GlobalHotkeys(true)).and_then(|e| e.blocker),
            Some(HOTKEYS_FIXED)
        );
    }

    #[test]
    fn my_keys_are_in_the_palette() {
        let list = entries(&ctx());
        assert_eq!(labels(&list, "mes clés"), ["Voir mes clés de restauration"]);
        assert_eq!(
            labels(&list, "échéance")[0],
            "Voir mes clés de restauration"
        );
    }

    #[test]
    fn disabled_actions_say_why() {
        let list = entries(&ctx());
        let get = |a: Action| list.iter().find(|e| e.action == a).cloned();
        assert_eq!(
            get(Action::Redo).and_then(|e| e.blocker),
            Some(NOTHING_TO_REDO)
        );
        assert!(get(Action::Undo).is_some_and(|e| e.enabled()));
        assert_eq!(
            get(Action::GoTo(Step::Response)).and_then(|e| e.blocker),
            Some(super::super::workspace::NO_KEY_YET)
        );
        assert!(get(Action::SetGoal(Goal::Mask)).is_some_and(|e| !e.enabled()));
        assert!(get(Action::SetGoal(Goal::Anonymize)).is_some_and(|e| e.enabled()));
    }

    #[test]
    fn close_dossier_needs_an_open_dossier() {
        let get = |c: &Context| {
            entries(c)
                .into_iter()
                .find(|e| e.action == Action::CloseDossier)
                .unwrap()
        };
        let open = get(&ctx());
        assert_eq!(open.label, "Fermer le dossier");
        assert!(open.enabled());
        let mut empty = ctx();
        empty.facts = FolderFacts::default();
        assert_eq!(get(&empty).blocker, Some(NO_DOSSIER));
        let mut busy = ctx();
        busy.facts.busy = true;
        assert_eq!(get(&busy).blocker, Some(super::super::workspace::BUSY));
        // L'ancien libellé a disparu de la palette.
        assert!(entries(&ctx()).iter().all(|e| !e.label.contains("session")));
    }

    #[test]
    fn arrows_wrap_and_enter_runs_the_chosen_line() {
        let list = entries(&ctx());
        let mut p = PaletteState::default();
        p.open();
        p.query = "étape".into();
        p.query_changed();
        let n = filter(&list, &p.query).len();
        assert!(n >= 4);
        assert_eq!(p.chosen(&list), Some(Ok(Action::GoTo(Step::Verify))));
        p.move_by(1, n);
        assert_eq!(p.chosen(&list), Some(Ok(Action::GoTo(Step::Bilan))));
        p.move_by(-2, n);
        assert_eq!(
            p.selected,
            n - 1,
            "flèche haut sur la première : la dernière"
        );
        p.move_by(1, n);
        assert_eq!(p.selected, 0);
        // Ligne impossible : la raison, pas l'action.
        p.query = "étape réponse".into();
        p.query_changed();
        assert_eq!(
            p.chosen(&list),
            Some(Err(super::super::workspace::NO_KEY_YET))
        );
        p.query = "introuvable".into();
        assert_eq!(p.chosen(&list), None);
        p.toggle();
        assert!(!p.open && p.query.is_empty());
    }
}
