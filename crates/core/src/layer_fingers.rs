//! Two fingers on the Layers panel's rows: which layer they are on, if they are all on the rows as
//! they show. The panel's two-finger gestures (opacity, alpha lock, select contents) take only
//! these; two fingers anywhere else are the canvas's (an undo, say).

/// The layer whose row two (or more) fingers are on: `fingers` window points as x, y pairs; `list`
/// the box the rows show in (x0, y0, x1, y1: rows scrolled out of it don't show); `rows` each row's
/// box the same way, `ids` their layers. None unless every finger is inside the shown list and on a
/// row, the layer being the one under the fingers' middle.
#[uniffi::export]
pub fn layer_row_under_fingers(fingers: Vec<f32>, list: Vec<f32>, rows: Vec<f32>, ids: Vec<u64>) -> Option<u64> {
    let boxes: &[[f32; 4]] = rows.as_chunks::<4>().0;
    let &[lx0, ly0, lx1, ly1] = list.as_slice() else { return None };
    let points: Vec<(f32, f32)> = fingers.as_chunks::<2>().0.iter().map(|&[x, y]| (x, y)).collect();
    if points.is_empty() || points.iter().any(|&(x, y)| !x.is_finite() || !y.is_finite()) {
        return None;
    }
    let inside = |b: &[f32; 4], (x, y): (f32, f32)| x >= b[0] && x <= b[2] && y >= b[1] && y <= b[3];
    let shown = [lx0, ly0, lx1, ly1];
    let on_rows = |p: (f32, f32)| inside(&shown, p) && boxes.iter().any(|b| inside(b, p));
    if !points.iter().all(|&p| on_rows(p)) {
        return None;
    }
    let n = points.len() as f32;
    let middle = (points.iter().map(|p| p.0).sum::<f32>() / n, points.iter().map(|p| p.1).sum::<f32>() / n);
    // the fingers' middle may fall in the gap between two rows: the nearest row by height then
    let distance = |b: &[f32; 4]| (b[1] - middle.1).max(middle.1 - b[3]).max(0.0);
    boxes
        .iter()
        .zip(ids)
        .filter(|(b, _)| middle.0 >= b[0] && middle.0 <= b[2])
        .min_by(|a, b| distance(a.0).total_cmp(&distance(b.0)))
        .map(|(_, id)| id)
}

#[cfg(test)]
mod tests {
    use super::layer_row_under_fingers as under;

    /// A list 300..500 across, 100..300 down, showing rows 1 to 3 (each 60 tall from 100); rows 4
    /// and 5 lie under it, scrolled out of what shows.
    fn panel() -> (Vec<f32>, Vec<f32>, Vec<u64>) {
        let rows = (0..5).flat_map(|i| [300.0, 100.0 + 60.0 * i as f32, 500.0, 160.0 + 60.0 * i as f32]).collect();
        (vec![300.0, 100.0, 500.0, 300.0], rows, vec![1, 2, 3, 4, 5])
    }

    /// Discord, 2026-12-07: a two-finger tap on the canvas to undo now and then also took a layer's
    /// opacity, its fingers' middle falling on a row scrolled out of the panel (below it, over the
    /// canvas). Fingers under the panel, or one on it and one on the canvas, take no row.
    #[test]
    fn two_fingers_off_the_shown_rows_take_no_layer() {
        let (list, rows, ids) = panel();
        // both under the panel, where rows 4 and 5 lie unseen
        assert_eq!(under(vec![350.0, 330.0, 450.0, 350.0], list.clone(), rows.clone(), ids.clone()), None);
        // one on row 1, one on the canvas beside the panel
        assert_eq!(under(vec![350.0, 120.0, 150.0, 130.0], list.clone(), rows.clone(), ids.clone()), None);
        // both on the canvas, their middle on row 2
        assert_eq!(under(vec![100.0, 160.0, 700.0, 200.0], list.clone(), rows.clone(), ids.clone()), None);
        // nothing told, or a broken point
        assert_eq!(under(vec![], list.clone(), rows.clone(), ids.clone()), None);
        assert_eq!(under(vec![f32::NAN, 120.0], list, rows, ids), None);
    }

    #[test]
    fn two_fingers_on_a_shown_row_take_its_layer() {
        let (list, rows, ids) = panel();
        assert_eq!(under(vec![340.0, 120.0, 460.0, 140.0], list.clone(), rows.clone(), ids.clone()), Some(1));
        assert_eq!(under(vec![340.0, 230.0, 460.0, 270.0], list.clone(), rows.clone(), ids.clone()), Some(3));
        // across two rows: the one under their middle
        assert_eq!(under(vec![340.0, 150.0, 460.0, 190.0], list, rows, ids), Some(2));
    }
}
