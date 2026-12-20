use narcoleptic_runtime::egui::{
    Align2, Color32, Context, FontId, Id, LayerId, Order, Pos2, Stroke, pos2, vec2,
};

pub fn draw(context: &Context, aims: bool, prompt: Option<&str>, lines: &[String]) {
    let painter = context.layer_painter(LayerId::new(Order::Background, Id::unique("hud")));
    let screen = context.content_rect();
    let text = |at: Pos2, align: Align2, size: f32, text: &str| {
        let font = FontId::proportional(size);
        let place = painter.layout_no_wrap(text.to_owned(), font.clone(), Color32::WHITE);
        let back = align.anchor_size(at, place.size()).expand2(vec2(12.0, 6.0));
        painter.rect_filled(back, 6.0, Color32::from_black_alpha(140));
        painter.text(at, align, text, font, Color32::WHITE);
    };
    if aims {
        let size = if prompt.is_some() { 4.0 } else { 2.0 };
        let edge = Stroke::new(1.0, Color32::from_black_alpha(120));
        painter.circle(screen.center(), size, Color32::WHITE, edge);
    }
    if let Some(prompt) = prompt {
        let at = screen.center() + vec2(0.0, 48.0);
        text(at, Align2::CENTER_CENTER, 18.0, prompt);
    }
    for (i, line) in lines.iter().enumerate() {
        let at = pos2(screen.right() - 24.0, screen.top() + 24.0 + i as f32 * 40.0);
        text(at, Align2::RIGHT_TOP, 20.0, line);
    }
}
