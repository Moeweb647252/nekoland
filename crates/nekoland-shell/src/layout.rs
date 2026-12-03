//! Pure layout helpers shared by the ECS layout systems.

use crate::{geometry::Rect, stage::RecentItem};

pub fn overview_thumbnail_rects(
    area: Rect,
    recents: &[RecentItem],
) -> Vec<(bevy_ecs::prelude::Entity, Rect)> {
    const GAP: f64 = 24.0;
    const SPLIT_GAP: f64 = 6.0;
    let groups: Vec<&RecentItem> = recents.iter().collect();
    if groups.is_empty() || area.width <= 1.0 || area.height <= 1.0 {
        return Vec::new();
    }
    let count = groups.len();
    let mut best: Option<(f64, f64, usize, usize, f64, f64)> = None;
    for columns in 1..=count {
        let rows = count.div_ceil(columns);
        let cell_width = (area.width - GAP * columns.saturating_sub(1) as f64) / columns as f64;
        let cell_height = (area.height - GAP * rows.saturating_sub(1) as f64) / rows as f64;
        if cell_width <= 1.0 || cell_height <= 1.0 {
            continue;
        }
        let ratio = cell_width / cell_height;
        let distortion = (ratio / 1.55).max(1.55 / ratio);
        let score = distortion - cell_width * cell_height * 1e-9;
        if best.is_none_or(|(current, ..)| score < current) {
            best = Some((score, GAP, columns, rows, cell_width, cell_height));
        }
    }
    let Some((_, gap, columns, rows, cell_width, cell_height)) = best else {
        return Vec::new();
    };
    let grid_width = columns as f64 * cell_width + (columns - 1) as f64 * gap;
    let grid_height = rows as f64 * cell_height + (rows - 1) as f64 * gap;
    let left = area.x + (area.width - grid_width) * 0.5;
    let top = area.y + (area.height - grid_height) * 0.5;
    let mut result = Vec::new();
    const TITLE_SPACE: f64 = 30.0;
    for (index, item) in groups.into_iter().enumerate() {
        let column = index % columns;
        let row = index / columns;
        let card = Rect::new(
            left + column as f64 * (cell_width + gap),
            top + row as f64 * (cell_height + gap),
            cell_width,
            (cell_height - TITLE_SPACE).max(1.0),
        );
        match item {
            RecentItem::Single(window) => result.push((*window, card)),
            RecentItem::Split {
                first,
                second,
                ratio,
            } => {
                let first_width = ((card.width - SPLIT_GAP) * ratio.fraction()).max(1.0);
                result.push((*first, Rect::new(card.x, card.y, first_width, card.height)));
                result.push((
                    *second,
                    Rect::new(
                        card.x + first_width + SPLIT_GAP,
                        card.y,
                        (card.width - first_width - SPLIT_GAP).max(1.0),
                        card.height,
                    ),
                ));
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy_ecs::prelude::Entity;

    #[test]
    fn overview_thumbnail_layout_preserves_order_and_does_not_overlap() {
        let a = Entity::from_bits(1);
        let b = Entity::from_bits(2);
        let c = Entity::from_bits(3);
        let recents = vec![
            RecentItem::Single(a),
            RecentItem::Single(b),
            RecentItem::Single(c),
        ];
        let rects = overview_thumbnail_rects(Rect::new(0.0, 0.0, 1200.0, 700.0), &recents);
        assert_eq!(rects.len(), 3);
        assert_eq!(rects[0].0, a);
        assert_eq!(rects[1].0, b);
        assert_eq!(rects[2].0, c);
        for (index, (_, rect)) in rects.iter().enumerate() {
            for (_, other) in rects.iter().skip(index + 1) {
                let overlap_x = rect.x < other.x + other.width && other.x < rect.x + rect.width;
                let overlap_y = rect.y < other.y + other.height && other.y < rect.y + rect.height;
                assert!(!(overlap_x && overlap_y), "{rect:?} overlaps {other:?}");
            }
        }
    }

    #[test]
    fn split_pair_gets_side_by_side_thumbnail_rects() {
        let first = Entity::from_bits(1);
        let second = Entity::from_bits(2);
        let rects = overview_thumbnail_rects(
            Rect::new(0.0, 0.0, 1000.0, 600.0),
            &[RecentItem::Split {
                first,
                second,
                ratio: crate::stage::Ratio::ONE_HALF,
            }],
        );
        assert_eq!(rects.len(), 2);
        assert_eq!(rects[0].0, first);
        assert_eq!(rects[1].0, second);
        assert!((rects[0].1.y - rects[1].1.y).abs() < f64::EPSILON);
        assert!(rects[0].1.x < rects[1].1.x);
    }
}
