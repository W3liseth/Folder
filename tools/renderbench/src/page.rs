//! `renderbench --page accueil|ce-pc|acces-rapide|corbeille [--frames 300] [--snapshot capture.png]
//! [--size 1366x768]` : page d'accueil ou page d'une catégorie de la barre latérale, avec les
//! vrais lecteurs et dossiers de l'utilisateur (épinglés : ses dossiers connus), pendant que
//! le pointeur parcourt les cartes (survol), en rendu complet et partiel. `--drive-bar 10` :
//! épaisseur des jauges de la barre latérale. `--status` :
//! centre d'état ouvert, avec une copie en cours et des opérations terminées.

use std::time::Instant;

use anyhow::{Context as _, Result, bail};
use fx_app::{AppState, Collection, Location, Msg, update};

pub fn main() -> Result<()> {
    let mut page = None;
    let mut frames = 300;
    let mut snapshot = None;
    let mut size = None;
    let mut status = false;
    let mut drive_bar = None;
    let mut it = std::env::args().skip(1);
    while let Some(x) = it.next() {
        match x.as_str() {
            "--page" => page = Some(it.next().context("--page attend une page")?),
            "--frames" => frames = it.next().context("--frames attend un nombre")?.parse()?,
            "--snapshot" => {
                snapshot = Some(std::path::PathBuf::from(
                    it.next().context("--snapshot attend un fichier")?,
                ));
            }
            "--size" => {
                let s = it.next().context("--size attend LxH (ex. 1366x768)")?;
                let (w, h) = s.split_once('x').context("--size attend LxH")?;
                size = Some((w.parse::<usize>()?, h.parse::<usize>()?));
            }
            "--status" => status = true,
            "--drive-bar" => {
                drive_bar = Some(
                    it.next()
                        .context("--drive-bar attend une épaisseur")?
                        .parse()?,
                );
            }
            other => bail!("option inconnue : {other}"),
        }
    }
    let loc = match page.as_deref() {
        Some("accueil") | None => Location::Home,
        Some("ce-pc") => Location::Collection(Collection::ThisPc),
        Some("acces-rapide") => Location::Collection(Collection::QuickAccess),
        Some("corbeille") => Location::RecycleBin,
        Some(other) => bail!("page inconnue : {other} (accueil, ce-pc, acces-rapide, corbeille)"),
    };
    println!(
        "{:<11} {:>7} | {:>13} | {:>13} | {:>13} | {:>13}",
        "résolution", "mode", "egui p50/p95", "tess p50/p95", "raster p50/p95", "total p50/p95"
    );
    let sizes = match size {
        Some(s) => vec![s],
        None => vec![(1920, 1080), (2560, 1440)],
    };
    let first = sizes[0];
    for (w, h) in sizes {
        for partial in [false, true] {
            let shot = ((w, h) == first && !partial)
                .then_some(snapshot.as_deref())
                .flatten();
            let r = crate::disk::run(load(&loc, status, drive_bar), w, h, partial, frames, shot)?;
            println!(
                "{:<11} {:>7} | {:>5.2} / {:>5.2} | {:>5.2} / {:>5.2} | {:>5.2} / {:>5.2} | {:>5.2} / {:>5.2}",
                format!("{w}x{h}"),
                if partial { "partiel" } else { "complet" },
                r[0][0],
                r[0][1],
                r[1][0],
                r[1][1],
                r[2][0],
                r[2][1],
                r[3][0],
                r[3][1],
            );
        }
    }
    Ok(())
}

/// État d'une fenêtre ouverte sur `loc`, lecteurs et dossiers connus lus de façon synchrone.
fn load(loc: &Location, status: bool, drive_bar: Option<f32>) -> AppState {
    let t = Instant::now();
    let known: Vec<_> = fx_win::sys::KnownFolder::ALL
        .iter()
        .filter_map(|&k| fx_win::sys::known_folder(k).map(|p| (k, p)))
        .collect();
    let defaults = fx_store::Settings::default();
    let settings = fx_store::Settings {
        drive_bar: drive_bar.unwrap_or(defaults.drive_bar),
        pinned: known
            .iter()
            .filter(|(k, _)| *k != fx_win::sys::KnownFolder::Recent)
            .map(|(_, p)| p.clone())
            .collect(),
        ..defaults
    };
    let mut state = AppState::new(settings, fx_app::Tags::default(), Vec::new());
    update(&mut state, Msg::KnownLoaded(known));
    update(
        &mut state,
        Msg::DrivesLoaded {
            seq: 1,
            drives: fx_win::sys::drives(),
        },
    );
    let fx = update(&mut state, Msg::Navigate(loc.clone()));
    // Corbeille : son vrai contenu, lu de façon synchrone.
    for e in &fx {
        if let fx_app::Effect::LoadRecycleBin { pane, generation } = e {
            update(
                &mut state,
                Msg::RecycleBinLoaded {
                    pane: *pane,
                    generation: *generation,
                    items: fx_fs::recycle::list(),
                },
            );
        }
    }
    if status {
        status_center(&mut state);
    }
    println!(
        "état chargé en {:.0} ms",
        t.elapsed().as_secs_f64() * 1000.0
    );
    state
}

/// Centre d'état ouvert : une copie à 42 % (rien n'est copié : les effets sont ignorés) et
/// trois opérations terminées, dont un échec.
fn status_center(state: &mut AppState) {
    use fx_store::{OpEntry, OpOutcome};
    let now = fx_win::time::now_filetime();
    let entry = |min: i64, title: &str, items, outcome, secs: u64| OpEntry {
        ended: now - min * 60 * 10_000_000,
        title: title.to_owned(),
        items,
        outcome,
        duration_ms: secs * 1000,
    };
    update(
        state,
        Msg::OpHistoryLoaded(vec![
            entry(
                2,
                "Mise à la corbeille de 12 éléments",
                12,
                OpOutcome::Done,
                1,
            ),
            entry(
                14,
                "Déplacement de « Factures 2026 » vers Documents",
                1,
                OpOutcome::Failed("Accès refusé.".into()),
                3,
            ),
            entry(
                60 * 26,
                "Copie de « vacances.zip » vers E:",
                1,
                OpOutcome::Cancelled,
                42,
            ),
        ]),
    );
    let dest = std::env::temp_dir();
    update(state, Msg::Navigate(Location::Dir(dest.clone())));
    let fx = update(
        state,
        Msg::DropPaths {
            dest,
            paths: vec![std::path::PathBuf::from(r"Z:\Photos\2026")],
            copy: Some(true),
        },
    );
    if let Some(op) = fx.iter().find_map(|e| match e {
        fx_app::Effect::Job { op, .. } => Some(*op),
        _ => None,
    }) {
        update(
            state,
            Msg::OpEvent {
                op,
                event: fx_win::fileop::OpEvent::Progress {
                    done: 42,
                    total: 100,
                },
            },
        );
        update(
            state,
            Msg::OpEvent {
                op,
                event: fx_win::fileop::OpEvent::Item("IMG_2048.jpg".into()),
            },
        );
    }
    if !state.show_status_center {
        update(state, Msg::Command(fx_commands::CommandId::StatusCenter));
    }
}
