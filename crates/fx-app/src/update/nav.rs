//! Navigation, onglets, sélection.

use std::path::{Path, PathBuf};
use std::time::Instant;

use fx_core::{CancelToken, DirSnapshot, SortDir, SortKey};
use fx_fs::EnumOptions;
use fx_store::{Layout, Session};

use crate::effect::{Effect, Persist, Target};
use crate::history::{History, Location};
use crate::state::{AppState, Column, ListingStatus, Pane, PaneId, PreviewState, path_of};

/// Nombre maximal d'onglets fermés mémorisés.
const MAX_CLOSED_TABS: usize = fx_store::MAX_CLOSED_TABS;

pub fn startup(
    state: &mut AppState,
    start: Option<PathBuf>,
    session: Option<Session>,
    start_in_new_tab: bool,
) -> Vec<Effect> {
    let mut fx = vec![
        Effect::LoadDrives,
        Effect::LoadKnownFolders,
        Effect::LoadRecent,
        Effect::LoadWsl,
        Effect::CheckClipboard,
        Effect::Persist(Persist::LoadOps),
        Effect::Persist(Persist::LoadClosedTabs),
    ];
    if state.settings.win_e_opens_folder {
        fx.push(Effect::EnsureWinE);
    }
    if state.settings.default_file_manager {
        fx.push(Effect::DefaultFileManager(true));
    }
    if !state.tags.is_empty() {
        fx.push(Effect::CheckTagged(state.tags.paths()));
    }
    // Un dossier ouvert par une autre application (folder fermé) n'empêche pas la session
    // de revenir : il s'y ajoute en dernier onglet, comme quand une fenêtre est ouverte.
    let restore = session.filter(|s| {
        state.settings.restore_session
            && !s.tabs.is_empty()
            && (start.is_none() || start_in_new_tab)
    });
    match restore {
        Some(sess) => {
            fx.extend(restore_session(state, &sess));
            if let Some(dir) = start {
                fx.extend(open_tab(state, Location::from_path(dir)));
            }
        }
        None => {
            let id = state.pane().id;
            // Accueil, Corbeille, Réseau… aussi (nouvelle fenêtre, onglet détaché).
            let loc = start.map_or(Location::Home, Location::from_path);
            fx.extend(load(state, id, loc, false));
        }
    }
    fx
}

/// Remplace les onglets par ceux de la session et charge tous leurs volets (les onglets
/// inactifs aussi : bascule instantanée).
fn restore_session(state: &mut AppState, sess: &Session) -> Vec<Effect> {
    state.tabs.clear();
    for t in &sess.tabs {
        let loc = t
            .left
            .path
            .clone()
            .map_or(Location::Home, Location::from_path);
        let mut tab = state.new_tab(loc.clone());
        tab.panes[0].layout = t.left.layout;
        tab.panes[0].grid_size = t.left.grid_size.map(super::clamp_grid_size);
        tab.panes[0].history = History::restored(loc, &t.left.back, &t.left.forward);
        let others = t.right.iter().chain(&t.more);
        for r in others.take(fx_commands::MAX_PANES - 1) {
            let loc = r.path.clone().map_or(Location::Home, Location::from_path);
            let mut p = state.new_pane(loc.clone());
            p.layout = r.layout;
            p.grid_size = r.grid_size.map(super::clamp_grid_size);
            p.history = History::restored(loc, &r.back, &r.forward);
            tab.panes.push(p);
        }
        tab.sync_scroll = t.sync_scroll && tab.is_multi();
        state.tabs.push(tab);
    }
    state.active_tab = sess.active.min(state.tabs.len() - 1);
    let panes: Vec<(PaneId, Location)> = state
        .tabs
        .iter()
        .flat_map(|t| &t.panes)
        .map(|p| (p.id, p.location().clone()))
        .collect();
    let mut fx = Vec::new();
    for (id, loc) in panes {
        fx.extend(load(state, id, loc, false));
    }
    fx
}

/// Charge `loc` dans le volet `pane_id` en annulant le chargement précédent.
pub fn load(
    state: &mut AppState,
    pane_id: PaneId,
    loc: Location,
    push_history: bool,
) -> Vec<Effect> {
    // Ouvrir un dossier depuis une analyse de l'espace y reste (sous sa racine).
    let loc = if push_history {
        super::disk::redirect(state, pane_id, loc)
    } else {
        loc
    };
    load_with(state, pane_id, loc, push_history, None)
}

/// Charge l'emplacement sur lequel l'historique vient de se déplacer (Précédent, Suivant) :
/// l'historique désigne déjà `loc`, la navigation est marquée explicitement (animation).
pub fn load_from_history(
    state: &mut AppState,
    pane_id: PaneId,
    loc: Location,
    kind: crate::state::NavKind,
) -> Vec<Effect> {
    load_with(state, pane_id, loc, false, Some(kind))
}

fn load_with(
    state: &mut AppState,
    pane_id: PaneId,
    loc: Location,
    push_history: bool,
    moved: Option<crate::state::NavKind>,
) -> Vec<Effect> {
    let generation = state.next_id();
    let sort = state.sort_for(&loc);
    let prefs_layout = loc
        .dir()
        .filter(|_| matches!(loc, Location::Dir(_)))
        .and_then(|d| state.folder_prefs.get(&d.to_string_lossy().to_lowercase()))
        .map(|p| p.layout);
    let default_layout = state.settings.default_layout;
    let show_hidden = state.settings.show_hidden;
    let tagged = match &loc {
        Location::Tag(t) => state.tags.paths_with(*t),
        _ => Vec::new(),
    };
    // Analyse de l'espace : lancée au besoin ; la liste attend qu'elle soit terminée.
    let mut fx = Vec::new();
    let disk_ready = match &loc {
        Location::DiskUsage { root, .. } => {
            fx.extend(super::disk::ensure_scan(state, root));
            super::disk::scan_of(state, root).is_some_and(|s| s.tree.is_some())
        }
        _ => false,
    };
    if state.renaming.is_some_and(|r| r.pane == pane_id) {
        state.renaming = None;
    }
    if loc == Location::Network(None) {
        state.network_found.clear();
    }
    let Some(pane) = state.find_pane_mut(pane_id) else {
        return vec![];
    };
    if let Some(c) = pane.cancel.take() {
        c.cancel();
    }
    // Précédent/Suivant : l'historique a déjà changé d'emplacement (`moved`).
    let changed_dir = moved.is_some() || pane.location() != &loc;
    // Historique de navigation : chaque arrivée dans un dossier (pas une actualisation, ni
    // un onglet restauré, déjà sur son dossier).
    let visited = match &loc {
        Location::Dir(p) if changed_dir => Some(p.clone()),
        _ => None,
    };
    if push_history {
        pane.history.visit(loc.clone());
    } else {
        pane.history.replace(loc.clone());
    }
    if changed_dir {
        pane.nav = crate::state::NavMark {
            serial: generation,
            kind: match moved {
                Some(kind) => kind,
                None if push_history => crate::state::NavKind::Open,
                None => crate::state::NavKind::Other,
            },
        };
        pane.filter.clear();
        pane.columns.clear();
        pane.active_column = 0;
        pane.git_branch = None;
        if let Location::Dir(_) = loc {
            pane.layout = prefs_layout.unwrap_or(default_layout);
        }
    }
    pane.search_summary = None;
    pane.first_batch_after = None;
    pane.recycled.clear();
    pane.shell_items.clear();
    let key = pane.id.0;
    let cancel = CancelToken::new();
    match &loc {
        Location::DiskUsage { dir, .. } => {
            pane.layout = Layout::Details;
            fx.push(Effect::Unwatch { key });
            if disk_ready {
                // Contenu réel du dossier (tout, éléments masqués compris, avec leur taille
                // sur disque) ; les dossiers prennent la taille de l'analyse.
                pane.incoming = Some(DirSnapshot::new(dir.clone(), generation, sort));
                pane.status = ListingStatus::Loading {
                    started: Instant::now(),
                };
                pane.cancel = Some(cancel.clone());
                fx.push(Effect::Enumerate {
                    pane: pane_id,
                    generation,
                    path: dir.clone(),
                    options: EnumOptions {
                        show_hidden: true,
                        allocated: true,
                    },
                    cancel,
                    target: Target::Pane,
                });
            } else {
                // Analyse en cours : la vue montre son avancement.
                pane.listing = None;
                pane.incoming = None;
                pane.selection.clear();
                pane.status = ListingStatus::Idle;
            }
        }
        Location::Home => {
            pane.listing = None;
            pane.incoming = None;
            pane.selection.clear();
            pane.status = ListingStatus::Idle;
            fx.push(Effect::Unwatch { key });
            fx.push(Effect::LoadDrives);
            fx.push(Effect::LoadRecent);
        }
        Location::Collection(c) => {
            pane.listing = None;
            pane.incoming = None;
            pane.selection.clear();
            pane.status = ListingStatus::Idle;
            fx.push(Effect::Unwatch { key });
            if *c == crate::history::Collection::ThisPc {
                fx.push(Effect::LoadDrives);
            }
        }
        Location::Settings | Location::History => {
            pane.listing = None;
            pane.incoming = None;
            pane.selection.clear();
            pane.status = ListingStatus::Idle;
            fx.push(Effect::Unwatch { key });
            if matches!(loc, Location::History) {
                // Les autres fenêtres écrivent aussi dans l'historique.
                fx.push(Effect::Persist(Persist::LoadVisits));
            }
        }
        Location::Dir(path) => {
            pane.incoming = Some(DirSnapshot::new(path.clone(), generation, sort));
            pane.status = ListingStatus::Loading {
                started: Instant::now(),
            };
            pane.cancel = Some(cancel.clone());
            fx.push(Effect::Enumerate {
                pane: pane_id,
                generation,
                path: path.clone(),
                options: EnumOptions {
                    show_hidden,
                    ..EnumOptions::default()
                },
                cancel,
                target: Target::Pane,
            });
            fx.push(Effect::Watch {
                key,
                path: path.clone(),
            });
            fx.push(Effect::DetectGit {
                pane: pane_id,
                dir: path.clone(),
            });
        }
        Location::Search { root, query } => {
            let mut snap = DirSnapshot::new(root.clone(), generation, sort);
            snap.set_filter(None);
            pane.incoming = Some(snap);
            pane.status = ListingStatus::Loading {
                started: Instant::now(),
            };
            pane.cancel = Some(cancel.clone());
            pane.layout = Layout::Details;
            fx.push(Effect::Unwatch { key });
            fx.push(Effect::Search {
                pane: pane_id,
                generation,
                root: root.clone(),
                query: query.clone(),
                show_hidden,
                cancel,
            });
        }
        Location::RecycleBin => {
            pane.incoming = Some(DirSnapshot::new(PathBuf::new(), generation, sort));
            pane.status = ListingStatus::Loading {
                started: Instant::now(),
            };
            pane.layout = Layout::Details;
            fx.push(Effect::Unwatch { key });
            fx.push(Effect::LoadRecycleBin {
                pane: pane_id,
                generation,
            });
        }
        Location::Network(server) => {
            // Découverte parfois longue (plusieurs secondes) : pas d'ancienne liste affichée
            // sous le titre « Réseau » en attendant.
            pane.listing = None;
            pane.selection.clear();
            pane.incoming = Some(DirSnapshot::new(PathBuf::new(), generation, sort));
            pane.status = ListingStatus::Loading {
                started: Instant::now(),
            };
            fx.push(Effect::Unwatch { key });
            fx.push(Effect::LoadNetwork {
                pane: pane_id,
                generation,
                parsing: server
                    .clone()
                    .unwrap_or_else(|| crate::history::NETWORK_ID.to_owned()),
            });
        }
        Location::Tag(_) => {
            pane.incoming = Some(DirSnapshot::new(PathBuf::new(), generation, sort));
            pane.status = ListingStatus::Loading {
                started: Instant::now(),
            };
            pane.layout = Layout::Details;
            fx.push(Effect::Unwatch { key });
            // Éléments supprimés hors de folder depuis le démarrage : oubliés au passage.
            fx.push(Effect::CheckTagged(tagged.clone()));
            fx.push(Effect::ListPaths {
                pane: pane_id,
                generation,
                paths: tagged,
            });
        }
    }
    if let Some(path) = visited {
        let at = fx_win::time::now_filetime();
        state.visits.visit(&path, at);
        fx.push(Effect::Persist(Persist::Visit(fx_store::Visit {
            path,
            at,
        })));
    }
    fx
}

/// Ouvre l'historique de navigation dans un onglet : celui (ou le volet) qui le montre déjà
/// est activé et relu, sinon un nouvel onglet à la fin.
pub fn open_history(state: &mut AppState) -> Vec<Effect> {
    let shown = state.tabs.iter().enumerate().find_map(|(t, tab)| {
        tab.panes
            .iter()
            .position(|p| matches!(p.location(), Location::History))
            .map(|i| (t, i))
    });
    match shown {
        Some((t, i)) => {
            state.active_tab = t;
            state.tabs[t].active = i;
            let mut fx = after_selection(state);
            fx.push(Effect::Persist(Persist::LoadVisits));
            fx
        }
        None => open_tab(state, Location::History),
    }
}

/// Rouvre l'onglet fermé `i` (0 = le plus ancien).
pub fn reopen_closed_tab(state: &mut AppState, i: usize) -> Vec<Effect> {
    if i >= state.closed_tabs.len() {
        return vec![];
    }
    let loc = state.closed_tabs.remove(i);
    let saved = loc.history_path();
    let mut fx = match loc {
        Location::Settings => open_settings(state, false),
        loc => open_tab(state, loc),
    };
    if let Some(p) = saved {
        fx.push(Effect::Persist(Persist::ReopenedTab(p)));
    }
    fx
}

/// Onglets fermés lors des utilisations précédentes (et dans les autres fenêtres), lus au
/// démarrage. Ceux fermés depuis (déjà enregistrés aussi) ne sont pas doublés.
pub fn closed_tabs_loaded(state: &mut AppState, paths: Vec<PathBuf>) -> Vec<Effect> {
    if state.closed_tabs.is_empty() {
        state.closed_tabs = paths.into_iter().map(Location::from_path).collect();
        let excess = state.closed_tabs.len().saturating_sub(MAX_CLOSED_TABS);
        state.closed_tabs.drain(..excess);
    }
    vec![]
}

/// Retire des dossiers de l'historique de navigation.
pub fn forget_visits(state: &mut AppState, paths: &[PathBuf]) -> Vec<Effect> {
    let removed = state.visits.remove(paths);
    if removed.is_empty() {
        vec![]
    } else {
        vec![Effect::Persist(Persist::ForgetVisits(removed))]
    }
}

pub fn open_tab(state: &mut AppState, loc: Location) -> Vec<Effect> {
    let tab = state.new_tab(Location::Home);
    let pane = tab.panes[0].id;
    state.tabs.push(tab);
    state.active_tab = state.tabs.len() - 1;
    load(state, pane, loc, false)
}

pub fn close_tab(state: &mut AppState, i: usize) -> Vec<Effect> {
    if i >= state.tabs.len() {
        return vec![];
    }
    if state.tabs.len() == 1 {
        // Le dernier onglet revient à l'accueil plutôt que de fermer la fenêtre.
        let id = state.pane().id;
        return load(state, id, Location::Home, true);
    }
    let (tab, fx) = remove_tab(state, i);
    let loc = tab.active_pane().location();
    // L'historique a sa propre entrée dans le menu des onglets : pas de doublon.
    if *loc == Location::History {
        return fx;
    }
    state.closed_tabs.push(loc.clone());
    if state.closed_tabs.len() > MAX_CLOSED_TABS {
        state.closed_tabs.remove(0);
    }
    // Gardé d'une utilisation à l'autre (sauf recherches, étiquettes et analyses, qui
    // n'ont pas d'emplacement sauvegardable).
    let mut fx = fx;
    if let Some(p) = loc.history_path() {
        fx.push(Effect::Persist(Persist::ClosedTab(p)));
    }
    fx
}

/// Retire l'onglet `i` (il en reste au moins un autre) et arrête ses chargements.
fn remove_tab(state: &mut AppState, i: usize) -> (crate::state::Tab, Vec<Effect>) {
    let tab = state.tabs.remove(i);
    let mut fx = Vec::new();
    for p in &tab.panes {
        if let Some(c) = &p.cancel {
            c.cancel();
        }
        fx.push(Effect::Unwatch { key: p.id.0 });
    }
    if state.active_tab >= i && state.active_tab > 0 {
        state.active_tab -= 1;
    }
    (tab, fx)
}

/// Multiview : nouveau volet à droite des autres, sur le dossier du volet actif, qui prend le
/// focus. Sans effet au-delà de [`fx_commands::MAX_PANES`].
pub fn add_pane(state: &mut AppState) -> Vec<Effect> {
    if !state.tab().has_room(1) {
        return vec![];
    }
    // Paramètres et historique ne s'ouvrent qu'une fois : le nouveau volet part de l'accueil.
    let loc = match state.pane().location() {
        Location::Settings | Location::History => Location::Home,
        other => other.clone(),
    };
    let pane = state.new_pane(Location::Home);
    let id = pane.id;
    let tab = state.tab_mut();
    tab.panes.push(pane);
    tab.active = tab.panes.len() - 1;
    load(state, id, loc, false)
}

/// Ouvre les Paramètres dans un onglet : celui (ou le volet) qui les montre déjà est
/// activé, sinon un nouvel onglet à la fin. `notes` : sur les notes de version.
pub fn open_settings(state: &mut AppState, notes: bool) -> Vec<Effect> {
    state.requests.release_notes |= notes;
    let shown = state.tabs.iter().enumerate().find_map(|(t, tab)| {
        tab.panes
            .iter()
            .position(|p| matches!(p.location(), Location::Settings))
            .map(|i| (t, i))
    });
    match shown {
        Some((t, i)) => {
            state.active_tab = t;
            state.tabs[t].active = i;
            after_selection(state)
        }
        None => open_tab(state, Location::Settings),
    }
}

/// Multiview : échange le volet actif avec son voisin de gauche (ou de droite, `right`) ;
/// il garde le focus. Sans effet au bord.
pub fn move_pane(state: &mut AppState, right: bool) -> Vec<Effect> {
    let tab = state.tab_mut();
    let i = tab.active.min(tab.panes.len() - 1);
    let j = if right { i + 1 } else { i.wrapping_sub(1) };
    if j < tab.panes.len() {
        tab.panes.swap(i, j);
        tab.active = j;
    }
    vec![]
}

/// Ferme le volet `index` de l'onglet actif en multiview. Le focus passe au volet voisin
/// (celui de gauche, ou le nouveau premier) s'il était sur le volet fermé ; il reste sinon
/// sur le même volet. Seul, le dernier volet perd le défilement synchronisé.
pub fn close_pane(state: &mut AppState, index: usize) -> Vec<Effect> {
    let tab = state.tab_mut();
    if tab.panes.len() < 2 || index >= tab.panes.len() {
        return vec![];
    }
    let removed = tab.panes.remove(index);
    if tab.active > index || (tab.active == index && index > 0) {
        tab.active -= 1;
    }
    tab.active = tab.active.min(tab.panes.len() - 1);
    if !tab.is_multi() {
        tab.sync_scroll = false;
    }
    if let Some(c) = &removed.cancel {
        c.cancel();
    }
    forget_pane(state, removed.id);
    let mut fx = vec![Effect::Unwatch { key: removed.id.0 }];
    fx.extend(after_selection(state));
    fx
}

/// Défait le multiview sans rien fermer : chaque volet après le premier part dans son propre
/// onglet, juste après et dans l'ordre, avec son contenu et son historique (rien à
/// recharger). L'onglet qui garde le volet actif reste affiché.
pub fn separate_panes(state: &mut AppState) -> Vec<Effect> {
    if !state.tab().is_multi() {
        return vec![];
    }
    let ids: Vec<u64> = (1..state.tab().panes.len())
        .map(|_| state.next_id())
        .collect();
    let current = state.active_tab.min(state.tabs.len() - 1);
    let tab = state.tab_mut();
    let active = tab.active.min(tab.panes.len() - 1);
    let rest: Vec<_> = tab.panes.drain(1..).collect();
    tab.active = 0;
    tab.sync_scroll = false;
    for (k, (pane, id)) in rest.into_iter().zip(ids).enumerate() {
        state.tabs.insert(
            current + 1 + k,
            crate::state::Tab {
                id,
                panes: vec![pane],
                active: 0,
                sync_scroll: false,
            },
        );
    }
    state.active_tab = current + active;
    after_selection(state)
}

/// Intègre l'onglet `i` à l'onglet actif : ses volets s'ajoutent à droite, tels quels
/// (contenu, sélection, historique, surveillance), sans rechargement ; le premier prend le
/// focus. Refusé s'il en résulterait plus de [`fx_commands::MAX_PANES`] volets.
pub fn merge_tab_into_pane(state: &mut AppState, i: usize) -> Vec<Effect> {
    let current = state.active_tab.min(state.tabs.len() - 1);
    if i >= state.tabs.len() || i == current || !state.tab().has_room(state.tabs[i].panes.len()) {
        return vec![];
    }
    let merged = state.tabs.remove(i);
    state.active_tab = if i < current { current - 1 } else { current };
    let tab = state.tab_mut();
    tab.active = tab.panes.len();
    tab.panes.extend(merged.panes);
    state.renaming = None;
    after_selection(state)
}

/// Oublie ce qui visait un volet disparu (renommage, menu Git).
fn forget_pane(state: &mut AppState, id: PaneId) {
    if state.renaming.is_some_and(|r| r.pane == id) {
        state.renaming = None;
    }
    if state.git_menu.as_ref().is_some_and(|m| m.pane == id) {
        state.git_menu = None;
    }
}

/// Onglet parti dans une autre fenêtre : retiré (sans réouverture possible ici). Le
/// dernier onglet ne passe pas par là : sa fenêtre se ferme.
pub fn remove_moved_tab(state: &mut AppState, i: usize) -> Vec<Effect> {
    if i >= state.tabs.len() || state.tabs.len() == 1 {
        return vec![];
    }
    remove_tab(state, i).1
}

/// Onglet venu d'une autre fenêtre : nouvel onglet en `index` (borné), activé, avec
/// l'historique de son volet d'origine.
pub fn adopt_tab(
    state: &mut AppState,
    path: PathBuf,
    back: &[PathBuf],
    forward: &[PathBuf],
    index: usize,
) -> Vec<Effect> {
    let loc = Location::from_path(path);
    let mut tab = state.new_tab(loc.clone());
    tab.panes[0].history = History::restored(loc.clone(), back, forward);
    let pane = tab.panes[0].id;
    let index = index.min(state.tabs.len());
    state.tabs.insert(index, tab);
    state.active_tab = index;
    load(state, pane, loc, false)
}

/// Onglet lâché hors de la barre : il quitte cette fenêtre pour une nouvelle, ouverte sur
/// son emplacement. Le dernier onglet reste (la fenêtre serait vide).
pub fn detach_tab(state: &mut AppState, i: usize, rect: Option<[i32; 4]>) -> Vec<Effect> {
    if i >= state.tabs.len() || state.tabs.len() == 1 {
        return vec![];
    }
    let (tab, mut fx) = remove_tab(state, i);
    fx.push(Effect::NewWindow {
        start: Some(tab.active_pane().location().window_arg()),
        rect,
    });
    fx
}

/// Ouvre un chemin : navigation pour un dossier, application par défaut pour un fichier.
pub fn open_path(state: &mut AppState, path: PathBuf) -> Vec<Effect> {
    // Corbeille, Réseau, ordinateur du réseau : emplacements affichés dans fx.
    let loc = Location::from_path(path.clone());
    if !matches!(loc, Location::Dir(_)) {
        let id = state.pane().id;
        return load(state, id, loc, true);
    }
    let is_dir_hint = path.extension().is_none() && !path.to_string_lossy().ends_with(".lnk");
    if is_dir_hint && path.is_absolute() {
        let id = state.pane().id;
        // Le dossier est vérifié par l'énumération (emplacement indisponible sinon).
        return load(state, id, Location::Dir(path), true);
    }
    vec![Effect::Open(path)]
}

/// Saisie de la barre d'adresse. Un chemin absolu sans espace (le cas courant, collé ou
/// tapé) est ouvert tout de suite, sans passer par le thread shell ; le reste (chemin
/// relatif, chemin avec espaces, commande et arguments) y est résolu (`address::resolve`).
pub fn open_address(state: &mut AppState, text: &str) -> Vec<Effect> {
    let t = text.trim();
    // « Copier en tant que chemin » entoure le chemin de guillemets.
    let t = match t.strip_prefix('"').and_then(|r| r.strip_suffix('"')) {
        Some(inner) if !inner.contains('"') => inner,
        _ => t,
    };
    if t.is_empty() {
        return vec![];
    }
    let path = PathBuf::from(t);
    let special = !matches!(Location::from_path(path.clone()), Location::Dir(_));
    if special || (path.is_absolute() && !t.contains(char::is_whitespace)) {
        return open_path(state, path);
    }
    let pane = state.pane();
    vec![Effect::RunAddress {
        pane: pane.id,
        text: t.to_owned(),
        cwd: pane.working_dir().map(Path::to_path_buf),
    }]
}

/// Liste et sélection ciblées par un clic en colonne `column` (0 : liste principale).
fn column_parts(pane: &mut Pane, column: usize) -> Option<(&DirSnapshot, &mut fx_core::Selection)> {
    if column == 0 {
        Some((pane.listing.as_ref()?, &mut pane.selection))
    } else {
        let c = pane.columns.get_mut(column - 1)?;
        Some((c.listing.as_ref()?, &mut c.selection))
    }
}

pub fn click(state: &mut AppState, pane_id: PaneId, pos: usize, ctrl: bool, shift: bool) {
    let Some(p) = state.find_pane_mut(pane_id) else {
        return;
    };
    let column = if p.layout == Layout::Columns {
        p.active_column
    } else {
        0
    };
    let Some((l, sel)) = column_parts(p, column) else {
        return;
    };
    let Some(e) = l.at(pos) else {
        sel.clear();
        return;
    };
    if shift {
        let anchor = sel.anchor;
        let anchor_pos = anchor.and_then(|a| l.position_of(a)).unwrap_or(pos);
        if !ctrl {
            sel.clear();
        }
        for i in anchor_pos.min(pos)..=anchor_pos.max(pos) {
            if let Some(x) = l.at(i) {
                sel.set(x.id, true);
            }
        }
        sel.anchor = anchor.or(Some(e.id));
    } else if ctrl {
        sel.toggle(e.id);
    } else {
        sel.select_only(e.id);
    }
}

pub fn select_positions(state: &mut AppState, pane_id: PaneId, positions: &[usize], extend: bool) {
    let Some(p) = state.find_pane_mut(pane_id) else {
        return;
    };
    let column = if p.layout == Layout::Columns {
        p.active_column
    } else {
        0
    };
    let Some((l, sel)) = column_parts(p, column) else {
        return;
    };
    if !extend {
        sel.clear();
    }
    let mut last = None;
    for &pos in positions {
        if let Some(e) = l.at(pos) {
            sel.set(e.id, true);
            last = Some(e.id);
        }
    }
    if let Some(id) = last.filter(|_| sel.anchor.is_none() || !extend) {
        sel.anchor = Some(id);
    }
}

pub fn activate(state: &mut AppState, pane_id: PaneId, pos: usize) -> Vec<Effect> {
    let Some(p) = state.find_pane(pane_id) else {
        return vec![];
    };
    let column = if p.layout == Layout::Columns {
        p.active_column
    } else {
        0
    };
    let listing = if column == 0 {
        p.listing.as_ref()
    } else {
        p.columns.get(column - 1).and_then(|c| c.listing.as_ref())
    };
    let Some(l) = listing else { return vec![] };
    let Some(e) = l.at(pos) else { return vec![] };
    let path = path_of(l, e.id);
    match p.location() {
        // Ordinateur du réseau : ses partages.
        Location::Network(None) => {
            if let Some(parsing) = p.shell_items.get(&e.id) {
                return vec![Effect::OpenShellItem(parsing.clone())];
            }
            let server = path.to_string_lossy().into_owned();
            return load(state, pane_id, Location::Network(Some(server)), true);
        }
        // Corbeille : on parcourt un dossier supprimé ; un fichier montre ses propriétés
        // (comme l'Explorateur).
        Location::RecycleBin => {
            let Some(r) = p.recycled.get(&e.id).cloned() else {
                return vec![];
            };
            return if e.meta.is_dir() {
                load(state, pane_id, Location::Dir(r.item), true)
            } else {
                super::edit::open_properties(state, vec![r.item.clone()], Some(r))
            };
        }
        _ => {}
    }
    if e.meta.is_dir() {
        load(state, pane_id, Location::Dir(path), true)
    } else {
        vec![open_file(path, l.sort())]
    }
}

/// Extensions dont l'application par défaut sait parcourir le dossier (Photos, Lecteur
/// multimédia) quand on lui donne les fichiers voisins.
const MEDIA: &[&str] = &[
    "jpg", "jpeg", "jpe", "jfif", "png", "gif", "bmp", "dib", "tif", "tiff", "webp", "heic",
    "heif", "avif", "jxr", "wdp", "ico", "arw", "cr2", "cr3", "nef", "dng", "orf", "rw2", "raf",
    "mp4", "m4v", "mov", "wmv", "avi", "mkv", "webm", "3gp",
];

/// Ouvrir un fichier : avec ses voisins (ordre affiché) pour les images et vidéos.
pub(crate) fn open_file(path: PathBuf, sort: fx_core::SortSpec) -> Effect {
    let media = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| MEDIA.iter().any(|m| m.eq_ignore_ascii_case(e)));
    if media {
        Effect::OpenMedia { path, sort }
    } else {
        Effect::Open(path)
    }
}

/// Clic dans la vue Colonnes : sélectionne l'élément et, pour un dossier, ouvre une colonne.
pub fn column_click(
    state: &mut AppState,
    pane_id: PaneId,
    column: usize,
    pos: usize,
) -> Vec<Effect> {
    let generation = state.next_id();
    let show_hidden = state.settings.show_hidden;
    let Some(p) = state.find_pane_mut(pane_id) else {
        return vec![];
    };
    p.active_column = column;
    let Some((l, sel)) = column_parts(p, column) else {
        return vec![];
    };
    let Some(e) = l.at(pos) else { return vec![] };
    sel.select_only(e.id);
    let is_dir = e.meta.is_dir();
    let path = path_of(l, e.id);
    let sort = l.sort();
    p.columns.truncate(column);
    let mut fx = Vec::new();
    if is_dir {
        if let Some(c) = &p.cancel {
            c.cancel();
        }
        let cancel = CancelToken::new();
        p.cancel = Some(cancel.clone());
        p.columns.push(Column {
            path: path.clone(),
            listing: Some(DirSnapshot::new(path.clone(), generation, sort)),
            selection: fx_core::Selection::default(),
            generation,
        });
        fx.push(Effect::Enumerate {
            pane: pane_id,
            generation,
            path,
            options: EnumOptions {
                show_hidden,
                ..EnumOptions::default()
            },
            cancel,
            target: Target::Column,
        });
    }
    fx.extend(after_selection(state));
    fx
}

pub fn search(state: &mut AppState, pane_id: PaneId, query: String) -> Vec<Effect> {
    let query = query.trim().to_owned();
    let Some(p) = state.find_pane(pane_id) else {
        return vec![];
    };
    let root = match p.location() {
        Location::Dir(d) => d.clone(),
        Location::Search { root, .. } => root.clone(),
        _ => return vec![],
    };
    if query.is_empty() {
        return load(state, pane_id, Location::Dir(root), true);
    }
    // Une recherche affinée remplace la précédente dans l'historique.
    let refine = matches!(p.location(), Location::Search { .. });
    load(state, pane_id, Location::Search { root, query }, !refine)
}

/// Après un changement de sélection : met à jour le volet d'aperçu s'il est ouvert.
pub fn after_selection(state: &mut AppState) -> Vec<Effect> {
    if !state.settings.show_preview {
        return vec![];
    }
    let target = state.pane().selected_paths().into_iter().next();
    match target {
        Some(path) if state.preview.as_ref().is_none_or(|p| p.path != path) => {
            state.preview = Some(PreviewState {
                path: path.clone(),
                preview: None,
            });
            vec![Effect::LoadPreview(path)]
        }
        Some(_) => vec![],
        None => {
            state.preview = None;
            vec![]
        }
    }
}

/// Indicateur de tri d'une colonne pour l'en-tête du volet.
pub fn sort_indicator(pane: &Pane, key: SortKey) -> Option<SortDir> {
    let s = pane.listing.as_ref()?.sort();
    (s.key == key).then_some(s.dir)
}

/// Le chemin `p` est-il dans le dossier `dir` (directement) ?
pub(crate) fn is_child_of(p: &Path, dir: &Path) -> bool {
    p.parent()
        .is_some_and(|parent| parent.as_os_str().eq_ignore_ascii_case(dir.as_os_str()))
}
