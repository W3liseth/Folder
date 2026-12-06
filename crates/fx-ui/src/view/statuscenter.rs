//! Centre d'état : bouton de la barre de navigation (à côté de Rechercher et de la palette)
//! et son panneau déroulant — opérations en cours (progression, annulation) puis historique
//! des opérations terminées, effaçable. Il s'ouvre seul au début d'une copie, d'un
//! déplacement ou d'une suppression et se referme alors seul après la fin des opérations,
//! s'il n'a pas été survolé.

use std::f32::consts::TAU;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align2, Area, Color32, FontId, Frame, Id, Order, Rect, Sense, Shape, Stroke, StrokeKind,
    Ui, pos2, vec2,
};
use fx_app::ops::{OpKind, OpRecord, OpStatus, Operation};
use fx_app::{Msg, state::AppState};
use fx_commands::CommandId;

use super::Fx;
use crate::theme::{Palette, glyph, icon_font, semibold};
use crate::widgets;

/// Bouton du centre d'état. Pendant une opération, un anneau autour du glyphe montre la
/// progression moyenne ; un point rouge signale un échec pas encore vu.
pub fn button(ui: &mut Ui, f: &mut Fx<'_>, size: egui::Vec2) {
    let pal = f.pal;
    let cmd = CommandId::StatusCenter;
    let open = f.state.show_status_center;
    let running = f.state.ops.len();
    let tip = match running {
        0 => cmd.label().to_owned(),
        1 => format!("{} — 1 opération en cours", cmd.label()),
        n => format!("{} — {n} opérations en cours", cmd.label()),
    };
    let r = widgets::icon_button(ui, &pal, cmd.glyph(), &tip, true, size);
    f.vs.status_anchor = Some(r.rect);
    if open {
        ui.painter()
            .rect_filled(r.rect.shrink(1.0), 4.0, pal.selection);
        ui.painter().text(
            r.rect.center(),
            Align2::CENTER_CENTER,
            cmd.glyph(),
            icon_font(14.0),
            pal.accent,
        );
    }
    if running > 0 {
        ring(ui, &pal, r.rect.center(), 12.5, progress(f.state));
    } else if f.state.op_history.has_unseen_failure() {
        let c = r.rect.center() + vec2(7.0, -7.0);
        ui.painter().circle_filled(c, 4.0, pal.danger);
        ui.painter()
            .circle_stroke(c, 4.0, Stroke::new(1.5, pal.layer));
    }
    if r.clicked() {
        f.cmd(cmd);
    }
}

/// Progression moyenne des opérations en cours dont le total est connu.
fn progress(state: &AppState) -> Option<f32> {
    let (sum, n) = state
        .ops
        .iter()
        .filter_map(Operation::fraction)
        .fold((0.0, 0u32), |(s, n), p| (s + p, n + 1));
    (n > 0).then(|| sum / n as f32)
}

/// Anneau de progression (piste + arc depuis midi). Sans total connu, la piste seule, en
/// accent : pas d'animation continue (repaint réactif).
fn ring(ui: &Ui, pal: &Palette, c: egui::Pos2, radius: f32, frac: Option<f32>) {
    let p = ui.painter();
    let Some(frac) = frac else {
        p.circle_stroke(c, radius, Stroke::new(2.0, pal.accent.gamma_multiply(0.45)));
        return;
    };
    p.circle_stroke(c, radius, Stroke::new(2.0, pal.stroke_strong));
    let frac = frac.clamp(0.04, 1.0);
    let n = ((40.0 * frac) as usize).max(3);
    let pts: Vec<egui::Pos2> = (0..=n)
        .map(|i| {
            let a = -TAU / 4.0 + TAU * frac * i as f32 / n as f32;
            c + radius * vec2(a.cos(), a.sin())
        })
        .collect();
    p.add(Shape::line(pts, Stroke::new(2.0, pal.accent)));
}

/// Fermeture automatique du centre d'état ouvert par une opération, après la fin de
/// toutes les opérations, s'il n'a pas été survolé.
const AUTO_CLOSE: Duration = Duration::from_secs(4);
/// Marges intérieures du panneau.
const PAD: f32 = 16.0;

/// Panneau déroulant, ancré sous le bouton : en-tête (résumé, effacer, fermer), opérations
/// en cours en cartes, puis opérations terminées.
pub fn draw(ctx: &egui::Context, f: &mut Fx<'_>) {
    if !f.state.show_status_center {
        f.vs.status_done_at = None;
        return;
    }
    let pal = f.pal;
    let screen = ctx.content_rect();
    let anchor = f.vs.status_anchor.unwrap_or_else(|| {
        Rect::from_min_size(
            pos2(screen.right() - 48.0, screen.top() + 40.0),
            vec2(36.0, 34.0),
        )
    });
    let width = (screen.width() - 32.0).clamp(340.0, 480.0);
    let max_h = (screen.bottom() - anchor.bottom() - 160.0).clamp(160.0, 640.0);
    let area = Area::new(Id::unique("status-center"))
        .order(Order::Foreground)
        .fixed_pos(pos2(anchor.right(), anchor.bottom() + 6.0))
        .pivot(Align2::RIGHT_TOP)
        .show(ctx, |ui| {
            widgets::menu_appear(ui);
            Frame::popup(ui.style())
                .corner_radius(12)
                .inner_margin(0)
                .show(ui, |ui| {
                    ui.set_width(width);
                    // La zone d'une `Area` hérite de la taille de l'image précédente : sans
                    // cela, la liste reste bornée à la hauteur de son premier affichage.
                    ui.set_max_height(max_h + 80.0);
                    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                    header(ui, f, width);
                    let running = &f.state.ops;
                    let history = &f.state.op_history;
                    if running.is_empty() && history.is_empty() {
                        empty(ui, f, width);
                        return;
                    }
                    egui::ScrollArea::vertical()
                        .max_height(max_h)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                            let inner = width - 2.0 * PAD;
                            if !running.is_empty() {
                                section(ui, &pal, "En cours", running.len());
                                for op in running.iter().rev() {
                                    pad(ui, |ui| running_card(ui, f, op, inner));
                                    ui.add_space(8.0);
                                }
                            }
                            if !history.is_empty() {
                                section(ui, &pal, "Terminées", history.len());
                                let today =
                                    fx_win::time::filetime_to_local(fx_win::time::now_filetime());
                                for (i, r) in history.iter().enumerate() {
                                    pad(ui, |ui| history_row(ui, f, r, today, inner, i > 0));
                                }
                            }
                            ui.add_space(10.0);
                        });
                });
        });
    let rect = area.response.rect;
    auto_close(ctx, f, rect);
    // Clic hors du panneau (et hors du bouton, qui le referme lui-même) : fermeture.
    if ctx.input(|i| {
        i.pointer.any_pressed()
            && i.pointer
                .interact_pos()
                .is_some_and(|p| !rect.contains(p) && !anchor.contains(p))
    }) {
        f.send(Msg::CloseOverlays);
    }
}

/// Centre d'état ouvert par une opération : refermé [`AUTO_CLOSE`] après la fin de toutes
/// les opérations, sauf s'il a été survolé entre-temps (il reste alors ouvert).
fn auto_close(ctx: &egui::Context, f: &mut Fx<'_>, rect: Rect) {
    if !f.state.status_center_auto {
        f.vs.status_done_at = None;
        return;
    }
    if ctx.pointer_hover_pos().is_some_and(|p| rect.contains(p)) {
        f.vs.status_done_at = None;
        f.send(Msg::KeepStatusCenter);
        return;
    }
    if !f.state.ops.is_empty() {
        f.vs.status_done_at = None;
        return;
    }
    let done = *f.vs.status_done_at.get_or_insert_with(Instant::now);
    match AUTO_CLOSE.checked_sub(done.elapsed()) {
        Some(left) if !left.is_zero() => ctx.request_repaint_after(left),
        _ => {
            f.vs.status_done_at = None;
            f.send(Msg::CloseOverlays);
        }
    }
}

/// Contenu en retrait des marges du panneau.
fn pad(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.add_space(PAD);
        ui.vertical(add);
    });
}

/// Pastille d'icône : carré arrondi teinté de `color`, glyphe de cette couleur.
fn badge(ui: &Ui, center: egui::Pos2, size: f32, g: &str, color: Color32) {
    let rect = Rect::from_center_size(center, vec2(size, size));
    ui.painter()
        .rect_filled(rect, size * 0.3, color.gamma_multiply(0.16));
    ui.painter().text(
        center,
        Align2::CENTER_CENTER,
        g,
        icon_font(size * 0.42),
        color,
    );
}

/// Petit bouton à glyphe dessiné dans une ligne ; renvoie vrai s'il est cliqué.
fn mini_button(ui: &Ui, pal: &Palette, id: Id, center: egui::Pos2, g: &str, tip: &str) -> bool {
    let rect = Rect::from_center_size(center, vec2(26.0, 26.0));
    let r = ui.interact(rect, id, Sense::click());
    widgets::hover_fill(ui, &r, rect, pal, 6.0);
    ui.painter().text(
        center,
        Align2::CENTER_CENTER,
        g,
        icon_font(11.0),
        if r.hovered() { pal.text } else { pal.text2 },
    );
    r.on_hover_text(tip).clicked()
}

fn header(ui: &mut Ui, f: &mut Fx<'_>, width: f32) {
    let pal = f.pal;
    let (rect, _) = ui.allocate_exact_size(vec2(width, 68.0), Sense::hover());
    let p = ui.painter();
    // Pictogramme d'accent avec reflet, comme le bandeau de l'accueil.
    let tile = Rect::from_center_size(
        pos2(rect.left() + PAD + 18.0, rect.center().y),
        vec2(36.0, 36.0),
    );
    widgets::glow(ui, tile, 10.0, pal.accent.gamma_multiply(0.3), 10.0);
    p.rect_filled(tile, 10.0, pal.accent);
    p.rect_filled(
        Rect::from_min_max(
            tile.min + vec2(4.0, 2.0),
            pos2(tile.right() - 4.0, tile.center().y - 1.0),
        ),
        7.0,
        Color32::from_white_alpha(40),
    );
    let running = f.state.ops.len();
    let g = if running > 0 {
        glyph::SYNC
    } else {
        CommandId::StatusCenter.glyph()
    };
    p.text(
        tile.center(),
        Align2::CENTER_CENTER,
        g,
        icon_font(16.0),
        pal.on_accent,
    );
    let x = tile.right() + 12.0;
    p.text(
        pos2(x, rect.center().y - 9.0),
        Align2::LEFT_CENTER,
        "Centre d'état",
        semibold(15.0),
        pal.text,
    );
    let summary = match (running, progress(f.state)) {
        (0, _) if f.state.op_history.is_empty() => "Aucune opération".to_owned(),
        (0, _) => "Toutes les opérations sont terminées".to_owned(),
        (1, Some(p)) => format!("1 opération en cours · {:.0} %", p * 100.0),
        (1, None) => "1 opération en cours".to_owned(),
        (n, Some(p)) => format!("{n} opérations en cours · {:.0} %", p * 100.0),
        (n, None) => format!("{n} opérations en cours"),
    };
    p.text(
        pos2(x, rect.center().y + 10.0),
        Align2::LEFT_CENTER,
        summary,
        FontId::proportional(12.0),
        pal.text2,
    );
    let close = pos2(rect.right() - PAD - 13.0, rect.center().y);
    if mini_button(
        ui,
        &pal,
        Id::unique("sc-close"),
        close,
        glyph::CLOSE,
        "Fermer",
    ) {
        f.send(Msg::CloseOverlays);
    }
    if !f.state.op_history.is_empty()
        && mini_button(
            ui,
            &pal,
            Id::unique("sc-clear"),
            close - vec2(32.0, 0.0),
            glyph::BROOM,
            "Effacer les opérations terminées",
        )
    {
        f.cmd(CommandId::ClearOperationHistory);
    }
    ui.painter().hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        Stroke::new(1.0, pal.stroke),
    );
}

/// Titre de groupe (« En cours », « Terminées ») et nombre d'opérations.
fn section(ui: &mut Ui, pal: &Palette, title: &str, n: usize) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
    let p = ui.painter();
    let g = p.layout_no_wrap(title.to_uppercase(), semibold(11.0), pal.text3);
    let w = g.size().x;
    let y = rect.bottom() - 11.0;
    p.galley(pos2(rect.left() + PAD, y - g.size().y / 2.0), g, pal.text3);
    p.text(
        pos2(rect.left() + PAD + w + 8.0, y),
        Align2::LEFT_CENTER,
        n.to_string(),
        semibold(11.0),
        pal.text3,
    );
    ui.add_space(4.0);
}

fn kind_glyph(k: OpKind) -> &'static str {
    match k {
        OpKind::Copy => glyph::COPY,
        OpKind::Move => glyph::CUT,
        OpKind::Delete => glyph::DELETE,
        OpKind::Rename => glyph::RENAME,
        OpKind::Create => glyph::NEW,
        OpKind::Compress | OpKind::Extract => glyph::ZIP,
        OpKind::Restore => glyph::UNDELETE,
    }
}

/// Carte d'une opération en cours : nature, titre, pourcentage, barre, élément courant et
/// temps restant, bouton d'annulation.
fn running_card(ui: &mut Ui, f: &mut Fx<'_>, op: &Operation, width: f32) {
    let pal = f.pal;
    let (rect, _) = ui.allocate_exact_size(vec2(width, 86.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 10.0, pal.layer);
    p.rect_stroke(
        rect,
        10.0,
        Stroke::new(1.0, pal.accent.gamma_multiply(0.35)),
        StrokeKind::Inside,
    );
    let color = if op.kind() == OpKind::Delete {
        pal.danger
    } else {
        pal.accent
    };
    badge(
        ui,
        pos2(rect.left() + 28.0, rect.top() + 28.0),
        34.0,
        kind_glyph(op.kind()),
        color,
    );
    let x = rect.left() + 54.0;
    let right = rect.right() - 14.0;
    let frac = op.fraction();
    let cancel = pos2(right - 11.0, rect.top() + 22.0);
    let pct_w = if frac.is_some() { 44.0 } else { 0.0 };
    let title = Rect::from_min_max(
        pos2(x, rect.top()),
        pos2(cancel.x - 16.0 - pct_w, rect.top() + 40.0),
    );
    ui.painter().with_clip_rect(title).text(
        pos2(x, rect.top() + 22.0),
        Align2::LEFT_CENTER,
        &op.title,
        semibold(13.0),
        pal.text,
    );
    if let Some(frac) = frac {
        ui.painter().text(
            pos2(cancel.x - 16.0, rect.top() + 22.0),
            Align2::RIGHT_CENTER,
            format!("{:.0} %", frac * 100.0),
            semibold(12.5),
            color,
        );
    }
    if mini_button(
        ui,
        &pal,
        Id::unique(("sc-cancel", op.id)),
        cancel,
        glyph::CANCEL,
        "Annuler l'opération",
    ) {
        f.send(Msg::CancelOp(op.id));
    }
    let bar = Rect::from_min_max(pos2(x, rect.top() + 40.0), pos2(right, rect.top() + 46.0));
    match frac {
        Some(frac) => widgets::glass_bar(ui, bar, frac, color, &pal),
        None => widgets::progress(ui, bar, None, color, pal.stroke_strong),
    }
    let elapsed = op.started.elapsed().as_secs_f32();
    let eta = frac
        .filter(|p| *p > 0.02 && elapsed > 1.0)
        .map(|p| format!("environ {}", eta(elapsed / p - elapsed)));
    let y = rect.top() + 66.0;
    let eta_w = eta.as_ref().map_or(0.0, |e| {
        let w = ui
            .painter()
            .layout_no_wrap(e.clone(), FontId::proportional(11.5), pal.text2)
            .size()
            .x;
        ui.painter().text(
            pos2(right, y),
            Align2::RIGHT_CENTER,
            e,
            FontId::proportional(11.5),
            pal.text2,
        );
        w + 12.0
    });
    let detail = if op.current.is_empty() {
        "Préparation…".to_owned()
    } else {
        op.current.clone()
    };
    let clip = Rect::from_min_max(pos2(x, y - 10.0), pos2(right - eta_w, y + 10.0));
    ui.painter().with_clip_rect(clip).text(
        pos2(x, y),
        Align2::LEFT_CENTER,
        detail,
        FontId::proportional(11.5),
        pal.text3,
    );
}

/// Ligne d'une opération terminée : état en pastille, titre, heure, durée, nombre
/// d'éléments, erreur éventuelle ; croix au survol pour la retirer.
fn history_row(
    ui: &mut Ui,
    f: &mut Fx<'_>,
    r: &OpRecord,
    today: Option<fx_win::time::LocalTime>,
    width: f32,
    separator: bool,
) {
    let pal = f.pal;
    let (g, c, status) = match &r.status {
        OpStatus::Done => (glyph::CHECK, pal.success, "Terminé"),
        OpStatus::Cancelled => (glyph::CANCEL, pal.text3, "Annulé"),
        OpStatus::Failed(_) => (glyph::ERROR, pal.danger, "Échec"),
        OpStatus::Running => (glyph::SYNC, pal.accent, "En cours"),
    };
    let error = match &r.status {
        OpStatus::Failed(e) => Some(e.as_str()),
        _ => None,
    };
    let h = if error.is_some() { 72.0 } else { 54.0 };
    let (rect, resp) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
    let hovered = resp.contains_pointer();
    if hovered {
        ui.painter()
            .rect_filled(rect.expand2(vec2(6.0, 0.0)), 8.0, pal.hover);
    } else if separator {
        ui.painter().hline(
            (rect.left() + 44.0)..=rect.right(),
            rect.top(),
            Stroke::new(1.0, pal.stroke.gamma_multiply(0.7)),
        );
    }
    let top = rect.top() + 27.0;
    badge(ui, pos2(rect.left() + 15.0, top), 30.0, g, c);
    let x = rect.left() + 42.0;
    let right = rect.right() - 34.0;
    let clip = Rect::from_min_max(pos2(x, rect.top()), pos2(right, rect.bottom()));
    let p = ui.painter().with_clip_rect(clip);
    p.text(
        pos2(x, top - 9.0),
        Align2::LEFT_CENTER,
        &r.title,
        FontId::proportional(13.0),
        pal.text,
    );
    let mut meta = format!("{status} · {}", when(r.ended, today));
    if r.duration >= Duration::from_secs(1) {
        meta = format!("{meta} · {}", duration(r.duration));
    }
    if r.items > 1 {
        meta = format!("{meta} · {} éléments", r.items);
    }
    p.text(
        pos2(x, top + 10.0),
        Align2::LEFT_CENTER,
        meta,
        FontId::proportional(11.5),
        pal.text2,
    );
    if let Some(e) = error {
        p.text(
            pos2(x, top + 29.0),
            Align2::LEFT_CENTER,
            e,
            FontId::proportional(11.5),
            pal.danger,
        );
    }
    if hovered
        && mini_button(
            ui,
            &pal,
            Id::unique(("sc-dismiss", r.id)),
            pos2(rect.right() - 13.0, top),
            glyph::CLOSE,
            "Retirer de l'historique",
        )
    {
        f.send(Msg::DismissOp(r.id));
    }
    if let Some(e) = error {
        resp.on_hover_text(e);
    }
}

/// Aucune opération : pictogramme, titre et explication centrés.
fn empty(ui: &mut Ui, f: &Fx<'_>, width: f32) {
    let pal = f.pal;
    let (rect, _) = ui.allocate_exact_size(vec2(width, 150.0), Sense::hover());
    let c = pos2(rect.center().x, rect.top() + 48.0);
    badge(ui, c, 48.0, glyph::HISTORY, pal.accent);
    let p = ui.painter();
    p.text(
        pos2(c.x, rect.top() + 94.0),
        Align2::CENTER_CENTER,
        "Aucune opération",
        semibold(13.5),
        pal.text,
    );
    p.text(
        pos2(c.x, rect.top() + 116.0),
        Align2::CENTER_CENTER,
        "Les copies, déplacements et suppressions apparaîtront ici.",
        FontId::proportional(12.0),
        pal.text2,
    );
}

/// Heure de fin : « 14:32 » aujourd'hui, « 27/10 14:32 » sinon.
fn when(ended: i64, today: Option<fx_win::time::LocalTime>) -> String {
    let Some(t) = fx_win::time::filetime_to_local(ended) else {
        return String::new();
    };
    let same_day = today.is_some_and(|d| (d.year, d.month, d.day) == (t.year, t.month, t.day));
    if same_day {
        format!("{:02}:{:02}", t.hour, t.minute)
    } else {
        format!("{:02}/{:02} {:02}:{:02}", t.day, t.month, t.hour, t.minute)
    }
}

fn duration(d: Duration) -> String {
    match d.as_secs() {
        s if s < 60 => format!("{s} s"),
        s if s < 3600 => format!("{} min {:02} s", s / 60, s % 60),
        s => format!("{} h {:02} min", s / 3600, (s % 3600) / 60),
    }
}

fn eta(secs: f32) -> String {
    match secs as u64 {
        s if s < 60 => format!("{s} s restantes"),
        s if s < 3600 => format!("{} min restantes", s / 60 + 1),
        s => format!("{} h {:02} restantes", s / 3600, (s % 3600) / 60),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_read_naturally() {
        assert_eq!(duration(Duration::from_secs(5)), "5 s");
        assert_eq!(duration(Duration::from_secs(125)), "2 min 05 s");
        assert_eq!(duration(Duration::from_secs(3720)), "1 h 02 min");
    }
}
