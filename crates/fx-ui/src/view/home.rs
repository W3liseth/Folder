//! Page d'accueil et pages des catégories de la barre latérale (Accès rapide, Ce PC, WSL,
//! Étiquettes) : bandeau d'en-tête, puis sections de cartes.

use std::path::{Path, PathBuf};

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Id, Rect, ScrollArea, Sense, Stroke, StrokeKind,
    Ui, pos2, vec2,
};
use fx_app::{Collection, Location, Msg, PaneId};
use fx_win::sys::{DriveKind, KnownFolder};

use super::Fx;
use super::sidebar::{LINUX_ID, display_name, drive_label, human};
use crate::theme::{glyph, icon_font, semibold};
use crate::widgets;

/// Écart entre les cartes.
const GAP: f32 = 12.0;
/// Rayon des cartes.
const RADIUS: f32 = 10.0;
/// Largeur maximale du contenu (centré au-delà) : des cartes étirées sur un écran 4K se
/// lisent mal.
const MAX_WIDTH: f32 = 1320.0;

/// Page d'accueil.
pub fn draw(ui: &mut Ui, f: &mut Fx<'_>, pane: PaneId) {
    page(ui, f, pane, None);
}

/// Contenu d'une catégorie de la barre latérale (clic sur son en-tête).
pub fn collection(ui: &mut Ui, f: &mut Fx<'_>, pane: PaneId, c: Collection) {
    page(ui, f, pane, Some(c));
}

fn page(ui: &mut Ui, f: &mut Fx<'_>, pane: PaneId, c: Option<Collection>) {
    ScrollArea::vertical()
        .id_salt(("home", pane.0, c))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let margin = 28.0;
            let avail = ui.available_width();
            let width = (avail - 2.0 * margin).clamp(200.0, MAX_WIDTH);
            let left = ((avail - width) / 2.0).max(margin.min(avail / 10.0));
            ui.add_space(20.0);
            ui.horizontal(|ui| {
                ui.add_space(left);
                ui.vertical(|ui| {
                    ui.set_width(width);
                    hero(ui, f, width, c);
                    ui.add_space(8.0);
                    match c {
                        None => home_sections(ui, f, width),
                        Some(Collection::QuickAccess) => {
                            section_header(ui, f, width, "Dossiers épinglés", None, None);
                            quick_access(ui, f, width, true);
                        }
                        Some(Collection::ThisPc) => {
                            let known = known_folders(f);
                            if !known.is_empty() {
                                section_header(ui, f, width, "Dossiers", None, None);
                                folder_tiles(ui, f, width, &known);
                            }
                            section_header(
                                ui,
                                f,
                                width,
                                "Lecteurs et périphériques",
                                Some(f.state.drives.len()),
                                None,
                            );
                            drives(ui, f, width);
                        }
                        Some(Collection::Wsl) => {
                            section_header(ui, f, width, "Distributions", None, None);
                            wsl(ui, f, width);
                        }
                        Some(Collection::Tags) => {
                            section_header(ui, f, width, "Toutes les étiquettes", None, None);
                            if f.state.tags.list.is_empty() {
                                empty_state(
                                    ui,
                                    f,
                                    width,
                                    glyph::TAG,
                                    "Aucune étiquette",
                                    "Clic droit sur un fichier › Étiquettes.",
                                );
                            } else {
                                tags(ui, f);
                            }
                        }
                    }
                    ui.add_space(28.0);
                });
            });
        });
}

fn home_sections(ui: &mut Ui, f: &mut Fx<'_>, width: f32) {
    let qa = Location::Collection(Collection::QuickAccess);
    let pins = f.state.settings.pinned.len();
    section_header(ui, f, width, "Accès rapide", Some(pins), Some(qa));
    quick_access(ui, f, width, false);

    let pc = Location::Collection(Collection::ThisPc);
    let n = f.state.drives.len();
    section_header(ui, f, width, "Ce PC", Some(n), Some(pc));
    drives(ui, f, width);

    if f.state.settings.show_tags && !f.state.tags.list.is_empty() {
        let n = f.state.tags.list.len();
        let tags_loc = Location::Collection(Collection::Tags);
        section_header(ui, f, width, "Étiquettes", Some(n), Some(tags_loc));
        tags(ui, f);
    }

    let n = f.state.recent.len();
    section_header(ui, f, width, "Fichiers récents", Some(n), None);
    recent(ui, f, width);
}

// ---------------------------------------------------------------------------------------
// En-têtes

/// Bandeau d'en-tête : pictogramme en verre teinté d'accent, titre (salutation sur
/// l'accueil), sous-titre et, sur l'accueil, un résumé à droite.
fn hero(ui: &mut Ui, f: &mut Fx<'_>, width: f32, c: Option<Collection>) {
    let pal = f.pal;
    let (rect, _) = ui.allocate_exact_size(vec2(width, 104.0), Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    let p = ui.painter();
    // Fond : voile d'accent, liseré et, sur les pages de catégorie, grand pictogramme
    // filigrané à droite (l'accueil y montre son résumé).
    p.rect_filled(
        rect,
        14.0,
        pal.accent
            .gamma_multiply(if pal.dark { 0.10 } else { 0.07 }),
    );
    p.rect_stroke(
        rect,
        14.0,
        Stroke::new(1.0, pal.accent.gamma_multiply(0.22)),
        StrokeKind::Inside,
    );
    let g = c.map_or(glyph::HOME, |c| {
        super::titlebar::location_glyph(&Location::Collection(c))
    });
    if c.is_some() {
        p.with_clip_rect(rect.shrink(1.0)).text(
            pos2(rect.right() - 70.0, rect.center().y + 6.0),
            Align2::CENTER_CENTER,
            g,
            icon_font(96.0),
            pal.accent.gamma_multiply(0.10),
        );
    }
    // Pictogramme : carré arrondi d'accent, reflet en capsule sur sa moitié haute.
    let tile = Rect::from_center_size(pos2(rect.left() + 52.0, rect.center().y), vec2(52.0, 52.0));
    widgets::glow(ui, tile, 14.0, pal.accent.gamma_multiply(0.35), 14.0);
    p.rect_filled(tile, 14.0, pal.accent);
    let shine = Rect::from_min_max(
        tile.min + vec2(5.0, 3.0),
        pos2(tile.right() - 5.0, tile.center().y - 2.0),
    );
    p.rect_filled(shine, 10.0, Color32::from_white_alpha(45));
    p.rect_stroke(
        tile,
        14.0,
        Stroke::new(1.0, Color32::from_white_alpha(40)),
        StrokeKind::Inside,
    );
    p.text(
        tile.center(),
        Align2::CENTER_CENTER,
        g,
        icon_font(24.0),
        pal.on_accent,
    );
    let (title, subtitle) = match c {
        None => greeting(),
        Some(c) => (c.title().to_owned(), collection_summary(f, c)),
    };
    let x = tile.right() + 18.0;
    p.text(
        pos2(x, rect.center().y - 11.0),
        Align2::LEFT_CENTER,
        title,
        semibold(24.0),
        pal.text,
    );
    p.text(
        pos2(x, rect.center().y + 17.0),
        Align2::LEFT_CENTER,
        subtitle,
        FontId::proportional(13.0),
        pal.text2,
    );
    if c.is_none() && width > 640.0 {
        let stats = home_stats(f);
        let mut right = rect.right() - 20.0;
        for (g, text) in stats.iter().rev() {
            right = stat_pill(ui, f, pos2(right, rect.center().y), g, text) - 8.0;
        }
    }
}

/// Pastille de résumé (pictogramme et texte) alignée à droite sur `anchor` ; renvoie son
/// bord gauche.
fn stat_pill(ui: &Ui, f: &Fx<'_>, anchor: egui::Pos2, g: &str, text: &str) -> f32 {
    let pal = f.pal;
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), FontId::proportional(12.5), pal.text);
    let w = galley.size().x + 44.0;
    let rect = Rect::from_min_max(
        pos2(anchor.x - w, anchor.y - 16.0),
        pos2(anchor.x, anchor.y + 16.0),
    );
    let p = ui.painter();
    p.rect_filled(rect, 16.0, pal.card);
    p.rect_stroke(rect, 16.0, Stroke::new(1.0, pal.stroke), StrokeKind::Inside);
    p.text(
        pos2(rect.left() + 18.0, rect.center().y),
        Align2::CENTER_CENTER,
        g,
        icon_font(13.0),
        pal.accent,
    );
    p.galley(
        pos2(rect.left() + 32.0, rect.center().y - galley.size().y / 2.0),
        galley,
        pal.text,
    );
    rect.left()
}

/// Résumé de l'accueil : dossiers épinglés, lecteurs et place libre.
fn home_stats(f: &Fx<'_>) -> Vec<(&'static str, String)> {
    let s = f.state;
    let pins = s.settings.pinned.len();
    let mut out = vec![(glyph::PIN, plural(pins, "épinglé", "épinglés"))];
    let drives: Vec<_> = s.drives.iter().filter(|d| d.total > 0).collect();
    if !drives.is_empty() {
        let free: u64 = drives.iter().map(|d| d.free).sum();
        out.push((glyph::DRIVE, plural(drives.len(), "lecteur", "lecteurs")));
        out.push((glyph::PIE, format!("{} libres", human(free))));
    }
    out
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n > 1 { many } else { one })
}

/// Sous-titre d'une page de catégorie.
fn collection_summary(f: &Fx<'_>, c: Collection) -> String {
    let s = f.state;
    match c {
        Collection::QuickAccess => match s.settings.pinned.len() {
            0 => "Aucun dossier épinglé".to_owned(),
            n => plural(n, "dossier épinglé", "dossiers épinglés"),
        },
        Collection::ThisPc => {
            let total: u64 = s.drives.iter().map(|d| d.total).sum();
            let free: u64 = s.drives.iter().map(|d| d.free).sum();
            let n = plural(s.drives.len(), "lecteur", "lecteurs");
            if total > 0 {
                format!("{n} · {} libres sur {}", human(free), human(total))
            } else {
                n
            }
        }
        Collection::Wsl => plural(s.wsl.len(), "distribution", "distributions"),
        Collection::Tags => plural(s.tags.list.len(), "étiquette", "étiquettes"),
    }
}

/// Salutation selon l'heure et date du jour (« jeudi 5 décembre »).
fn greeting() -> (String, String) {
    const DAYS: [&str; 7] = [
        "dimanche", "lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi",
    ];
    const MONTHS: [&str; 12] = [
        "janvier",
        "février",
        "mars",
        "avril",
        "mai",
        "juin",
        "juillet",
        "août",
        "septembre",
        "octobre",
        "novembre",
        "décembre",
    ];
    let Some(t) = fx_win::time::filetime_to_local(fx_win::time::now_filetime()) else {
        return ("Accueil".to_owned(), String::new());
    };
    let hello = match t.hour {
        5..=11 => "Bonjour",
        12..=17 => "Bon après-midi",
        _ => "Bonsoir",
    };
    let day = DAYS[weekday(t.year, t.month, t.day)];
    let month = MONTHS[usize::from(t.month.clamp(1, 12)) - 1];
    let date = format!("{day} {} {month} {}", t.day, t.year);
    let mut chars = date.chars();
    let date = chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default();
    (hello.to_owned(), date)
}

/// Jour de la semaine (0 = dimanche), méthode de Sakamoto.
fn weekday(year: u16, month: u8, day: u8) -> usize {
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let m = i32::from(month.clamp(1, 12));
    let y = i32::from(year) - i32::from(m < 3);
    ((y + y / 4 - y / 100 + y / 400 + T[(m - 1) as usize] + i32::from(day)).rem_euclid(7)) as usize
}

/// Titre de section : libellé, nombre d'éléments et lien « Tout afficher » vers la page
/// de la catégorie.
fn section_header(
    ui: &mut Ui,
    f: &mut Fx<'_>,
    width: f32,
    title: &str,
    count: Option<usize>,
    more: Option<Location>,
) {
    let pal = f.pal;
    ui.add_space(18.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, 30.0), Sense::hover());
    let p = ui.painter();
    let galley = p.layout_no_wrap(title.to_owned(), semibold(15.5), pal.text);
    let tw = galley.size().x;
    p.galley(
        pos2(rect.left() + 2.0, rect.center().y - galley.size().y / 2.0),
        galley,
        pal.text,
    );
    if let Some(n) = count.filter(|n| *n > 0) {
        let text = n.to_string();
        let g = p.layout_no_wrap(text, semibold(11.0), pal.text2);
        let badge = Rect::from_center_size(
            pos2(
                rect.left() + tw + 14.0 + g.size().x / 2.0,
                rect.center().y + 1.0,
            ),
            vec2(g.size().x + 14.0, 20.0),
        );
        p.rect_filled(badge, 10.0, pal.hover);
        p.galley(badge.center() - g.size() / 2.0, g, pal.text2);
    }
    if let Some(loc) = more {
        let text = "Tout afficher";
        let g = p.layout_no_wrap(text.to_owned(), FontId::proportional(12.5), pal.accent);
        let link = Rect::from_min_max(
            pos2(rect.right() - g.size().x - 34.0, rect.top()),
            rect.right_bottom(),
        );
        let r = ui.interact(link, Id::unique(("home-more", title)), Sense::click());
        widgets::hover_fill(ui, &r, link, &pal, 6.0);
        let p = ui.painter();
        p.galley(
            pos2(link.left() + 10.0, link.center().y - g.size().y / 2.0),
            g,
            pal.accent,
        );
        let shift = ui
            .ctx()
            .animate_bool_with_time(r.id.with("arrow"), r.hovered(), 0.12)
            * 3.0;
        p.text(
            pos2(link.right() - 14.0 + shift, link.center().y + 1.0),
            Align2::CENTER_CENTER,
            glyph::CHEVRON_RIGHT,
            icon_font(10.0),
            pal.accent,
        );
        if r.clicked() {
            f.send(Msg::Navigate(loc.clone()));
        }
        if r.middle_clicked() {
            f.send(Msg::OpenInNewTab(loc));
        }
    }
    ui.add_space(8.0);
}

// ---------------------------------------------------------------------------------------
// Cartes

/// Grille fluide : autant de cartes d'au moins `min` points que la largeur en permet,
/// élargies (jusqu'à `max`) pour remplir la ligne au lieu de laisser un vide à droite.
fn fluid(width: f32, min: f32, max: f32) -> (usize, f32) {
    let per_row = ((width + GAP) / (min + GAP)).floor().max(1.0);
    let w = ((width - GAP * (per_row - 1.0)) / per_row).clamp(min.min(width), max);
    (per_row as usize, w)
}

/// Carte cliquable : ombre douce qui s'étend au survol, liseré teinté d'accent, reflet
/// sur le bord haut. Renvoie aussi l'avancement du survol (0 → 1).
fn card(ui: &mut Ui, f: &Fx<'_>, size: egui::Vec2) -> (Rect, egui::Response, f32) {
    let pal = f.pal;
    let (rect, r) = ui.allocate_exact_size(size, Sense::click());
    let t = ui
        .ctx()
        .animate_bool_with_time(r.id.with("h"), r.hovered(), 0.12);
    if !ui.is_rect_visible(rect) {
        return (rect, r, t);
    }
    let p = ui.painter();
    let shadow = egui::Shadow {
        offset: [0, (1.0 + 3.0 * t) as i8],
        blur: (6.0 + 10.0 * t) as u8,
        spread: 0,
        color: Color32::from_black_alpha(((if pal.dark { 50.0 } else { 14.0 }) * (0.6 + t)) as u8),
    };
    p.add(shadow.as_shape(rect, CornerRadius::same(RADIUS as u8)));
    p.rect_filled(rect, RADIUS, pal.card);
    if t > 0.0 {
        p.rect_filled(rect, RADIUS, pal.hover.gamma_multiply(t * 0.8));
    }
    let edge = crate::theme::mix(pal.stroke, pal.accent, 0.55 * t);
    p.rect_stroke(rect, RADIUS, Stroke::new(1.0, edge), StrokeKind::Inside);
    if pal.dark {
        widgets::neon_line(
            ui,
            rect.left() + RADIUS..=rect.right() - RADIUS,
            rect.top() + 1.0,
            1.0,
            Color32::from_white_alpha(18),
        );
    }
    if r.is_pointer_button_down_on() {
        p.rect_filled(rect, RADIUS, pal.pressed.gamma_multiply(0.5));
    }
    (rect, r, t)
}

/// Pastille d'icône : carré arrondi discret qui s'éclaire d'accent au survol.
fn icon_well(ui: &Ui, f: &Fx<'_>, center: egui::Pos2, size: f32, t: f32) {
    let pal = f.pal;
    let rect = Rect::from_center_size(center, vec2(size, size));
    let base = if pal.dark {
        Color32::from_white_alpha(10)
    } else {
        Color32::from_black_alpha(8)
    };
    ui.painter().rect_filled(rect, size * 0.28, base);
    if t > 0.0 {
        ui.painter()
            .rect_filled(rect, size * 0.28, pal.accent.gamma_multiply(0.14 * t));
    }
}

/// Une carte de dossier : icône, nom et emplacement.
struct Tile<'a> {
    /// Source de l'icône shell (le dossier lui-même, ou un dossier shell).
    icon: &'a Path,
    fallback: &'a str,
    name: &'a str,
    detail: &'a str,
}

/// Dessine une carte de dossier ; renvoie la réponse pour ses actions.
fn tile(ui: &mut Ui, f: &mut Fx<'_>, w: f32, t: &Tile<'_>) -> egui::Response {
    let pal = f.pal;
    let (rect, r, h) = card(ui, f, vec2(w, 64.0));
    if !ui.is_rect_visible(rect) {
        return r;
    }
    let center = pos2(rect.left() + 34.0, rect.center().y);
    icon_well(ui, f, center, 44.0, h);
    let color = if t.fallback == glyph::FOLDER {
        pal.folder
    } else {
        pal.text2
    };
    super::items::shell_icon(ui, f, t.icon, center, 28.0, t.fallback, color);
    f.vs.fallbacks.scan(t.name);
    let tr = Rect::from_min_max(
        pos2(rect.left() + 66.0, rect.top()),
        pos2(rect.right() - 12.0, rect.bottom()),
    );
    let p = ui.painter().with_clip_rect(tr);
    p.text(
        pos2(tr.left(), rect.center().y - 9.0),
        Align2::LEFT_CENTER,
        t.name,
        semibold(13.5),
        pal.text,
    );
    p.text(
        pos2(tr.left(), rect.center().y + 10.0),
        Align2::LEFT_CENTER,
        t.detail,
        FontId::proportional(11.5),
        pal.text3,
    );
    r
}

/// Grille de cartes, `per_row` par ligne.
fn grid<T>(ui: &mut Ui, items: &[T], per_row: usize, mut draw: impl FnMut(&mut Ui, &T)) {
    for chunk in items.chunks(per_row) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            for it in chunk {
                draw(ui, it);
            }
        });
        ui.add_space(GAP);
    }
}

fn parent_text(p: &Path) -> String {
    p.parent()
        .map(|x| x.display().to_string())
        .unwrap_or_default()
}

/// Dossiers épinglés ; `recycle` : la Corbeille en plus (page Accès rapide).
fn quick_access(ui: &mut Ui, f: &mut Fx<'_>, width: f32, recycle: bool) {
    let state = f.state;
    let pins = &state.settings.pinned;
    if pins.is_empty() {
        empty_state(
            ui,
            f,
            width,
            glyph::PIN,
            "Aucun dossier épinglé",
            "Clic droit sur un dossier › Épingler à l'accès rapide.",
        );
        ui.add_space(GAP);
    }
    let recycle_path = PathBuf::from(fx_app::history::RECYCLE_BIN_ID);
    let mut items: Vec<Option<&PathBuf>> = pins.iter().map(Some).collect();
    if recycle {
        items.push(None);
    }
    let (per_row, w) = fluid(width, 220.0, 320.0);
    grid(ui, &items, per_row, |ui, it| match it {
        Some(p) => {
            let name = display_name(p);
            let parent = parent_text(p);
            let known = state.known.iter().find(|(_, kp)| kp == *p).is_some();
            let r = tile(
                ui,
                f,
                w,
                &Tile {
                    icon: p,
                    fallback: glyph::FOLDER,
                    name: &name,
                    detail: if known { "Dossier système" } else { &parent },
                },
            );
            folder_actions(f, &r, p, true);
        }
        None => {
            let r = tile(
                ui,
                f,
                w,
                &Tile {
                    icon: &recycle_path,
                    fallback: glyph::RECYCLE,
                    name: "Corbeille",
                    detail: "Éléments supprimés",
                },
            );
            if r.clicked() {
                f.send(Msg::Navigate(Location::RecycleBin));
            }
            if r.middle_clicked() {
                f.send(Msg::OpenInNewTab(Location::RecycleBin));
            }
        }
    });
}

/// Clic, clic du milieu et menu d'une carte de dossier.
fn folder_actions(f: &mut Fx<'_>, r: &egui::Response, p: &Path, pinned: bool) {
    if r.clicked() {
        f.send(Msg::Navigate(Location::Dir(p.to_path_buf())));
    }
    if r.middle_clicked() {
        f.send(Msg::OpenInNewTab(Location::Dir(p.to_path_buf())));
    }
    r.context_menu(|ui| {
        widgets::menu_appear(ui);
        ui.set_min_width(220.0);
        if ui
            .button(widgets::menu_entry(
                glyph::ADD,
                "Ouvrir dans un nouvel onglet",
                &f.pal,
            ))
            .clicked()
        {
            f.send(Msg::OpenInNewTab(Location::Dir(p.to_path_buf())));
            ui.close();
        }
        if pinned {
            if ui
                .button(widgets::menu_entry(glyph::PIN, "Désépingler", &f.pal))
                .clicked()
            {
                f.send(Msg::Unpin(p.to_path_buf()));
                ui.close();
            }
        } else if !f.state.settings.pinned.iter().any(|x| x == p)
            && ui
                .button(widgets::menu_entry(
                    glyph::PIN,
                    "Épingler à l'accès rapide",
                    &f.pal,
                ))
                .clicked()
        {
            f.send(Msg::Pin(p.to_path_buf()));
            ui.close();
        }
        ui.separator();
        if ui
            .button(widgets::menu_entry(glyph::INFO, "Propriétés", &f.pal))
            .clicked()
        {
            f.send(Msg::Properties(p.to_path_buf()));
            ui.close();
        }
    });
}

/// Dossiers de l'utilisateur (page Ce PC), dans l'ordre de l'Explorateur.
fn known_folders(f: &Fx<'_>) -> Vec<(KnownFolder, PathBuf)> {
    const ORDER: [KnownFolder; 6] = [
        KnownFolder::Desktop,
        KnownFolder::Documents,
        KnownFolder::Downloads,
        KnownFolder::Pictures,
        KnownFolder::Music,
        KnownFolder::Videos,
    ];
    ORDER
        .iter()
        .filter_map(|k| {
            f.state
                .known
                .iter()
                .find(|(kk, _)| kk == k)
                .map(|(k, p)| (*k, p.clone()))
        })
        .collect()
}

fn folder_tiles(ui: &mut Ui, f: &mut Fx<'_>, width: f32, folders: &[(KnownFolder, PathBuf)]) {
    let (per_row, w) = fluid(width, 220.0, 320.0);
    grid(ui, folders, per_row, |ui, (_, p)| {
        let name = display_name(p);
        let parent = parent_text(p);
        let r = tile(
            ui,
            f,
            w,
            &Tile {
                icon: p,
                fallback: glyph::FOLDER,
                name: &name,
                detail: &parent,
            },
        );
        folder_actions(f, &r, p, false);
    });
}

fn wsl(ui: &mut Ui, f: &mut Fx<'_>, width: f32) {
    let state = f.state;
    if state.wsl.is_empty() {
        empty_state(
            ui,
            f,
            width,
            glyph::LINUX,
            "Aucune distribution",
            "Les distributions Linux installées avec WSL apparaîtront ici.",
        );
        return;
    }
    let icon = PathBuf::from(LINUX_ID);
    let (per_row, w) = fluid(width, 220.0, 320.0);
    grid(ui, &state.wsl, per_row, |ui, name| {
        let path = PathBuf::from(format!(r"\\wsl.localhost\{name}"));
        let detail = path.display().to_string();
        let r = tile(
            ui,
            f,
            w,
            &Tile {
                icon: &icon,
                fallback: glyph::LINUX,
                name,
                detail: &detail,
            },
        );
        folder_actions(f, &r, &path, false);
    });
}

/// Nature d'un lecteur, en clair.
fn drive_kind(k: DriveKind) -> &'static str {
    match k {
        DriveKind::Fixed => "Disque local",
        DriveKind::Removable => "Amovible",
        DriveKind::Network => "Réseau",
        DriveKind::Optical => "Optique",
        DriveKind::Ram => "Disque RAM",
        DriveKind::Unknown => "Lecteur",
    }
}

fn drives(ui: &mut Ui, f: &mut Fx<'_>, width: f32) {
    let state = f.state;
    if state.drives.is_empty() {
        ui.spinner();
        return;
    }
    let (per_row, w) = fluid(width, 280.0, 420.0);
    grid(ui, &state.drives, per_row, |ui, d| {
        let pal = f.pal;
        let (rect, r, t) = card(ui, f, vec2(w, 96.0));
        if ui.is_rect_visible(rect) {
            let g = match d.kind {
                DriveKind::Network => glyph::NETWORK,
                DriveKind::Removable => glyph::USB,
                DriveKind::Optical => glyph::DISC,
                _ => glyph::DRIVE,
            };
            let center = pos2(rect.left() + 36.0, rect.top() + 36.0);
            icon_well(ui, f, center, 48.0, t);
            super::items::shell_icon(ui, f, &d.root, center, 32.0, g, pal.text2);
            let x = rect.left() + 72.0;
            let right = rect.right() - 16.0;
            let label = drive_label(d);
            f.vs.fallbacks.scan(&label);
            let used = (d.total > 0).then(|| 1.0 - d.free as f32 / d.total as f32);
            let pct_w = if used.is_some() { 48.0 } else { 0.0 };
            let name_rect =
                Rect::from_min_max(pos2(x, rect.top()), pos2(right - pct_w, rect.bottom()));
            ui.painter().with_clip_rect(name_rect).text(
                pos2(x, rect.top() + 24.0),
                Align2::LEFT_CENTER,
                label,
                semibold(14.0),
                pal.text,
            );
            match used {
                Some(used) => {
                    ui.painter().text(
                        pos2(right, rect.top() + 24.0),
                        Align2::RIGHT_CENTER,
                        format!("{:.0} %", used * 100.0),
                        semibold(13.0),
                        widgets::space_color(used, &pal),
                    );
                    let bar = Rect::from_min_max(
                        pos2(x, rect.top() + 42.0),
                        pos2(right, rect.top() + 51.0),
                    );
                    widgets::space_bar(ui, r.id.with("space"), bar, used, &pal);
                    ui.painter().with_clip_rect(rect).text(
                        pos2(x, rect.top() + 72.0),
                        Align2::LEFT_CENTER,
                        if d.label.is_empty() {
                            format!("{} libres sur {}", human(d.free), human(d.total))
                        } else {
                            format!(
                                "{} · {} libres sur {}",
                                drive_kind(d.kind),
                                human(d.free),
                                human(d.total)
                            )
                        },
                        FontId::proportional(11.5),
                        pal.text2,
                    );
                }
                None => {
                    ui.painter().text(
                        pos2(x, rect.top() + 50.0),
                        Align2::LEFT_CENTER,
                        drive_kind(d.kind),
                        FontId::proportional(11.5),
                        pal.text2,
                    );
                }
            }
        }
        if r.clicked() {
            f.send(Msg::Navigate(Location::Dir(d.root.clone())));
        }
        if r.middle_clicked() {
            f.send(Msg::OpenInNewTab(Location::Dir(d.root.clone())));
        }
        r.context_menu(|ui| {
            widgets::menu_appear(ui);
            ui.set_min_width(220.0);
            if ui
                .button(widgets::menu_entry(
                    glyph::ADD,
                    "Ouvrir dans un nouvel onglet",
                    &f.pal,
                ))
                .clicked()
            {
                f.send(Msg::OpenInNewTab(Location::Dir(d.root.clone())));
                ui.close();
            }
            if ui
                .button(widgets::menu_entry(glyph::PIE, "Analyser l'espace", &f.pal))
                .clicked()
            {
                f.send(Msg::AnalyzeSpace(d.root.clone()));
                ui.close();
            }
            ui.separator();
            if ui
                .button(widgets::menu_entry(glyph::INFO, "Propriétés", &f.pal))
                .clicked()
            {
                f.send(Msg::Properties(d.root.clone()));
                ui.close();
            }
        });
    });
}

fn tags(ui: &mut Ui, f: &mut Fx<'_>) {
    let pal = f.pal;
    let state = f.state;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
        for t in &state.tags.list {
            let n = state.tags.count(t.id);
            let [cr, cg, cb] = t.color;
            let tc = Color32::from_rgb(cr, cg, cb);
            let galley =
                ui.painter()
                    .layout_no_wrap(t.name.clone(), FontId::proportional(13.0), pal.text);
            let count = ui
                .painter()
                .layout_no_wrap(n.to_string(), semibold(11.0), pal.text2);
            let w = galley.size().x + count.size().x + 62.0;
            let (rect, r) = ui.allocate_exact_size(vec2(w, 34.0), Sense::click());
            let hover = ui
                .ctx()
                .animate_bool_with_time(r.id.with("h"), r.hovered(), 0.1);
            let p = ui.painter();
            p.rect_filled(rect, 17.0, pal.card);
            p.rect_filled(rect, 17.0, tc.gamma_multiply(0.08 + 0.10 * hover));
            p.rect_stroke(
                rect,
                17.0,
                Stroke::new(1.0, crate::theme::mix(pal.stroke_strong, tc, 0.4 * hover)),
                StrokeKind::Inside,
            );
            widgets::tag_icon(ui, pos2(rect.left() + 18.0, rect.center().y), 14.0, t.color);
            ui.painter().galley(
                pos2(rect.left() + 31.0, rect.center().y - galley.size().y / 2.0),
                galley,
                pal.text,
            );
            let badge = Rect::from_center_size(
                pos2(
                    rect.right() - 10.0 - (count.size().x + 12.0) / 2.0,
                    rect.center().y,
                ),
                vec2(count.size().x + 12.0, 20.0),
            );
            ui.painter().rect_filled(badge, 10.0, pal.hover);
            ui.painter()
                .galley(badge.center() - count.size() / 2.0, count, pal.text2);
            if r.clicked() {
                f.send(Msg::Navigate(Location::Tag(t.id)));
            }
            if r.middle_clicked() {
                f.send(Msg::OpenInNewTab(Location::Tag(t.id)));
            }
        }
    });
}

fn recent(ui: &mut Ui, f: &mut Fx<'_>, width: f32) {
    let pal = f.pal;
    let state = f.state;
    let items = &state.recent;
    if items.is_empty() {
        empty_state(
            ui,
            f,
            width,
            glyph::HISTORY,
            "Aucun fichier récent",
            "Les fichiers que vous ouvrez dans Windows apparaîtront ici.",
        );
        return;
    }
    const ROW: f32 = 40.0;
    let top = ui.cursor().top();
    let total_h = items.len() as f32 * ROW + 12.0;
    let bg = Rect::from_min_size(pos2(ui.cursor().left(), top), vec2(width, total_h));
    let p = ui.painter();
    p.add(
        egui::Shadow {
            offset: [0, 1],
            blur: 6,
            spread: 0,
            color: Color32::from_black_alpha(if pal.dark { 40 } else { 10 }),
        }
        .as_shape(bg, CornerRadius::same(RADIUS as u8)),
    );
    p.rect_filled(bg, RADIUS, pal.card);
    p.rect_stroke(bg, RADIUS, Stroke::new(1.0, pal.stroke), StrokeKind::Inside);
    ui.add_space(6.0);
    let now = fx_win::time::now_filetime();
    let path_col = width > 620.0;
    for (i, it) in items.iter().enumerate() {
        let (rect, r) = ui.allocate_exact_size(vec2(width, ROW), Sense::click());
        if !ui.is_rect_visible(rect) {
            continue;
        }
        let row = rect.shrink2(vec2(6.0, 1.0));
        widgets::hover_fill(ui, &r, row, &pal, 6.0);
        if i > 0 {
            ui.painter().hline(
                (rect.left() + 48.0)..=(rect.right() - 16.0),
                rect.top(),
                Stroke::new(1.0, pal.stroke.gamma_multiply(0.6)),
            );
        }
        super::items::shell_icon(
            ui,
            f,
            &it.path,
            pos2(rect.left() + 28.0, rect.center().y),
            20.0,
            glyph::FILE,
            pal.text3,
        );
        f.vs.fallbacks.scan(&it.name);
        let name_end = if path_col {
            rect.left() + width * 0.45
        } else {
            rect.right() - 130.0
        };
        let tr = Rect::from_x_y_ranges((rect.left() + 50.0)..=name_end, rect.y_range());
        ui.painter().with_clip_rect(tr).text(
            pos2(tr.left(), rect.center().y),
            Align2::LEFT_CENTER,
            &it.name,
            FontId::proportional(13.5),
            pal.text,
        );
        if path_col {
            let folder = parent_text(&it.path);
            let pr =
                Rect::from_x_y_ranges((name_end + 16.0)..=(rect.right() - 140.0), rect.y_range());
            ui.painter().with_clip_rect(pr).text(
                pos2(pr.left(), rect.center().y),
                Align2::LEFT_CENTER,
                folder,
                FontId::proportional(12.0),
                pal.text3,
            );
        }
        ui.painter().text(
            pos2(rect.right() - 18.0, rect.center().y),
            Align2::RIGHT_CENTER,
            relative_time(now, it.modified),
            FontId::proportional(12.0),
            pal.text2,
        );
        if r.clicked() {
            f.send(Msg::OpenPath(it.path.clone()));
        }
    }
    ui.add_space(6.0);
}

/// État vide d'une section : carte en pointillés discrets, pictogramme, titre et explication.
fn empty_state(ui: &mut Ui, f: &Fx<'_>, width: f32, g: &str, title: &str, hint: &str) {
    let pal = f.pal;
    let (rect, _) = ui.allocate_exact_size(vec2(width, 76.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, RADIUS, pal.hover.gamma_multiply(0.6));
    p.rect_stroke(
        rect,
        RADIUS,
        Stroke::new(1.0, pal.stroke),
        StrokeKind::Inside,
    );
    let c = pos2(rect.left() + 38.0, rect.center().y);
    p.rect_filled(
        Rect::from_center_size(c, vec2(40.0, 40.0)),
        12.0,
        pal.accent.gamma_multiply(0.14),
    );
    p.text(c, Align2::CENTER_CENTER, g, icon_font(17.0), pal.accent);
    let x = rect.left() + 72.0;
    p.text(
        pos2(x, rect.center().y - 9.0),
        Align2::LEFT_CENTER,
        title,
        semibold(13.5),
        pal.text,
    );
    p.text(
        pos2(x, rect.center().y + 10.0),
        Align2::LEFT_CENTER,
        hint,
        FontId::proportional(12.0),
        pal.text2,
    );
}

/// « à l'instant », « il y a 5 min », « hier »… à partir de FILETIME.
pub(crate) fn relative_time(now: i64, t: i64) -> String {
    let secs = (now - t) / 10_000_000;
    match secs {
        s if s < 60 => "à l'instant".into(),
        s if s < 3600 => format!("il y a {} min", s / 60),
        s if s < 86_400 => format!("il y a {} h", s / 3600),
        s if s < 2 * 86_400 => "hier".into(),
        s if s < 30 * 86_400 => format!("il y a {} jours", s / 86_400),
        _ => fx_win::time::filetime_to_local(t).map_or_else(String::new, |d| {
            format!("{:02}/{:02}/{}", d.day, d.month, d.year)
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::weekday;

    #[test]
    fn jour_de_la_semaine() {
        assert_eq!(weekday(2026, 12, 5), 6); // samedi
        assert_eq!(weekday(2024, 2, 29), 4); // jeudi
        assert_eq!(weekday(2000, 1, 1), 6); // samedi
    }
}
