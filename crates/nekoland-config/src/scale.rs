//! Monitor scale selection.
//!
//! Ported from niri's `src/utils/scale.rs`, which in turn follows Mutter's
//! default-scale logic. niri is licensed under GPL-3.0.

const MIN_SCALE: i32 = 1;
const MAX_SCALE: i32 = 4;
const STEPS: i32 = 4;
const MIN_LOGICAL_AREA: i32 = 800 * 480;
const MOBILE_TARGET_DPI: f64 = 135.0;
const LARGE_TARGET_DPI: f64 = 110.0;
const LARGE_MIN_SIZE_INCHES: f64 = 20.0;

pub fn guess_monitor_scale(size_mm: (u32, u32), resolution: (u32, u32)) -> f64 {
    if size_mm.0 == 0 || size_mm.1 == 0 || resolution.0 == 0 || resolution.1 == 0 {
        return 1.0;
    }
    let width_mm = size_mm.0 as f64;
    let height_mm = size_mm.1 as f64;
    let diagonal_inches = (width_mm * width_mm + height_mm * height_mm).sqrt() / 25.4;
    let target_dpi = if diagonal_inches < LARGE_MIN_SIZE_INCHES {
        MOBILE_TARGET_DPI
    } else {
        LARGE_TARGET_DPI
    };
    let width_px = resolution.0 as f64;
    let height_px = resolution.1 as f64;
    let physical_dpi = (width_px * width_px + height_px * height_px).sqrt() / diagonal_inches;
    let perfect_scale = physical_dpi / target_dpi;

    (MIN_SCALE * STEPS..=MAX_SCALE * STEPS)
        .map(|step| step as f64 / STEPS as f64)
        .filter(|scale| {
            let width = (resolution.0 as f64 / scale).round().max(1.0);
            let height = (resolution.1 as f64 / scale).round().max(1.0);
            width * height >= MIN_LOGICAL_AREA as f64
        })
        .min_by(|a, b| {
            (a - perfect_scale)
                .abs()
                .total_cmp(&(b - perfect_scale).abs())
        })
        .unwrap_or(1.0)
}

pub fn closest_representable_scale(scale: f64) -> f64 {
    const FRACTIONAL_SCALE_DENOM: f64 = 120.0;
    (scale * FRACTIONAL_SCALE_DENOM).round() / FRACTIONAL_SCALE_DENOM
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_panels_match_niri() {
        assert_eq!(guess_monitor_scale((65, 129), (720, 1440)), 1.5);
        assert_eq!(guess_monitor_scale((68, 144), (1080, 2280)), 2.5);
        assert_eq!(guess_monitor_scale((64, 142), (1080, 2400)), 2.5);
        assert_eq!(guess_monitor_scale((286, 179), (2560, 1600)), 1.75);
        assert_eq!(guess_monitor_scale((509, 286), (1920, 1080)), 1.0);
        assert_eq!(guess_monitor_scale((509, 286), (3840, 2160)), 1.75);
        assert_eq!(guess_monitor_scale((708, 398), (3840, 2160)), 1.25);
        assert_eq!(guess_monitor_scale((260, 170), (2736, 1824)), 2.0);
    }

    #[test]
    fn unknown_size_falls_back_to_one() {
        assert_eq!(guess_monitor_scale((0, 0), (1920, 1080)), 1.0);
    }

    #[test]
    fn scales_round_to_fractional_scale_steps() {
        assert_eq!(closest_representable_scale(1.31), 1.308_333_333_333_333_3);
        assert_eq!(closest_representable_scale(1.35), 1.35);
    }
}
