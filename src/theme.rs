//! Thème violet / noir / bleu et petits composants réutilisés par les pages.

use eframe::egui::{self, Color32, FontId, RichText, Rounding, Stroke, TextStyle};

pub const BG: Color32 = Color32::from_rgb(10, 10, 18);
pub const PANEL: Color32 = Color32::from_rgb(17, 16, 30);
pub const CARD: Color32 = Color32::from_rgb(24, 22, 42);
pub const BORDER: Color32 = Color32::from_rgb(45, 40, 78);
pub const VIOLET: Color32 = Color32::from_rgb(139, 92, 246);
pub const BLUE: Color32 = Color32::from_rgb(59, 130, 246);
pub const TEXT: Color32 = Color32::from_rgb(232, 230, 245);
pub const MUTED: Color32 = Color32::from_rgb(145, 140, 175);

pub fn apply(ctx: &egui::Context) {
    // Pensé pour un écran 2K : tout un peu plus grand que la taille par défaut.
    ctx.set_zoom_factor(1.15);

    let mut style = (*ctx.style()).clone();
    style.text_styles = [
        (TextStyle::Heading, FontId::proportional(30.0)),
        (TextStyle::Body, FontId::proportional(17.0)),
        (TextStyle::Button, FontId::proportional(17.0)),
        (TextStyle::Monospace, FontId::monospace(16.0)),
        (TextStyle::Small, FontId::proportional(14.0)),
    ]
    .into();
    style.spacing.item_spacing = egui::vec2(10.0, 10.0);
    style.spacing.button_padding = egui::vec2(16.0, 9.0);
    style.spacing.interact_size.y = 34.0;

    let v = &mut style.visuals;
    *v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = CARD;
    v.extreme_bg_color = Color32::from_rgb(13, 12, 24); // fond des champs texte
    v.override_text_color = Some(TEXT);
    v.selection.bg_fill = VIOLET.linear_multiply(0.6);
    v.selection.stroke = Stroke::new(1.0_f32, TEXT);
    v.hyperlink_color = BLUE;
    v.window_rounding = Rounding::same(14.0);
    for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.rounding = Rounding::same(10.0);
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    v.widgets.inactive.bg_fill = Color32::from_rgb(34, 31, 58);
    v.widgets.inactive.weak_bg_fill = Color32::from_rgb(34, 31, 58);
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    v.widgets.hovered.bg_fill = Color32::from_rgb(48, 42, 84);
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(48, 42, 84);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, VIOLET);
    v.widgets.active.bg_fill = VIOLET;
    v.widgets.active.weak_bg_fill = VIOLET;
    v.widgets.active.bg_stroke = Stroke::new(1.0_f32, BLUE);
    ctx.set_style(style);
}

/// Bloc arrondi avec bordure, qui contient une section de page.
pub fn card<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::none()
        .fill(CARD)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .rounding(Rounding::same(16.0))
        .inner_margin(egui::Margin::same(24.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            // Toujours de haut en bas, même dans un parent bottom_up.
            ui.vertical(add).inner
        })
        .inner
}

pub fn page_title(ui: &mut egui::Ui, title: &str, subtitle: &str) {
    ui.heading(RichText::new(title).strong());
    ui.label(RichText::new(subtitle).color(MUTED));
    ui.add_space(20.0);
}

/// Bouton principal : fond dégradé violet → bleu.
pub fn primary_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let galley = ui.painter().layout_no_wrap(text.to_string(), FontId::proportional(17.0), Color32::WHITE);
    let size = galley.size() + egui::vec2(48.0, 22.0);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    if ui.is_rect_visible(rect) {
        let (a, b) = if resp.hovered() { (VIOLET.gamma_multiply(1.2), BLUE.gamma_multiply(1.2)) } else { (VIOLET, BLUE) };
        // shortcut: dégradé sans coins arrondis (egui n'en fait pas), un contour arrondi masque les angles.
        gradient_rect(ui.painter(), rect.shrink(1.0), a, b);
        ui.painter().rect_stroke(rect, Rounding::same(10.0), Stroke::new(3.0_f32, CARD));
        ui.painter().galley(rect.center() - galley.size() / 2.0, galley, Color32::WHITE);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn secondary_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ui.add(egui::Button::new(RichText::new(text).color(TEXT)).min_size(egui::vec2(0.0, 40.0)))
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Entrée du menu latéral, surlignée en violet quand elle est sélectionnée.
pub fn nav_button(ui: &mut egui::Ui, selected: bool, icon: &str, label: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 48.0), egui::Sense::click());
    let p = ui.painter();
    if selected {
        p.rect_filled(rect, Rounding::same(12.0), VIOLET.linear_multiply(0.22));
        p.rect_filled(
            egui::Rect::from_min_size(rect.left_top() + egui::vec2(0.0, 10.0), egui::vec2(4.0, 28.0)),
            Rounding::same(2.0),
            BLUE,
        );
    } else if resp.hovered() {
        p.rect_filled(rect, Rounding::same(12.0), Color32::from_rgb(30, 27, 52));
    }
    let color = if selected { TEXT } else { MUTED };
    let font = FontId::proportional(18.0);
    p.text(rect.left_center() + egui::vec2(20.0, 0.0), egui::Align2::LEFT_CENTER, icon, font.clone(), if selected { VIOLET } else { MUTED });
    p.text(rect.left_center() + egui::vec2(52.0, 0.0), egui::Align2::LEFT_CENTER, label, font, color);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Rectangle en dégradé horizontal de `left` à `right`.
pub fn gradient_rect(painter: &egui::Painter, rect: egui::Rect, left: Color32, right: Color32) {
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), left);
    mesh.colored_vertex(rect.right_top(), right);
    mesh.colored_vertex(rect.right_bottom(), right);
    mesh.colored_vertex(rect.left_bottom(), left);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(mesh);
}

/// Pastille de couleur (le caractère ● manque dans la police par défaut).
pub fn dot(ui: &mut egui::Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
    ui.painter().circle_filled(rect.center(), 6.0, color);
}
