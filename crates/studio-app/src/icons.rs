//! Ícones vetoriais desenhados diretamente no `Painter` (não dependem da fonte
//! de emojis do sistema nem de glifos presentes na fonte padrão).

use eframe::egui::{self, Color32, Pos2, Rect, Response, Sense, Shape, Stroke, Ui, Vec2};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    ChevronRight,
    ChevronDown,
    Pencil,
    Trash,
    Eye,
    EyeOff,
    Search,
    Check,
    Close,
    Info,
    Alert,
    Refresh,
    Copy,
}

fn p(c: Pos2, k: f32, x: f32, y: f32) -> Pos2 {
    c + Vec2::new(x * k, y * k)
}

fn scale(rect: Rect) -> (Pos2, f32) {
    let k = rect.width().min(rect.height()) / 18.0;
    (rect.center(), k.max(0.1))
}

/// Desenha o ícone dentro de `rect` com a cor informada.
pub fn paint(painter: &egui::Painter, icon: Icon, rect: Rect, color: Color32) {
    let (c, k) = scale(rect);
    let stroke = Stroke::new((1.55 * k).max(1.1), color);
    let thin = Stroke::new((1.35 * k).max(1.0), color);
    let line = |pts: &[(f32, f32)]| -> Shape {
        Shape::line(pts.iter().map(|(x, y)| p(c, k, *x, *y)).collect(), stroke)
    };
    let tile = |pts: &[(f32, f32)]| -> Shape {
        Shape::convex_polygon(
            pts.iter().map(|(x, y)| p(c, k, *x, *y)).collect(),
            color,
            Stroke::NONE,
        )
    };
    let circle =
        |x: f32, y: f32, r: f32| -> Shape { Shape::circle_stroke(p(c, k, x, y), r * k, stroke) };
    let dot =
        |x: f32, y: f32, r: f32| -> Shape { Shape::circle_filled(p(c, k, x, y), r * k, color) };
    match icon {
        Icon::ChevronRight => {
            painter.add(line(&[(-3.2, -5.5), (2.6, 0.0), (-3.2, 5.5)]));
        }
        Icon::ChevronDown => {
            painter.add(line(&[(-5.5, -2.6), (0.0, 3.2), (5.5, -2.6)]));
        }
        Icon::Pencil => {
            painter.add(tile(&[
                (-6.4, 6.4),
                (-4.4, 2.2),
                (2.8, -5.0),
                (5.0, -2.8),
                (-2.2, 4.4),
            ]));
            painter.add(tile(&[(3.6, -5.8), (5.8, -3.6), (6.8, -5.6), (4.6, -7.4)]));
            painter.add(Shape::line_segment(
                [p(c, k, -4.4, 2.2), p(c, k, -2.2, 4.4)],
                Stroke::new((1.0 * k).max(0.8), Color32::from_black_alpha(90)),
            ));
        }
        Icon::Trash => {
            painter.add(line(&[(-6.4, -4.2), (6.4, -4.2)]));
            painter.add(line(&[(-2.2, -6.4), (2.2, -6.4), (2.2, -4.2)]));
            painter.add(line(&[(-2.2, -6.4), (-2.2, -4.2)]));
            painter.add(line(&[(-4.4, -4.2), (-3.9, 6.4), (3.9, 6.4), (4.4, -4.2)]));
            painter.add(Shape::line_segment(
                [p(c, k, -1.4, -1.2), p(c, k, -1.4, 3.6)],
                thin,
            ));
            painter.add(Shape::line_segment(
                [p(c, k, 1.4, -1.2), p(c, k, 1.4, 3.6)],
                thin,
            ));
        }
        Icon::Eye => {
            paint_eye_curves(painter, c, k, stroke);
            painter.add(dot(0.0, 0.0, 2.1));
        }
        Icon::EyeOff => {
            paint_eye_curves(painter, c, k, stroke);
            painter.add(dot(0.0, 0.0, 2.1));
            painter.add(Shape::line_segment(
                [p(c, k, -7.0, 7.0), p(c, k, 7.0, -7.0)],
                stroke,
            ));
        }
        Icon::Search => {
            painter.add(circle(-1.4, -1.4, 4.8));
            painter.add(Shape::line_segment(
                [p(c, k, 2.2, 2.2), p(c, k, 6.6, 6.6)],
                stroke,
            ));
        }
        Icon::Check => {
            painter.add(line(&[(-6.0, 0.2), (-2.0, 4.4), (6.2, -4.6)]));
        }
        Icon::Close => {
            painter.add(Shape::line_segment(
                [p(c, k, -5.0, -5.0), p(c, k, 5.0, 5.0)],
                stroke,
            ));
            painter.add(Shape::line_segment(
                [p(c, k, 5.0, -5.0), p(c, k, -5.0, 5.0)],
                stroke,
            ));
        }
        Icon::Info => {
            painter.add(circle(0.0, 0.0, 7.2));
            painter.add(dot(0.0, -3.6, 1.15));
            painter.add(Shape::line_segment(
                [p(c, k, 0.0, -0.9), p(c, k, 0.0, 4.2)],
                stroke,
            ));
        }
        Icon::Alert => {
            painter.add(line(&[(0.0, -6.8), (7.2, 6.2), (-7.2, 6.2), (0.0, -6.8)]));
            painter.add(Shape::line_segment(
                [p(c, k, 0.0, -2.4), p(c, k, 0.0, 2.0)],
                stroke,
            ));
            painter.add(dot(0.0, 4.0, 1.0));
        }
        Icon::Refresh => {
            let pts: Vec<(f32, f32)> = (0..=26)
                .map(|i| {
                    let t = i as f32 / 26.0;
                    let angle = (-0.9 + t * std::f32::consts::PI * 1.65).to_radians() * 180.0
                        / std::f32::consts::PI;
                    (angle.cos() * 5.4, angle.sin() * 5.4)
                })
                .collect();
            painter.add(line(&pts));
            // ponta da seta na extremidade final do arco
            let last = pts[pts.len() - 2];
            painter.add(tile(&[
                (last.0 + 2.6, last.1 - 0.4),
                (last.0 - 1.4, last.1 + 0.9),
                (last.0 + 0.6, last.1 + 4.0),
            ]));
        }
        Icon::Copy => {
            let r1 = Rect::from_center_size(p(c, k, -2.0, -2.0), Vec2::splat(10.0 * k));
            let r2 = Rect::from_center_size(p(c, k, 2.0, 2.0), Vec2::splat(10.0 * k));
            painter.rect_stroke(r1, 2.0 * k, stroke, egui::StrokeKind::Inside);
            painter.rect_filled(r2, 2.0 * k, Color32::TRANSPARENT);
            // desenha o segundo por cima com a cor do fundo para "recortar"
            painter.add(Shape::rect_stroke(
                r2,
                2.0 * k,
                stroke,
                egui::StrokeKind::Inside,
            ));
        }
    }
}

fn paint_eye_curves(painter: &egui::Painter, c: Pos2, k: f32, stroke: Stroke) {
    let sample = |sign: f32| -> Vec<Pos2> {
        (0..=20)
            .map(|i| {
                let t = i as f32 / 20.0;
                let x = -7.0 + t * 14.0;
                // parábola: 0 nas pontas, ±5.6 no centro
                let y = sign * 5.6 * (1.0 - (x / 7.0).powi(2));
                c + Vec2::new(x * k, y * k)
            })
            .collect()
    };
    painter.add(Shape::line(sample(-1.0), stroke));
    painter.add(Shape::line(sample(1.0), stroke));
}

/// Botão só com ícone (sem fundo até o hover). A resposta devolve o clique.
pub fn icon_button(ui: &mut Ui, icon: Icon, hover: &str) -> Response {
    let size = Vec2::splat(26.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    if ui.is_rect_visible(rect) {
        if response.hovered() {
            ui.painter().rect_filled(rect, 6.0, crate::theme::BG_HOVER);
        }
        let color = if response.hovered() {
            crate::theme::TEXT
        } else {
            crate::theme::TEXT_MUTED
        };
        paint(ui.painter(), icon, rect.shrink(4.0), color);
    }
    response.on_hover_text(hover)
}

/// Ícone decorativo inline (sem interação), ocupando `size` pixels.
pub fn icon(ui: &mut Ui, icon: Icon, color: Color32, size: f32) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    if ui.is_rect_visible(rect) {
        paint(ui.painter(), icon, rect, color);
    }
    response
}

/// Botão com ícone + texto (usado nos toasts e cabeçalhos).
pub fn icon_text_button(ui: &mut Ui, icon: Icon, text: &str) -> Response {
    let text_galley = ui.painter().layout_no_wrap(
        text.to_string(),
        crate::theme::small_font(),
        crate::theme::TEXT_MUTED,
    );
    let desired = Vec2::new(26.0 + text_galley.size().x + 6.0, 26.0);
    let (rect, response) = ui.allocate_exact_size(desired, Sense::click());
    if ui.is_rect_visible(rect) {
        if response.hovered() {
            ui.painter().rect_filled(rect, 6.0, crate::theme::BG_HOVER);
        }
        let color = if response.hovered() {
            crate::theme::TEXT
        } else {
            crate::theme::TEXT_MUTED
        };
        paint(
            ui.painter(),
            icon,
            Rect::from_center_size(rect.left_center() + Vec2::new(13.0, 0.0), Vec2::splat(18.0)),
            color,
        );
        ui.painter().text(
            rect.left_center() + Vec2::new(28.0, 0.0),
            egui::Align2::LEFT_CENTER,
            text,
            crate::theme::small_font(),
            color,
        );
    }
    response
}
