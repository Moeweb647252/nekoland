use super::Density;

/// Layout-affecting UI dimensions. The UI crate reads these values instead of
/// defining a second copy of the same numbers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiMetrics {
    pub bar_height: f32,
    pub bar_font: f32,
    pub menu_row_height: f32,
    pub control_height: f32,
    pub title_bar_height: f32,
    pub popup_padding: f32,
    pub resize_edge: f32,
    pub resize_corner: f32,
}

impl UiMetrics {
    pub const fn of(density: Density) -> Self {
        match density {
            Density::Compact => Self {
                bar_height: 28.0,
                bar_font: 13.0,
                menu_row_height: 26.0,
                control_height: 32.0,
                title_bar_height: 32.0,
                popup_padding: 12.0,
                resize_edge: 6.0,
                resize_corner: 12.0,
            },
            Density::Comfortable => Self {
                bar_height: 36.0,
                bar_font: 15.0,
                menu_row_height: 44.0,
                control_height: 44.0,
                title_bar_height: 40.0,
                popup_padding: 16.0,
                resize_edge: 16.0,
                resize_corner: 28.0,
            },
        }
    }
}
