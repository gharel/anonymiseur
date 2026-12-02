//! « Mes clés » : les clés de restauration du dossier des clés, leur
//! échéance de conservation quand leur phrase est dans le trousseau, leur
//! destruction confirmée. Sans egui.
//!
//! L'échéance est dans la partie chiffrée de la clé (`anon_vault::keys`) :
//! elle n'est lue qu'à l'ouverture du panneau, sur un fil à part, jamais au
//! démarrage. Au démarrage, une vérification paresseuse, au plus une fois par
//! jour, compte seulement les clés échues pour le rappel de l'accueil.

use crate::ui::state::toasts::count_label;
use anon_vault::keys::{Deadline, KeyFile};
use std::path::{Path, PathBuf};

/// Titre du panneau et lien de l'accueil.
pub const KEYS_TITLE: &str = "Mes clés de restauration";
/// Lien de la ligne de rappel de l'accueil.
pub const SEE_KEYS: &str = "Voir mes clés";
/// Échéance d'une clé dont la phrase n'est pas retenue.
pub const DEADLINE_HIDDEN: &str = "Échéance : ouvrez la clé pour la voir";

/// Une clé du panneau.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyRow {
    pub file: KeyFile,
    /// `None` : échéance en cours de lecture.
    pub deadline: Option<Deadline>,
}

/// État du panneau « Mes clés ».
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct KeysState {
    pub open: bool,
    /// Dossier listé.
    pub dir: Option<PathBuf>,
    pub rows: Vec<KeyRow>,
    /// Lecture des échéances en cours (fil à part).
    pub loading: bool,
    /// Clé dont la destruction attend sa confirmation.
    pub confirm: Option<PathBuf>,
}

impl KeysState {
    /// Ouvre le panneau sur `dir` : la liste des clés, et pour chacune, si sa
    /// phrase est retenue (`remembered`), une échéance à lire. Renvoie les
    /// chemins dont l'échéance est à lire sur le fil à part.
    pub fn open_on(
        &mut self,
        dir: Option<PathBuf>,
        keys: Vec<KeyFile>,
        remembered: impl Fn(&Path) -> bool,
    ) -> Vec<PathBuf> {
        self.open = true;
        self.confirm = None;
        self.dir = dir;
        let mut to_read = Vec::new();
        self.rows = keys
            .into_iter()
            .map(|file| {
                let deadline = if remembered(&file.path) {
                    to_read.push(file.path.clone());
                    None
                } else {
                    Some(Deadline::NotRemembered)
                };
                KeyRow { file, deadline }
            })
            .collect();
        self.loading = !to_read.is_empty();
        to_read
    }

    /// Échéances lues sur le fil à part.
    pub fn deadlines_read(&mut self, read: Vec<(PathBuf, Deadline)>) {
        for (path, d) in read {
            if let Some(row) = self.rows.iter_mut().find(|r| r.file.path == path) {
                row.deadline = Some(d);
            }
        }
        for row in &mut self.rows {
            if row.deadline.is_none() {
                row.deadline = Some(Deadline::Unreadable);
            }
        }
        self.loading = false;
    }

    /// Clés échues à la date `today`, parmi celles dont l'échéance est lue.
    pub fn expired(&self, today: &str) -> usize {
        self.rows
            .iter()
            .filter(|r| r.deadline.as_ref().is_some_and(|d| d.is_past(today)))
            .count()
    }

    /// La clé `path` a été détruite : elle quitte la liste.
    pub fn removed(&mut self, path: &Path) {
        self.rows.retain(|r| r.file.path != path);
        if self.confirm.as_deref() == Some(path) {
            self.confirm = None;
        }
    }

    pub fn close(&mut self) {
        self.open = false;
        self.confirm = None;
    }
}

/// `AAAA-MM-JJ` → `JJ/MM/AAAA`.
fn french(date: &str) -> String {
    crate::ui::screens::send::french_date(date)
}

/// Taille lisible : « 812 octets », « 2 Ko », « 1,4 Mo ».
pub fn size_label(bytes: u64) -> String {
    const KIB: u64 = 1024;
    const MIB: u64 = 1024 * 1024;
    if bytes < KIB {
        format!("{bytes} octets")
    } else if bytes < MIB {
        format!("{} Ko", bytes.div_ceil(KIB))
    } else {
        let tenths = bytes.saturating_mul(10) / MIB;
        format!("{},{} Mo", tenths / 10, tenths % 10)
    }
}

/// Ligne d'échéance d'une clé.
pub fn deadline_label(deadline: Option<&Deadline>, today: &str) -> String {
    match deadline {
        None => "Échéance : lecture en cours…".to_owned(),
        Some(Deadline::NotRemembered) => DEADLINE_HIDDEN.to_owned(),
        Some(Deadline::Unreadable) => {
            "Échéance : illisible avec la phrase retenue sur cet ordinateur".to_owned()
        }
        Some(Deadline::Known(None)) => "Échéance : aucune".to_owned(),
        Some(d @ Deadline::Known(Some(until))) => {
            if d.is_past(today) {
                format!("Durée de conservation dépassée depuis le {}", french(until))
            } else {
                format!("Échéance : {}", french(until))
            }
        }
    }
}

/// Détails d'une clé : date de modification, taille, échéance.
pub fn details(row: &KeyRow, today: &str) -> String {
    let modified = row
        .file
        .modified
        .as_deref()
        .map(|d| format!("Modifiée le {} · ", french(d)))
        .unwrap_or_default();
    format!(
        "{modified}{} · {}",
        size_label(row.file.size),
        deadline_label(row.deadline.as_ref(), today)
    )
}

/// Ligne de rappel de l'accueil : « 2 clés ont dépassé leur durée de
/// conservation. ».
pub fn expired_line(n: usize) -> Option<String> {
    match n {
        0 => None,
        1 => Some("1 clé a dépassé sa durée de conservation.".to_owned()),
        n => Some(format!(
            "{} ont dépassé leur durée de conservation.",
            count_label(n, "clé", "clés")
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str) -> KeyFile {
        KeyFile {
            path: PathBuf::from("C:/Cles").join(name),
            name: name.to_owned(),
            modified: Some("2026-11-16".into()),
            size: 2_300,
        }
    }

    #[test]
    fn deadlines_are_read_only_for_remembered_keys() {
        let mut s = KeysState::default();
        let to_read = s.open_on(
            Some(PathBuf::from("C:/Cles")),
            vec![file("a.anonmap"), file("b.anonmap")],
            |p| p.ends_with("a.anonmap"),
        );
        assert!(s.open && s.loading);
        assert_eq!(to_read, vec![PathBuf::from("C:/Cles/a.anonmap")]);
        assert_eq!(s.rows.first().and_then(|r| r.deadline.clone()), None);
        assert_eq!(
            s.rows.get(1).and_then(|r| r.deadline.clone()),
            Some(Deadline::NotRemembered)
        );
        s.deadlines_read(vec![(
            PathBuf::from("C:/Cles/a.anonmap"),
            Deadline::Known(Some("2026-01-01".into())),
        )]);
        assert!(!s.loading);
        assert_eq!(s.expired("2026-12-02"), 1);
        assert_eq!(s.expired("2025-12-02"), 0);
        s.confirm = Some(PathBuf::from("C:/Cles/a.anonmap"));
        s.removed(Path::new("C:/Cles/a.anonmap"));
        assert_eq!(s.rows.len(), 1);
        assert_eq!(s.confirm, None);
    }

    #[test]
    fn labels() {
        assert_eq!(size_label(812), "812 octets");
        assert_eq!(size_label(2_300), "3 Ko");
        assert_eq!(size_label(1_572_864), "1,5 Mo");
        let today = "2026-12-02";
        assert_eq!(
            deadline_label(Some(&Deadline::NotRemembered), today),
            "Échéance : ouvrez la clé pour la voir"
        );
        assert_eq!(
            deadline_label(Some(&Deadline::Known(Some("2027-11-16".into()))), today),
            "Échéance : 16/11/2027"
        );
        assert_eq!(
            deadline_label(Some(&Deadline::Known(Some("2026-11-16".into()))), today),
            "Durée de conservation dépassée depuis le 16/11/2026"
        );
        let row = KeyRow {
            file: file("a.anonmap"),
            deadline: Some(Deadline::Known(None)),
        };
        assert_eq!(
            details(&row, today),
            "Modifiée le 16/11/2026 · 3 Ko · Échéance : aucune"
        );
        assert_eq!(expired_line(0), None);
        assert_eq!(
            expired_line(1).as_deref(),
            Some("1 clé a dépassé sa durée de conservation.")
        );
        assert_eq!(
            expired_line(2).as_deref(),
            Some("2 clés ont dépassé leur durée de conservation.")
        );
    }
}
