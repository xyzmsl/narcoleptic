use narcoleptic_runtime::egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Stroke, pos2, vec2};

pub struct Hud<'a> {
    pub crosshair: bool,
    pub prompt: Option<&'a str>,
    pub notice: Option<&'a str>,
    pub lines: &'a [String],
}

pub fn draw(painter: &Painter, screen: Rect, hud: &Hud) {
    let text = |at: Pos2, align: Align2, size: f32, text: &str| {
        let font = FontId::proportional(size);
        let place = painter.layout_no_wrap(text.to_owned(), font.clone(), Color32::WHITE);
        let back = align.anchor_size(at, place.size()).expand2(vec2(12.0, 6.0));
        painter.rect_filled(back, 6.0, Color32::from_black_alpha(140));
        painter.text(at, align, text, font, Color32::WHITE);
    };
    if hud.crosshair {
        let size = if hud.prompt.is_some() { 4.0 } else { 2.0 };
        let edge = Stroke::new(1.0, Color32::from_black_alpha(120));
        painter.circle(screen.center(), size, Color32::WHITE, edge);
    }
    if let Some(notice) = hud.notice {
        text(screen.center(), Align2::CENTER_CENTER, 22.0, notice);
    }
    if let Some(prompt) = hud.prompt {
        let at = screen.center() + vec2(0.0, 48.0);
        text(at, Align2::CENTER_CENTER, 18.0, prompt);
    }
    for (i, line) in hud.lines.iter().enumerate() {
        let at = pos2(screen.right() - 24.0, screen.top() + 24.0 + i as f32 * 40.0);
        text(at, Align2::RIGHT_TOP, 20.0, line);
    }
}
