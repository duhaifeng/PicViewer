use eframe::egui::{self, Color32, CornerRadius, FontId, Stroke, TextStyle, Vec2};

pub const BG_STAGE: Color32 = Color32::from_rgb(14, 15, 18);
pub const BG_BAR: Color32 = Color32::from_rgb(20, 22, 26);
pub const BG_CARD: Color32 = Color32::from_rgb(26, 28, 33);
pub const BG_CONTROL: Color32 = Color32::from_rgb(35, 38, 45);
pub const BG_CONTROL_HOVER: Color32 = Color32::from_rgb(46, 50, 59);
pub const BORDER: Color32 = Color32::from_rgb(40, 43, 50);
pub const TEXT: Color32 = Color32::from_rgb(232, 234, 238);
pub const TEXT_DIM: Color32 = Color32::from_rgb(140, 146, 158);
pub const TEXT_FAINT: Color32 = Color32::from_rgb(92, 98, 110);
pub const ACCENT: Color32 = Color32::from_rgb(76, 141, 255);
pub const ACCENT_HOVER: Color32 = Color32::from_rgb(104, 160, 255);
pub const DANGER: Color32 = Color32::from_rgb(240, 104, 104);

/// Space reserved on the left of the top bar for the macOS traffic-light buttons.
pub const TITLEBAR_INSET: f32 = if cfg!(target_os = "macos") { 76.0 } else { 0.0 };

pub fn apply(ctx: &egui::Context) {
    ctx.all_styles_mut(|style| {
        style.text_styles = [
            (TextStyle::Small, FontId::proportional(11.5)),
            (TextStyle::Body, FontId::proportional(13.5)),
            (TextStyle::Button, FontId::proportional(13.5)),
            (TextStyle::Heading, FontId::proportional(20.0)),
            (TextStyle::Monospace, FontId::monospace(12.5)),
        ]
        .into();

        let spacing = &mut style.spacing;
        spacing.item_spacing = Vec2::new(8.0, 8.0);
        spacing.button_padding = Vec2::new(12.0, 6.0);
        spacing.interact_size.y = 28.0;

        let visuals = &mut style.visuals;
        *visuals = egui::Visuals::dark();
        visuals.panel_fill = BG_STAGE;
        visuals.window_fill = BG_CARD;
        visuals.extreme_bg_color = BG_STAGE;
        visuals.faint_bg_color = BG_BAR;
        visuals.override_text_color = None;
        visuals.selection.bg_fill = ACCENT.gamma_multiply(0.45);
        visuals.selection.stroke = Stroke::new(1.0, ACCENT);
        visuals.hyperlink_color = ACCENT;
        visuals.error_fg_color = DANGER;

        let radius = CornerRadius::same(8);
        let widgets = &mut visuals.widgets;
        widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT_DIM);
        widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);

        for (state, fill) in [
            (&mut widgets.inactive, BG_CONTROL),
            (&mut widgets.hovered, BG_CONTROL_HOVER),
            (&mut widgets.active, BG_CONTROL_HOVER),
            (&mut widgets.open, BG_CONTROL_HOVER),
        ] {
            state.weak_bg_fill = fill;
            state.bg_fill = fill;
            state.bg_stroke = Stroke::NONE;
            state.corner_radius = radius;
            state.fg_stroke = Stroke::new(1.0, TEXT);
            state.expansion = 0.0;
        }
        widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT.gamma_multiply(0.9));
    });
}
