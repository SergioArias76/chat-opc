//! Íconos de línea dibujados con vectores (estilo uniforme, nítidos en cualquier
//! tamaño), en lugar de los emojis de la fuente del sistema.
//!
//! Se diseñan en una grilla de 24×24 como los íconos de las apps modernas y se
//! escalan al tamaño pedido.

use crate::theme::font_bold;
use eframe::egui::{epaint::PathShape, vec2, Align2, Color32, Painter, Pos2, Shape, Stroke};
use std::f32::consts::PI;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Icon {
    Search,
    Alarm,
    Pin,
    Gear,
    Close,
    Clip,
    Poll,
    Gif,
    Clock,
    Send,
    Check,
    Users,
    Hash,
    Lock,
    Plus,
    Sparkle,
    Bell,
    Trash,
    Window,
    Image,
    Reply,
    Smile,
    Pencil,
    More,
    Alert,
    BellOff,
    Chat,
    Calendar,
    Folder,
    Printer,
}

impl Icon {
    /// El ícono que reemplaza a un emoji o texto usado como ícono.
    pub fn from_glyph(g: &str) -> Option<Icon> {
        Some(match g.trim() {
            "🔍" => Icon::Search,
            "⏰" => Icon::Alarm,
            "📌" => Icon::Pin,
            "⚙" => Icon::Gear,
            "✕" | "×" => Icon::Close,
            "📎" => Icon::Clip,
            "📊" => Icon::Poll,
            "GIF" => Icon::Gif,
            "🕓" => Icon::Clock,
            "✓" => Icon::Check,
            "👥" => Icon::Users,
            "#" => Icon::Hash,
            "🔒" => Icon::Lock,
            "+" => Icon::Plus,
            "✨" => Icon::Sparkle,
            "🔔" => Icon::Bell,
            "🗑" => Icon::Trash,
            "🪟" => Icon::Window,
            "🖼" => Icon::Image,
            "↩" => Icon::Reply,
            "🙂" | "😀" => Icon::Smile,
            "✏" => Icon::Pencil,
            "⋯" | "…" => Icon::More,
            "⚠" => Icon::Alert,
            "🔕" => Icon::BellOff,
            _ => return None,
        })
    }
}

/// Dibuja `icon` centrado en `center`, de `size` píxeles de lado.
pub fn paint(p: &Painter, center: Pos2, size: f32, icon: Icon, color: Color32) {
    let k = size / 24.0;
    let o = center - vec2(12.0, 12.0) * k;
    let at = |x: f32, y: f32| o + vec2(x, y) * k;
    let stroke = Stroke::new((1.8 * k).max(1.2), color);
    let line = |pts: &[(f32, f32)]| {
        let pts: Vec<Pos2> = pts.iter().map(|(x, y)| at(*x, *y)).collect();
        p.add(Shape::line(pts, stroke));
    };
    let closed = |pts: Vec<Pos2>| {
        p.add(Shape::Path(PathShape::closed_line(pts, stroke)));
    };
    let circle = |x: f32, y: f32, r: f32| {
        p.circle_stroke(at(x, y), r * k, stroke);
    };
    // Arco de `a0` a `a1` (radianes; 0 = derecha, π/2 = abajo).
    let arc_pts = |x: f32, y: f32, r: f32, a0: f32, a1: f32| -> Vec<Pos2> {
        let n = ((a1 - a0).abs() * r * k / 2.0).ceil().max(6.0) as usize;
        (0..=n).map(|i| a0 + (a1 - a0) * i as f32 / n as f32).map(|a| at(x + r * a.cos(), y + r * a.sin())).collect()
    };
    let arc = |x: f32, y: f32, r: f32, a0: f32, a1: f32| {
        p.add(Shape::line(arc_pts(x, y, r, a0, a1), stroke));
    };
    let rounded = |x0: f32, y0: f32, x1: f32, y1: f32, r: f32| {
        let mut pts = arc_pts(x1 - r, y0 + r, r, -PI / 2.0, 0.0);
        pts.extend(arc_pts(x1 - r, y1 - r, r, 0.0, PI / 2.0));
        pts.extend(arc_pts(x0 + r, y1 - r, r, PI / 2.0, PI));
        pts.extend(arc_pts(x0 + r, y0 + r, r, PI, 1.5 * PI));
        closed(pts);
    };

    match icon {
        Icon::Chat => {
            let mut pts = arc_pts(16.0, 8.0, 4.0, -PI / 2.0, 0.0);
            pts.extend(arc_pts(16.0, 13.0, 4.0, 0.0, PI / 2.0));
            pts.extend([at(10.0, 17.0), at(6.5, 20.5), at(6.5, 17.0)]);
            pts.extend(arc_pts(7.5, 13.0, 4.0, PI / 2.0 + 0.25, PI));
            pts.extend(arc_pts(8.0, 8.0, 4.0, PI, 1.5 * PI));
            closed(pts);
        }
        Icon::Calendar => {
            rounded(3.5, 5.0, 20.5, 20.5, 2.5);
            line(&[(3.5, 10.0), (20.5, 10.0)]);
            line(&[(8.0, 3.0), (8.0, 7.0)]);
            line(&[(16.0, 3.0), (16.0, 7.0)]);
            p.circle_filled(at(8.5, 14.5), 1.2 * k, color);
            p.circle_filled(at(12.0, 14.5), 1.2 * k, color);
            p.circle_filled(at(15.5, 14.5), 1.2 * k, color);
        }
        Icon::Folder => {
            closed(vec![at(3.0, 6.0), at(9.5, 6.0), at(11.5, 8.5), at(21.0, 8.5), at(21.0, 19.0), at(3.0, 19.0)]);
        }
        Icon::Printer => {
            closed(vec![at(7.0, 9.0), at(7.0, 3.5), at(17.0, 3.5), at(17.0, 9.0)]);
            rounded(3.0, 9.0, 21.0, 17.0, 2.0);
            closed(vec![at(7.0, 14.0), at(17.0, 14.0), at(17.0, 20.5), at(7.0, 20.5)]);
        }
        Icon::Search => {
            circle(10.5, 10.5, 6.5);
            line(&[(15.5, 15.5), (20.5, 20.5)]);
        }
        Icon::Alarm => {
            circle(12.0, 13.0, 7.5);
            line(&[(12.0, 9.5), (12.0, 13.0), (14.5, 14.5)]);
            line(&[(5.0, 3.5), (2.5, 6.0)]);
            line(&[(19.0, 3.5), (21.5, 6.0)]);
            line(&[(6.5, 19.5), (5.0, 21.0)]);
            line(&[(17.5, 19.5), (19.0, 21.0)]);
        }
        Icon::Pin => {
            line(&[(12.0, 16.5), (12.0, 21.5)]);
            closed(vec![
                at(9.0, 3.0),
                at(15.0, 3.0),
                at(14.5, 9.5),
                at(18.0, 13.5),
                at(18.0, 16.5),
                at(6.0, 16.5),
                at(6.0, 13.5),
                at(9.5, 9.5),
            ]);
        }
        Icon::Gear => {
            // Rueda dentada: contorno con 8 dientes y un agujero al centro.
            let teeth = 8;
            let mut pts = Vec::new();
            for i in 0..teeth {
                let a = i as f32 * 2.0 * PI / teeth as f32;
                let w = PI / teeth as f32 * 0.55;
                for (da, r) in [(-w * 1.25, 7.2), (-w * 0.7, 9.6), (w * 0.7, 9.6), (w * 1.25, 7.2)] {
                    pts.push(at(12.0 + r * (a + da).cos(), 12.0 + r * (a + da).sin()));
                }
            }
            closed(pts);
            circle(12.0, 12.0, 3.0);
        }
        Icon::Close => {
            line(&[(6.0, 6.0), (18.0, 18.0)]);
            line(&[(18.0, 6.0), (6.0, 18.0)]);
        }
        Icon::Clip => {
            // Clip vertical, girado 45°.
            let mut pts = vec![(15.5, 8.0), (15.5, 16.5)];
            let arcs = |pts: &mut Vec<(f32, f32)>, x: f32, y: f32, r: f32, a0: f32, a1: f32| {
                for i in 0..=12 {
                    let a = a0 + (a1 - a0) * i as f32 / 12.0;
                    pts.push((x + r * a.cos(), y + r * a.sin()));
                }
            };
            arcs(&mut pts, 12.0, 16.5, 3.5, 0.0, PI);
            pts.push((8.5, 6.5));
            arcs(&mut pts, 11.25, 6.5, 2.75, PI, 2.0 * PI);
            pts.push((14.0, 16.0));
            arcs(&mut pts, 12.75, 16.0, 1.25, 0.0, PI);
            pts.push((11.5, 8.5));
            let (s, c) = (PI / 4.0).sin_cos();
            let rotated: Vec<Pos2> = pts
                .iter()
                .map(|(x, y)| {
                    let (dx, dy) = (x - 12.0, y - 12.0);
                    at(12.0 + dx * c - dy * s, 12.0 + dx * s + dy * c)
                })
                .collect();
            p.add(Shape::line(rotated, stroke));
        }
        Icon::Poll => {
            let bar = Stroke::new(stroke.width * 1.35, color);
            for (x, top) in [(6.0, 13.0), (12.0, 5.0), (18.0, 9.5)] {
                p.line_segment([at(x, top), at(x, 19.5)], bar);
            }
        }
        Icon::Gif => {
            rounded(1.5, 5.0, 22.5, 19.0, 3.5);
            p.text(at(12.0, 12.2), Align2::CENTER_CENTER, "GIF", font_bold(10.0 * k), color);
        }
        Icon::Clock => {
            circle(12.0, 12.0, 9.0);
            line(&[(12.0, 7.0), (12.0, 12.0), (15.5, 14.0)]);
        }
        Icon::Send => {
            // Avión de papel relleno.
            p.add(Shape::convex_polygon(vec![at(21.5, 2.5), at(15.0, 21.5), at(11.0, 13.0)], color, Stroke::NONE));
            p.add(Shape::convex_polygon(vec![at(21.5, 2.5), at(11.0, 13.0), at(2.5, 9.0)], color, Stroke::NONE));
        }
        Icon::Check => {
            line(&[(5.0, 12.5), (10.0, 17.5), (19.5, 7.0)]);
        }
        Icon::Users => {
            circle(9.0, 8.0, 3.6);
            arc(9.0, 20.5, 6.5, PI, 2.0 * PI);
            line(&[(2.5, 20.5), (15.5, 20.5)]);
            arc(16.5, 8.5, 2.9, -0.5 * PI, 0.5 * PI);
            arc(16.5, 20.0, 5.0, 1.45 * PI, 2.0 * PI);
        }
        Icon::Hash => {
            line(&[(4.0, 9.0), (20.0, 9.0)]);
            line(&[(4.0, 15.0), (20.0, 15.0)]);
            line(&[(10.0, 3.5), (8.0, 20.5)]);
            line(&[(16.0, 3.5), (14.0, 20.5)]);
        }
        Icon::Lock => {
            rounded(4.5, 11.0, 19.5, 21.0, 2.5);
            arc(12.0, 7.5, 4.0, PI, 2.0 * PI);
            line(&[(8.0, 7.5), (8.0, 11.0)]);
            line(&[(16.0, 7.5), (16.0, 11.0)]);
        }
        Icon::Plus => {
            line(&[(12.0, 5.0), (12.0, 19.0)]);
            line(&[(5.0, 12.0), (19.0, 12.0)]);
        }
        Icon::Sparkle => {
            let star = |x: f32, y: f32, r: f32| {
                let i = r * 0.28;
                closed(vec![
                    at(x, y - r),
                    at(x + i, y - i),
                    at(x + r, y),
                    at(x + i, y + i),
                    at(x, y + r),
                    at(x - i, y + i),
                    at(x - r, y),
                    at(x - i, y - i),
                ]);
            };
            star(10.0, 13.0, 8.0);
            star(18.5, 5.5, 3.5);
        }
        Icon::Alert => {
            let mut pts = arc_pts(12.0, 5.5, 2.0, 1.17 * PI, 1.83 * PI);
            pts.extend([at(21.5, 18.5), at(20.5, 20.5), at(3.5, 20.5), at(2.5, 18.5)]);
            closed(pts);
            line(&[(12.0, 9.5), (12.0, 14.0)]);
            p.circle_filled(at(12.0, 17.2), 1.25 * k, color);
        }
        Icon::BellOff => {
            let mut pts = vec![at(4.0, 17.0), at(6.0, 14.5)];
            pts.extend(arc_pts(12.0, 9.5, 6.0, PI, 2.0 * PI));
            pts.extend([at(18.0, 14.5), at(20.0, 17.0)]);
            closed(pts);
            arc(12.0, 19.0, 2.2, 0.1 * PI, 0.9 * PI);
            line(&[(3.0, 3.0), (21.0, 21.0)]);
        }
        Icon::Bell => {
            let mut pts = vec![at(4.0, 17.0), at(6.0, 14.5)];
            pts.extend(arc_pts(12.0, 9.5, 6.0, PI, 2.0 * PI));
            pts.extend([at(18.0, 14.5), at(20.0, 17.0)]);
            closed(pts);
            arc(12.0, 19.0, 2.2, 0.1 * PI, 0.9 * PI);
        }
        Icon::Trash => {
            line(&[(3.5, 6.0), (20.5, 6.0)]);
            line(&[(9.0, 6.0), (9.0, 3.5), (15.0, 3.5), (15.0, 6.0)]);
            line(&[(5.5, 6.0), (7.0, 20.5), (17.0, 20.5), (18.5, 6.0)]);
            line(&[(10.0, 10.5), (10.0, 16.5)]);
            line(&[(14.0, 10.5), (14.0, 16.5)]);
        }
        Icon::Window => {
            rounded(3.0, 4.0, 21.0, 20.0, 2.5);
            line(&[(3.0, 8.5), (21.0, 8.5)]);
        }
        Icon::Image => {
            rounded(3.0, 4.0, 21.0, 20.0, 2.5);
            circle(8.5, 9.5, 1.8);
            line(&[(3.5, 18.0), (10.0, 12.5), (14.0, 15.5), (17.0, 13.0), (20.5, 16.0)]);
        }
        Icon::Reply => {
            line(&[(9.0, 5.5), (3.5, 11.0), (9.0, 16.5)]);
            let mut pts = vec![at(3.5, 11.0), at(13.0, 11.0)];
            pts.extend(arc_pts(13.0, 18.5, 7.5, -0.5 * PI, 0.0));
            p.add(Shape::line(pts, stroke));
        }
        Icon::Smile => {
            circle(12.0, 12.0, 9.0);
            arc(12.0, 12.5, 4.5, 0.2 * PI, 0.8 * PI);
            p.circle_filled(at(9.0, 9.5), 1.2 * k, color);
            p.circle_filled(at(15.0, 9.5), 1.2 * k, color);
        }
        Icon::Pencil => {
            closed(vec![at(16.5, 3.5), at(20.5, 7.5), at(8.0, 20.0), at(3.5, 20.5), at(4.0, 16.0)]);
            line(&[(14.0, 6.0), (18.0, 10.0)]);
        }
        Icon::More => {
            for x in [5.5, 12.0, 18.5] {
                p.circle_filled(at(x, 12.0), 1.7 * k, color);
            }
        }
    }
}
