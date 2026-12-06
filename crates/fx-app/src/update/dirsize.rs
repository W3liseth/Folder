//! Taille des dossiers sélectionnés (barre d'état) : mesure relancée quand la sélection du
//! volet actif change, résultats d'une mesure remplacée ignorés.

use std::path::PathBuf;

use fx_core::CancelToken;

use crate::effect::Effect;
use crate::history::Location;
use crate::state::{AppState, path_of};

/// Après chaque message : si la sélection du volet actif a changé, relance la mesure de ses
/// dossiers (ou l'arrête s'il n'y en a plus). Le bitset n'est parcouru qu'à un changement.
pub(super) fn sync(state: &mut AppState, fx: &mut Vec<Effect>) {
    let pane = state.pane();
    let column = if pane.layout == fx_store::Layout::Columns {
        pane.active_column
    } else {
        0
    };
    let seen = (
        pane.id.0,
        column,
        pane.active_listing().map_or(0, |(_, s)| s.revision()),
        pane.nav.serial,
    );
    if state.dirs_size.seen == seen {
        return;
    }
    let id = pane.id;
    let dirs = selected_dirs(state);
    let d = &mut state.dirs_size;
    d.seen = seen;
    if d.pane == Some(id) && d.dirs == dirs {
        return;
    }
    if let Some(c) = d.cancel.take() {
        c.cancel();
    }
    d.pane = Some(id);
    d.bytes = 0;
    d.done = dirs.is_empty();
    d.dirs = dirs;
    if d.dirs.is_empty() {
        return;
    }
    d.serial += 1;
    let cancel = CancelToken::new();
    d.cancel = Some(cancel.clone());
    fx.push(Effect::MeasureDirs {
        serial: d.serial,
        dirs: d.dirs.clone(),
        cancel,
    });
}

/// Dossiers réels sélectionnés dans le volet actif. Pas sur les pages où un dossier n'est pas
/// un dossier ordinaire : lecteurs (Ce PC), corbeille, réseau.
fn selected_dirs(state: &AppState) -> Vec<PathBuf> {
    let pane = state.pane();
    if !matches!(
        pane.location(),
        Location::Dir(_) | Location::Search { .. } | Location::Tag(_)
    ) {
        return Vec::new();
    }
    let Some((l, sel)) = pane.active_listing() else {
        return Vec::new();
    };
    if sel.is_empty() {
        return Vec::new();
    }
    l.visible_ids()
        .iter()
        .filter(|&&id| sel.contains(id) && l.view(id).meta.is_dir())
        .map(|&id| path_of(l, id))
        .collect()
}

/// Résultat (partiel ou final) d'une mesure.
pub(super) fn measured(state: &mut AppState, serial: u64, bytes: u64, done: bool) -> Vec<Effect> {
    let d = &mut state.dirs_size;
    if serial == d.serial && !d.done {
        d.bytes = bytes;
        d.done = done;
        if done {
            d.cancel = None;
        }
    }
    vec![]
}
