use std::time::SystemTime;

use anyhow::Result;
use vello::{
    kurbo::{Affine, Circle, Line, Rect, RoundedRect, Stroke},
    peniko::{Color, Fill},
};

use crate::winit_vello::{self, Canvas, Drawer};

pub fn main() -> Result<()> {
    winit_vello::main(D {
        // TODO
    })?;
    Ok(())
}

struct D {
    // TODO
}

impl Drawer for D {
    fn draw_scene(&mut self, scene: &mut vello::Scene, canvas: Canvas) {
        let margin = 40.0;
        let width = canvas.width as f64;
        let height = canvas.height as f64;

        let background_panel =
            RoundedRect::new(margin, margin, width - margin, height - margin, 12.0);
        scene.fill(
            Fill::NonZero,
            Affine::IDENTITY,
            Color::from_rgb8(245, 247, 250),
            None,
            &background_panel,
        );

        let outline = Stroke::new(4.0);
        scene.stroke(
            &outline,
            Affine::IDENTITY,
            Color::from_rgb8(42, 62, 87),
            None,
            &background_panel,
        );

        let time = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_secs_f64();
        let circle_x = width * 0.5 + time.sin() * 120.0;
        let circle = Circle::new((circle_x, height * 0.45), 70.0);
        scene.fill(
            Fill::NonZero,
            Affine::IDENTITY,
            Color::from_rgb8(52, 152, 219),
            None,
            &circle,
        );

        let label_bar = Rect::new(
            margin + 30.0,
            height - 130.0,
            width - margin - 30.0,
            height - 95.0,
        );
        scene.fill(
            Fill::NonZero,
            Affine::IDENTITY,
            Color::from_rgb8(231, 76, 60),
            None,
            &label_bar,
        );

        let diagonal = Line::new(
            (margin + 30.0, margin + 30.0),
            (width - margin - 30.0, height - 150.0),
        );
        scene.stroke(
            &Stroke::new(2.0),
            Affine::IDENTITY,
            Color::from_rgb8(39, 174, 96),
            None,
            &diagonal,
        );
    }
}
