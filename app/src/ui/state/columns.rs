//! « Décider par colonne » : les valeurs à décider trouvées dans une même
//! colonne de tableur, d'un même type (658 montants courts de la colonne
//! « Montant »), se décident d'un coup. La confirmation reste due : une valeur
//! est remplacée partout dans le dossier, pas seulement dans sa colonne. Chaque
//! décision groupée est une seule décision annulable. Sans egui.

use super::anonymize::{AnonymizeState, StateFilter, StateFilters, needs_confirmation};
use super::history::Action;
use super::review::VerifyMode;
use super::toasts::count_label;
use anon_core::{EntityKind, Session};
use std::collections::HashMap;
use std::sync::Arc;

/// Valeurs à décider au moins, d'un même type dans une même colonne, pour que
/// la colonne soit proposée à « Décider par colonne ».
pub const COLUMN_GROUP_MIN: usize = 5;

/// Une colonne de tableur et un type : clé d'un groupe et filtre « Voir le
/// détail » de la vue tableau.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct ColumnKey {
    pub kind: EntityKind,
    /// En-tête de la colonne (contenu utilisateur : affichage seulement).
    pub column: Arc<str>,
}

impl std::fmt::Debug for ColumnKey {
    /// Le type seulement : l'en-tête est du contenu utilisateur.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ColumnKey")
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}

/// Valeurs encore à décider d'un même type, trouvées dans une même colonne.
#[derive(Clone, PartialEq, Eq)]
pub struct ColumnGroup {
    pub key: ColumnKey,
    /// Valeurs à décider, dans l'ordre des lignes.
    pub ids: Vec<usize>,
}

impl std::fmt::Debug for ColumnGroup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ColumnGroup")
            .field("key", &self.key)
            .field("ids", &self.ids.len())
            .finish()
    }
}

/// Ligne d'un groupe : « 658 valeurs · colonne « Montant » » (le type est
/// montré à côté, par son badge).
pub fn group_line(group: &ColumnGroup) -> String {
    format!(
        "{} · colonne « {} »",
        count_label(group.ids.len(), "valeur", "valeurs"),
        group.key.column
    )
}

/// Notification après une décision groupée, avec « Annuler » : « 658 valeurs
/// de la colonne « Montant » masquées partout. ».
pub fn column_notice(n: usize, column: &str, mask: bool) -> String {
    let what = count_label(n, "valeur", "valeurs");
    let done = match (n == 1, mask) {
        (true, true) => "masquée partout",
        (false, true) => "masquées partout",
        (true, false) => "laissée visible partout",
        (false, false) => "laissées visibles partout",
    };
    format!("{what} de la colonne « {column} » {done}.")
}

impl AnonymizeState {
    /// Groupes de « Décider par colonne » : valeurs encore à décider, par type
    /// et par colonne (voir `Candidate::column`), d'au moins
    /// [`COLUMN_GROUP_MIN`] valeurs. Les plus nombreux d'abord ; à égalité,
    /// dans l'ordre où la colonne apparaît.
    pub fn column_groups(&self) -> Vec<ColumnGroup> {
        let mut index: HashMap<(EntityKind, &str), usize> = HashMap::new();
        let mut groups: Vec<ColumnGroup> = Vec::new();
        for c in self.candidates() {
            let Some(column) = c.column.as_ref() else {
                continue;
            };
            if self.decided.contains(&c.id) || !needs_confirmation(c) {
                continue;
            }
            let at = *index.entry((c.kind, column)).or_insert_with(|| {
                groups.push(ColumnGroup {
                    key: ColumnKey {
                        kind: c.kind,
                        column: Arc::clone(column),
                    },
                    ids: Vec::new(),
                });
                groups.len() - 1
            });
            if let Some(g) = groups.get_mut(at) {
                g.ids.push(c.id);
            }
        }
        groups.retain(|g| g.ids.len() >= COLUMN_GROUP_MIN);
        // Tri stable : à égalité, l'ordre de première rencontre est gardé.
        groups.sort_by_key(|g| std::cmp::Reverse(g.ids.len()));
        groups
    }

    /// Valeurs encore à décider du groupe `key`, quelle que soit leur taille.
    fn column_undecided(&self, key: &ColumnKey) -> Vec<usize> {
        self.candidates()
            .iter()
            .filter(|c| {
                c.kind == key.kind
                    && c.column.as_deref() == Some(&*key.column)
                    && !self.decided.contains(&c.id)
                    && needs_confirmation(c)
            })
            .map(|c| c.id)
            .collect()
    }

    /// « Masquer toute la colonne » (`mask`) ou « Laisser visible » : chaque
    /// valeur encore à décider du groupe est masquée (ou laissée visible) dans
    /// tout le dossier et tranchée, en une seule décision annulable. Renvoie
    /// le nombre de valeurs tranchées (0 : rien à faire, aucune décision).
    pub fn decide_column(&mut self, key: &ColumnKey, mask: bool, session: &Session) -> usize {
        let ids = self.column_undecided(key);
        if ids.is_empty() {
            return 0;
        }
        self.checkpoint(if mask {
            Action::MaskColumn
        } else {
            Action::KeepColumn
        });
        self.decided.extend(ids.iter().copied());
        let changed: Vec<usize> = ids
            .iter()
            .copied()
            .filter(|id| self.candidate(*id).is_some_and(|c| c.selected != mask))
            .collect();
        if let Some(a) = self.analysis.as_mut() {
            for id in &changed {
                a.set_selected(*id, mask);
            }
        }
        if !changed.is_empty() {
            self.refresh_preview_values(session, &changed);
        }
        if let Some(current) = self.review.current
            && ids.contains(&current)
        {
            self.advance_after(current);
        }
        if self.focus_value.is_some_and(|f| ids.contains(&f)) {
            self.focus_value = None;
        }
        ids.len()
    }

    /// « Voir le détail » : la vue tableau ne montre plus que les valeurs à
    /// décider du groupe (la recherche et le filtre de famille sont levés).
    pub fn show_column(&mut self, key: &ColumnKey) {
        self.search.clear();
        self.family_filter.clear();
        self.state_filter = StateFilters::only(StateFilter::Pending);
        self.column_filter = Some(key.clone());
        self.focus_value = None;
        if self.review.mode != VerifyMode::Table {
            self.choose_mode(VerifyMode::Table);
        }
    }

    /// Lève le filtre de colonne de la vue tableau.
    pub fn clear_column_filter(&mut self) {
        if self.column_filter.take().is_some() {
            self.focus_value = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::state::anonymize::tests::engine;
    use anon_engine::{InputFile, NoProgress};
    use std::path::PathBuf;

    /// Classeur fictif : une colonne « Montant » de montants courts (à
    /// décider), une colonne « Ville » et une note hors tableau.
    fn sales() -> (AnonymizeState, Session) {
        let mut csv = String::from("Client;Email;Montant\n");
        let clients = [
            "Garnier",
            "Kaloï",
            "Wamytan",
            "Lefèvre",
            "Tavernier",
            "Ounei",
            "Boiron",
        ];
        for (i, name) in clients.iter().enumerate() {
            csv.push_str(&format!("{name};client{i}@example.com;{}\n", 12 + i * 9));
        }
        let mut s = AnonymizeState::default();
        s.add_files(
            [crate::ui::state::files::FileEntry::new(
                PathBuf::from("C:/dossier/ventes.csv"),
                Some(10),
            )],
            &["csv"],
        );
        assert!(s.begin_analysis().is_ok());
        let input = InputFile::new("ventes.csv", csv.into_bytes());
        let session = Session::new();
        let analysis = engine().analyze(
            std::slice::from_ref(&input),
            &s.analyze_options(),
            &session,
            &NoProgress,
        );
        assert!(s.analysis_done(vec![input], Vec::new(), analysis, &session));
        (s, session)
    }

    /// Clé du groupe des montants, après avoir vérifié qu'il est proposé.
    fn amounts(s: &AnonymizeState) -> ColumnKey {
        let key = ColumnKey {
            kind: EntityKind::Montant,
            column: Arc::from("Montant"),
        };
        assert!(
            s.column_groups().iter().any(|g| g.key == key),
            "{:?}",
            s.column_groups()
        );
        key
    }

    #[test]
    fn undecided_values_are_grouped_by_kind_and_column() {
        let (s, _) = sales();
        let groups = s.column_groups();
        assert_eq!(groups.len(), 1, "{groups:?}");
        let g = &groups[0];
        assert_eq!(g.key.kind, EntityKind::Montant);
        assert_eq!(&*g.key.column, "Montant");
        assert_eq!(g.ids.len(), 7);
        assert!(g.ids.iter().all(|id| s.is_undecided(*id)));
        assert_eq!(group_line(g), "7 valeurs · colonne « Montant »");
        // Les emails, sûrs, ne sont pas à décider : aucun groupe.
        assert!(groups.iter().all(|g| g.key.kind != EntityKind::Email));
        // L'en-tête n'apparaît pas dans `Debug`.
        assert!(!format!("{groups:?}").contains("\"Montant\""));
    }

    #[test]
    fn a_small_group_is_not_proposed() {
        let (mut s, session) = sales();
        let key = amounts(&s);
        let ids = s.column_groups()[0].ids.clone();
        // Trois valeurs tranchées une à une : il en reste 4, sous le seuil.
        for id in &ids[..3] {
            assert!(s.decide(*id, true, &session));
        }
        assert_eq!(ids.len() - 3, COLUMN_GROUP_MIN - 1);
        assert!(s.column_groups().is_empty());
        // La décision groupée vaut encore pour les valeurs restantes.
        assert_eq!(s.decide_column(&key, true, &session), 4);
    }

    #[test]
    fn masking_the_whole_column_is_one_undoable_decision() {
        let (mut s, session) = sales();
        let key = amounts(&s);
        let ids = s.column_groups()[0].ids.clone();
        let before: Vec<bool> = ids
            .iter()
            .map(|id| s.candidate(*id).is_some_and(|c| c.selected))
            .collect();
        let pending = s.undecided_count();
        let rev = s.revision;
        assert_eq!(s.decide_column(&key, true, &session), ids.len());
        assert_ne!(s.revision, rev, "une décision");
        assert!(ids.iter().all(|id| !s.is_undecided(*id)));
        assert!(
            ids.iter()
                .all(|id| s.candidate(*id).is_some_and(|c| c.selected))
        );
        assert_eq!(s.undecided_count(), pending - ids.len());
        assert!(s.column_groups().is_empty());
        assert_eq!(s.decide_column(&key, true, &session), 0, "plus rien");
        // Une seule annulation rétablit tout le groupe.
        assert_eq!(s.undo(engine(), &session), Some(Action::MaskColumn));
        assert!(ids.iter().all(|id| s.is_undecided(*id)));
        let after: Vec<bool> = ids
            .iter()
            .map(|id| s.candidate(*id).is_some_and(|c| c.selected))
            .collect();
        assert_eq!(after, before);
        assert_eq!(s.column_groups().len(), 1);
        assert_eq!(s.redo(engine(), &session), Some(Action::MaskColumn));
        assert!(
            ids.iter()
                .all(|id| s.candidate(*id).is_some_and(|c| c.selected))
        );
    }

    #[test]
    fn leaving_the_whole_column_visible_is_one_undoable_decision() {
        let (mut s, session) = sales();
        let key = amounts(&s);
        let ids = s.column_groups()[0].ids.clone();
        // La valeur courante de la file fait partie du groupe : elle passe à
        // la suivante à décider hors du groupe, s'il y en a une.
        s.sync_review(&session);
        s.review.current = ids.first().copied();
        assert_eq!(s.decide_column(&key, false, &session), ids.len());
        assert!(ids.iter().all(|id| !s.is_undecided(*id)));
        assert!(
            ids.iter()
                .all(|id| s.candidate(*id).is_some_and(|c| !c.selected))
        );
        assert!(
            s.review
                .current
                .is_none_or(|c| !ids.contains(&c) && s.is_undecided(c)),
            "{:?}",
            s.review.current
        );
        assert_eq!(s.undo(engine(), &session), Some(Action::KeepColumn));
        assert!(ids.iter().all(|id| s.is_undecided(*id)));
        assert_eq!(s.history.next_undo(), None, "une seule décision");
    }

    #[test]
    fn showing_the_detail_filters_the_table_on_the_group() {
        let (mut s, _) = sales();
        let key = amounts(&s);
        let ids = s.column_groups()[0].ids.clone();
        s.search = "client".to_owned();
        s.review.mode = VerifyMode::Document;
        s.show_column(&key);
        assert_eq!(s.review.mode, VerifyMode::Table);
        assert_eq!(s.review.mode_chosen, Some(VerifyMode::Table));
        assert!(s.search.is_empty());
        let mut shown = s.visible();
        shown.sort_unstable();
        let mut want = ids.clone();
        want.sort_unstable();
        assert_eq!(shown, want);
        s.clear_column_filter();
        assert!(s.visible().len() > ids.len());
        s.show_column(&key);
        s.clear_all_filters();
        assert!(s.column_filter.is_none());
    }

    #[test]
    fn notices_and_lines() {
        assert_eq!(
            column_notice(658, "Montant", true),
            "658 valeurs de la colonne « Montant » masquées partout."
        );
        assert_eq!(
            column_notice(1, "Montant", false),
            "1 valeur de la colonne « Montant » laissée visible partout."
        );
        assert_eq!(
            column_notice(5, "Code", false),
            "5 valeurs de la colonne « Code » laissées visibles partout."
        );
    }
}
