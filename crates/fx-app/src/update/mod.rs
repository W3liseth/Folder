//! `update` : applique un message à l'état. **Pur** : aucune I/O ni appel système, < 1 ms.
//! Tout travail coûteux est renvoyé sous forme d'[`Effect`].

mod commands;
mod dirsize;
pub mod disk;
mod edit;
mod nav;
mod results;
pub(crate) mod upgrade;

use fx_core::{SortDir, SortKey, SortSpec};
use fx_store::{FolderPrefs, Layout};

use crate::effect::{Effect, Persist};
use crate::history::Location;
use crate::msg::Msg;
use crate::state::{AppState, PaneId, ToastKind, sort_key_id};

pub use edit::drop_copies;
pub use nav::sort_indicator;

pub fn update(state: &mut AppState, msg: Msg) -> Vec<Effect> {
    let mut fx = dispatch(state, msg);
    dirsize::sync(state, &mut fx);
    fx
}

fn dispatch(state: &mut AppState, msg: Msg) -> Vec<Effect> {
    match msg {
        Msg::Command(id) => commands::run(state, id),
        Msg::Startup {
            start,
            session,
            start_in_new_tab,
        } => nav::startup(state, start, session, start_in_new_tab),

        Msg::Navigate(loc) => {
            let id = state.pane().id;
            nav::load(state, id, loc, true)
        }
        Msg::NavigatePane(pane, loc) => nav::load(state, pane, loc, true),
        Msg::OpenInNewTab(loc) => nav::open_tab(state, loc),
        Msg::SelectTab(i) => {
            if i < state.tabs.len() {
                state.active_tab = i;
                state.renaming = None;
            }
            nav::after_selection(state)
        }
        Msg::CloseTab(i) => nav::close_tab(state, i),
        Msg::ReopenClosedTab(i) => nav::reopen_closed_tab(state, i),
        Msg::ForgetVisits(paths) => nav::forget_visits(state, &paths),
        Msg::VisitsLoaded(visits) => {
            state.visits.replace(visits);
            vec![]
        }
        Msg::ClosedTabsLoaded(paths) => nav::closed_tabs_loaded(state, paths),
        Msg::DetachTab { index, rect } => nav::detach_tab(state, index, rect),
        Msg::RemoveTab(i) => nav::remove_moved_tab(state, i),
        Msg::AdoptTab {
            path,
            back,
            forward,
            index,
        } => nav::adopt_tab(state, path, &back, &forward, index),
        Msg::MoveTab { from, to } => {
            if from < state.tabs.len() && to < state.tabs.len() && from != to {
                let t = state.tabs.remove(from);
                state.tabs.insert(to, t);
                state.active_tab = to;
            }
            vec![]
        }
        Msg::FocusPane(id) => {
            let tab = state.tab_mut();
            if let Some(i) = tab.panes.iter().position(|p| p.id == id) {
                tab.active = i;
            }
            nav::after_selection(state)
        }
        Msg::MergeTabIntoPane(i) => nav::merge_tab_into_pane(state, i),
        Msg::ClosePane(id) => match state.tab().panes.iter().position(|p| p.id == id) {
            Some(i) => nav::close_pane(state, i),
            None => vec![],
        },
        Msg::OpenPath(path) => nav::open_path(state, path),
        Msg::OpenAddress(text) => nav::open_address(state, &text),
        Msg::OpenSystemSettings(uri) => vec![Effect::Open(uri.into())],
        Msg::Properties(path) => edit::open_properties(state, vec![path], None),
        Msg::NativeProperties(path) => vec![Effect::Properties(path)],
        Msg::RestoreRecycled { all } => edit::restore_recycled(state, all),
        Msg::PasteInto(dest) => vec![Effect::ReadClipboard { dest }],

        Msg::Click {
            pane,
            pos,
            ctrl,
            shift,
        } => {
            nav::click(state, pane, pos, ctrl, shift);
            nav::after_selection(state)
        }
        Msg::Activate { pane, pos } => nav::activate(state, pane, pos),
        Msg::SelectPositions {
            pane,
            positions,
            extend,
        } => {
            nav::select_positions(state, pane, &positions, extend);
            nav::after_selection(state)
        }
        Msg::ColumnClick { pane, column, pos } => nav::column_click(state, pane, column, pos),
        Msg::SetFilter { pane, text } => {
            if let Some(p) = state.find_pane_mut(pane) {
                if let Some(l) = &mut p.listing {
                    l.set_filter(Some(&text));
                }
                p.filter = text;
            }
            vec![]
        }
        Msg::Search { pane, query } => nav::search(state, pane, query),
        Msg::SetLayout(layout) => {
            let id = state.pane().id;
            set_layout(state, id, layout)
        }
        Msg::SortBy(key) => {
            let cur = state
                .pane()
                .listing
                .as_ref()
                .map_or_else(|| state.sort_for(state.pane().location()), |l| l.sort());
            let dir = match (cur.key == key, cur.dir) {
                (true, SortDir::Asc) => SortDir::Desc,
                (true, SortDir::Desc) => SortDir::Asc,
                _ if matches!(key, SortKey::Modified | SortKey::Size) => SortDir::Desc,
                _ => SortDir::Asc,
            };
            apply_sort(state, SortSpec { key, dir, ..cur })
        }
        Msg::SetGridSize(size) => {
            for id in commands::zoom_group(state) {
                if let Some(p) = state.find_pane_mut(id) {
                    p.grid_size = Some(clamp_grid_size(size));
                }
            }
            vec![]
        }

        Msg::BeginRename => edit::begin_rename(state),
        Msg::CommitRename { pane, id, name } => edit::commit_rename(state, pane, id, name),
        Msg::CancelRename => {
            state.renaming = None;
            vec![]
        }
        Msg::DropPaths { dest, paths, copy } => edit::drop_paths(state, dest, paths, copy),
        Msg::DropToRecycleBin(items) => edit::delete_items(state, items, false),
        Msg::ConfirmDialog => edit::confirm_dialog(state),
        Msg::CancelDialog => {
            state.dialog = None;
            vec![]
        }
        Msg::ShowAbout => {
            state.dialog = Some(crate::state::Dialog::About);
            vec![]
        }
        Msg::BulkRenameApply(items) => edit::bulk_rename(state, items),
        Msg::CancelOp(id) => {
            if let Some(op) = state.ops.iter().find(|o| o.id == id) {
                op.request_cancel();
            }
            vec![]
        }
        Msg::DismissOp(id) => state.op_history.remove(id).map_or_else(Vec::new, |r| {
            vec![Effect::Persist(Persist::RemoveOp {
                ended: r.ended,
                title: r.title,
            })]
        }),
        Msg::OpHistoryLoaded(entries) => {
            let mut next = state.next_id;
            state.op_history.replace(entries, || {
                next += 1;
                next - 1
            });
            state.next_id = next;
            if state.show_status_center {
                state.op_history.mark_seen();
            }
            vec![]
        }
        Msg::DismissToast(id) => {
            state.toasts.retain(|t| t.id != id);
            vec![]
        }
        Msg::ShellInvoked { verb } => {
            // Les commandes shell agissent hors de fx : la surveillance met la liste à jour ;
            // le presse-papiers a pu changer.
            let _ = verb;
            vec![Effect::CheckClipboard]
        }

        Msg::UpdateSettings(s) => edit::update_settings(state, *s),
        Msg::CheckUpdate { force } => upgrade::check(state, force),
        Msg::UpdateChecked {
            status,
            fresh,
            force,
        } => {
            upgrade::checked(state, status, fresh, force);
            vec![]
        }
        Msg::InstallUpdate => upgrade::install(state),
        Msg::UpdateLaunched => {
            state.requests.close_window = true;
            vec![]
        }
        Msg::SetTag { paths, tag, on } => edit::set_tag(state, paths, tag, on),
        Msg::SaveTag(tag) => {
            if tag.id != 0
                && let Some(t) = state.tags.list.iter_mut().find(|t| t.id == tag.id)
            {
                *t = tag.clone();
            }
            vec![Effect::Persist(Persist::Tag(tag))]
        }
        Msg::DeleteTag(id) => {
            state.tags.remove_tag(id);
            if matches!(state.pane().location(), Location::Tag(t) if *t == id) {
                let pane = state.pane().id;
                let mut fx = nav::load(state, pane, Location::Home, true);
                fx.push(Effect::Persist(Persist::DeleteTag(id)));
                return fx;
            }
            vec![Effect::Persist(Persist::DeleteTag(id))]
        }
        Msg::Pin(path) => {
            if !state.settings.pinned.iter().any(|p| p == &path) {
                state.settings.pinned.push(path);
            }
            vec![persist_settings(state)]
        }
        Msg::Unpin(path) => {
            state.settings.pinned.retain(|p| p != &path);
            vec![persist_settings(state)]
        }
        Msg::MovePin { from, to } => {
            let pins = &mut state.settings.pinned;
            if from < pins.len() && to < pins.len() {
                let p = pins.remove(from);
                pins.insert(to, p);
            }
            vec![persist_settings(state)]
        }
        Msg::TogglePalette => {
            state.show_palette = !state.show_palette;
            state.show_status_center = false;
            state.show_disk_picker = false;
            vec![]
        }
        Msg::ConsumeRequests => {
            state.requests = crate::state::UiRequests::default();
            vec![]
        }
        Msg::KeepStatusCenter => {
            state.status_center_auto = false;
            vec![]
        }
        Msg::CloseOverlays => {
            state.show_palette = false;
            state.show_search = false;
            state.show_status_center = false;
            state.status_center_auto = false;
            state.show_disk_picker = false;
            state.git_menu = None;
            vec![]
        }

        Msg::ListingBatch {
            pane,
            generation,
            batch,
        } => results::listing_batch(state, pane, generation, batch),
        Msg::ListingFinished {
            pane,
            generation,
            result,
        } => results::listing_finished(state, pane, generation, result),
        Msg::ColumnBatch {
            pane,
            generation,
            batch,
        } => results::column_batch(state, pane, generation, batch),
        Msg::ColumnFinished { pane, generation } => {
            results::column_finished(state, pane, generation)
        }
        Msg::DirChanged(ev) => results::dir_changed(state, ev),
        Msg::PathsChanged { dir, changes } => results::paths_changed(state, &dir, &changes),
        Msg::SearchFinished {
            pane,
            generation,
            stats,
        } => results::search_finished(state, pane, generation, stats),
        Msg::OpEvent { op, event } => results::op_event(state, op, event),
        Msg::OpFinished { op, result } => results::op_finished(state, op, result),
        Msg::ClipboardState(has) => {
            state.clipboard_has_files = has;
            vec![]
        }
        Msg::ClipboardFiles { dest, files, cut } => edit::paste(state, dest, files, cut),
        Msg::DrivesLoaded { seq, drives } => {
            if seq >= state.drives_seq {
                state.drives_seq = seq;
                state.drives = drives;
            }
            vec![]
        }
        Msg::VolumesChanged => vec![Effect::LoadDrives],
        Msg::KnownLoaded(k) => results::known_loaded(state, k),
        Msg::RecentLoaded(r) => {
            state.recent = r;
            vec![]
        }
        Msg::PreviewLoaded(p) => {
            if let (Some(st), Some(p)) = (&mut state.preview, p)
                && st.path == p.path
            {
                st.preview = Some(p);
            }
            vec![]
        }
        Msg::GitBranch { pane, dir, branch } => {
            if let Some(p) = state.find_pane_mut(pane)
                && p.location().dir() == Some(dir.as_path())
            {
                p.git_branch = branch;
            }
            vec![]
        }
        Msg::GitBranchesLoaded { pane, dir, result } => {
            if let Ok(b) = &result
                && let Some(current) = &b.current
                && let Some(p) = state.find_pane_mut(pane)
                && p.location().dir() == Some(dir.as_path())
            {
                // Branche changée hors de folder depuis l'ouverture du dossier.
                p.git_branch = Some(current.clone());
            }
            if let Some(m) = &mut state.git_menu
                && m.pane == pane
                && m.dir == dir
            {
                m.branches = Some(result);
            }
            vec![]
        }
        Msg::SwitchGitBranch(branch) => {
            let Some(m) = state.git_menu.take() else {
                return vec![];
            };
            let Some(p) = state.find_pane_mut(m.pane) else {
                return vec![];
            };
            if p.git_switching.is_some() || p.git_branch.as_deref() == Some(branch.as_str()) {
                return vec![];
            }
            p.git_switching = Some(branch.clone());
            vec![Effect::SwitchGitBranch {
                pane: m.pane,
                dir: m.dir,
                branch,
            }]
        }
        Msg::GitSwitched {
            pane,
            dir,
            branch,
            result,
        } => {
            let shown = state.find_pane_mut(pane).is_some_and(|p| {
                p.git_switching = None;
                p.location().dir() == Some(dir.as_path())
            });
            match result {
                Ok(()) => {
                    state.toast(format!("Branche « {branch} » activée"), ToastKind::Success);
                    if !shown {
                        return vec![];
                    }
                    if let Some(p) = state.find_pane_mut(pane) {
                        p.git_branch = Some(branch);
                    }
                    // Les fichiers du dossier ont pu changer : relecture (sélection gardée).
                    nav::load(state, pane, Location::Dir(dir), false)
                }
                Err(e) => {
                    state.toast(
                        format!("Impossible d'activer « {branch} » : {e}"),
                        ToastKind::Error,
                    );
                    vec![]
                }
            }
        }
        Msg::TagSaved(tag) => {
            match state.tags.list.iter_mut().find(|t| t.id == tag.id) {
                Some(t) => *t = tag,
                None => state.tags.list.push(tag),
            }
            vec![]
        }
        Msg::TaggedMissing(paths) => edit::forget_tags(state, paths),
        Msg::RecycleBinLoaded {
            pane,
            generation,
            items,
        } => results::recycle_loaded(state, pane, generation, items),
        Msg::RecycleBinChanged => {
            // Corbeille vidée : la place est rendue aux lecteurs.
            let mut fx = results::reload_recycle_bins(state);
            fx.extend(disk::recycle_changed(state));
            fx.push(Effect::LoadDrives);
            fx
        }
        Msg::AnalyzeSpace(path) => disk::analyze(state, path),
        Msg::AnalyzeDrives(roots) => disk::analyze_many(state, roots),
        Msg::DiskTab { pane, tab } => disk::set_tab(state, pane, tab),
        Msg::DiskRescan(root) => disk::rescan(state, &root),
        Msg::DiskCancel(root) => disk::cancel(state, &root),
        Msg::CloseDiskUsage(pane) => disk::close(state, pane),
        Msg::DiskClean { root, index } => disk::clean(state, &root, index),
        Msg::DirsMeasured {
            serial,
            bytes,
            done,
        } => dirsize::measured(state, serial, bytes, done),
        Msg::DiskProgress { scan, progress } => disk::progress(state, scan, progress),
        Msg::DiskScanned { scan, result } => disk::scanned(state, scan, result),
        Msg::DiskRefreshed { scan, dir, result } => disk::refreshed(state, scan, &dir, result),
        Msg::CleanListed {
            title,
            items,
            bytes,
            permanent,
        } => disk::clean_listed(state, title, items, bytes, permanent),
        Msg::NetworkLoaded {
            pane,
            generation,
            result,
            done,
        } => results::network_loaded(state, pane, generation, result, done),
        Msg::WslLoaded(w) => {
            state.wsl = w;
            vec![]
        }
        Msg::ToggleTree {
            section,
            root,
            path,
        } => {
            let hidden = state.settings.show_hidden;
            match state.tree.toggle(section, &root, &path, hidden) {
                Ok(fx) => fx.into_iter().collect(),
                Err(crate::tree::TooManyOpen) => {
                    state.toast(
                        format!(
                            "Pas plus de {} dossiers ouverts dans la barre latérale : refermez-en quelques-uns.",
                            crate::tree::MAX_OPEN
                        ),
                        ToastKind::Info,
                    );
                    vec![]
                }
            }
        }
        Msg::SubdirsLoaded { generation, result } => {
            let hidden = state.settings.show_hidden;
            state
                .tree
                .loaded(generation, result, hidden)
                .into_iter()
                .collect()
        }
        Msg::Error(message) => {
            state.toast(message, crate::state::ToastKind::Error);
            vec![]
        }
    }
}

pub(crate) fn persist_settings(state: &AppState) -> Effect {
    Effect::Persist(Persist::Settings(Box::new(state.settings.clone())))
}

/// Applique un tri au volet actif et le mémorise pour le dossier courant.
pub(crate) fn apply_sort(state: &mut AppState, spec: SortSpec) -> Vec<Effect> {
    let p = state.pane_mut();
    for l in [&mut p.listing, &mut p.incoming].into_iter().flatten() {
        l.set_sort(spec);
    }
    for c in &mut p.columns {
        if let Some(l) = &mut c.listing {
            l.set_sort(spec);
        }
    }
    let id = state.pane().id;
    remember_folder_prefs(state, id)
}

/// Bornes de la taille des icônes en vue Grille (points).
pub(crate) fn clamp_grid_size(size: u16) -> u16 {
    size.clamp(48, 256)
}

/// Change la disposition du volet `pane` et la mémorise pour son dossier.
pub(crate) fn set_layout(state: &mut AppState, pane: PaneId, layout: Layout) -> Vec<Effect> {
    let Some(p) = state.find_pane_mut(pane) else {
        return vec![];
    };
    p.layout = layout;
    p.columns.clear();
    p.active_column = 0;
    remember_folder_prefs(state, pane)
}

/// Mémorise disposition et tri du dossier affiché par le volet `pane`.
fn remember_folder_prefs(state: &mut AppState, pane: PaneId) -> Vec<Effect> {
    let Some(p) = state.find_pane(pane) else {
        return vec![];
    };
    let Location::Dir(dir) = p.location() else {
        return vec![];
    };
    let sort = p
        .listing
        .as_ref()
        .map_or_else(|| state.sort_for(p.location()), |l| l.sort());
    let prefs = FolderPrefs {
        layout: p.layout,
        sort_key: sort_key_id(sort.key),
        sort_desc: sort.dir == SortDir::Desc,
    };
    let dir = dir.clone();
    state
        .folder_prefs
        .insert(dir.to_string_lossy().to_lowercase(), prefs);
    vec![Effect::Persist(Persist::FolderPrefs { path: dir, prefs })]
}

#[cfg(test)]
mod tests;
