//! Browse plugins' window, as every interface lays it out: how large it is over the app, whether the
//! list and a plugin's page show side by side, and how many cards go across. Lengths in points.

/// Narrower than this, the window is the whole screen and shows the list or a page, not both.
const ONE_PANE_UNDER: f32 = 700.0;
/// Shorter than this (a phone on its side), the window is the whole screen, and what is over the
/// list scrolls with it.
const LOW_UNDER: f32 = 480.0;
/// How much of the app a window over it takes, each way.
const SHARE: f32 = 0.92;
/// How much of the window the list beside a page takes, never less or more than these.
const LIST_SHARE: f32 = 0.30;
const LIST_LEAST: f32 = 280.0;
const LIST_MOST: f32 = 380.0;
/// A card is about this wide, this far from the next and from the list's sides.
const CARD: f32 = 300.0;
const GAP: f32 = 12.0;
/// The search, the order and which show go in one row from this wide on.
const ONE_ROW_FROM: f32 = 760.0;
/// A page's words are never wider than this.
const READING: f32 = 720.0;

/// How Browse plugins' window is laid out ([`store_window`]).
#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct StoreWindowPlace {
    /// It takes the whole screen, with no app to see around it.
    pub full_screen: bool,
    pub width: f32,
    pub height: f32,
    /// The list's width: all of the window with no page open, 0 where a page takes its place.
    pub list_width: f32,
    /// The page's width: 0 with none open.
    pub page_width: f32,
    /// The widest a page's words and pictures go, in the middle of it.
    pub reading_width: f32,
    /// How many cards go across.
    pub columns: u32,
    /// The search, the order and which show are in one row, not under one another.
    pub one_row: bool,
    /// What is over the cards stays as they scroll.
    pub head_stays: bool,
}

/// Browse plugins' window over an app `width` by `height`, with a plugin's page open in it or not.
#[uniffi::export]
pub fn store_window(width: f32, height: f32, page_open: bool) -> StoreWindowPlace {
    let one_pane = width < ONE_PANE_UNDER;
    let low = height < LOW_UNDER;
    let full_screen = one_pane || low;
    let share = if full_screen { 1.0 } else { SHARE };
    let (w, h) = ((width * share).round().max(0.0), (height * share).round().max(0.0));
    let list_width = match (page_open, one_pane) {
        (false, _) => w,
        (true, true) => 0.0,
        (true, false) => (w * LIST_SHARE).round().clamp(LIST_LEAST, LIST_MOST),
    };
    StoreWindowPlace {
        full_screen,
        width: w,
        height: h,
        list_width,
        page_width: if page_open { w - list_width } else { 0.0 },
        reading_width: READING,
        // (whole cards, with a gap between two and at both sides)
        columns: (((list_width - GAP) / (CARD + GAP)).floor() as u32).max(1),
        one_row: list_width >= ONE_ROW_FROM,
        head_stays: !low,
    }
}

/// The row of cards to have at the list's top once `columns` go across, card `first` having been
/// the first in view: that card's row, or the one before the `chosen` card's if the chosen one would
/// be out of sight.
#[uniffi::export]
pub fn store_list_row(first: u32, chosen: Option<u32>, columns: u32) -> u32 {
    let columns = columns.max(1);
    let row = first / columns;
    match chosen.map(|c| c / columns) {
        Some(at) if at < row || at > row + 2 => at.saturating_sub(1),
        _ => row,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_large_app_has_a_window_over_it_with_as_many_cards_across_as_fit() {
        // (a tablet on its side, one standing, the desktop's window and a large screen)
        for (width, height, columns) in
            [(1280.0, 800.0, 3), (1133.0, 744.0, 3), (1440.0, 900.0, 4), (800.0, 1280.0, 2), (700.0, 1000.0, 2)]
        {
            let at = store_window(width, height, false);
            assert!(!at.full_screen, "{width}");
            assert_eq!((at.width, at.height), ((width * 0.92f32).round(), (height * 0.92f32).round()));
            assert_eq!((at.list_width, at.page_width), (at.width, 0.0));
            assert_eq!(at.columns, columns, "{width}");
            assert!((at.width - GAP) / at.columns as f32 - GAP >= CARD, "{width}: no card narrower");
        }
    }

    #[test]
    fn a_page_shows_beside_the_list_in_one_column_or_in_its_place_where_the_app_is_narrow() {
        let at = store_window(1280.0, 800.0, true);
        assert_eq!((at.list_width, at.page_width, at.columns, at.one_row), (353.0, 825.0, 1, false));
        for width in [700.0, 900.0, 1280.0, 3000.0] {
            let at = store_window(width, 900.0, true);
            assert!((LIST_LEAST..=LIST_MOST).contains(&at.list_width) && at.columns == 1, "{width}");
            assert_eq!(at.list_width + at.page_width, at.width);
        }
        // (a phone, a small desktop window, a tablet's half)
        for width in [360.0, 412.0, 600.0, 699.0] {
            let (list, page) = (store_window(width, 900.0, false), store_window(width, 900.0, true));
            assert!(list.full_screen && page.full_screen && list.width == width && list.height == 900.0);
            assert_eq!((list.list_width, list.page_width), (width, 0.0));
            assert_eq!((page.list_width, page.page_width), (0.0, width));
        }
        assert_eq!(store_window(412.0, 900.0, false).columns, 1);
    }

    #[test]
    fn a_phone_on_its_side_has_both_panes_on_its_whole_screen_and_all_of_the_list_scrolls() {
        let at = store_window(880.0, 400.0, true);
        assert!(at.full_screen && !at.head_stays && at.list_width > 0.0 && at.page_width > 0.0);
        assert!(store_window(1280.0, 800.0, true).head_stays);
        // nothing to lay out yet: nothing below 0, and a column all the same
        let none = store_window(0.0, 0.0, false);
        assert_eq!((none.width, none.columns), (0.0, 1));
    }

    #[test]
    fn the_list_stays_where_it_was_as_its_columns_change_with_the_chosen_card_in_sight() {
        // the third row of three across: its first card at the top of one column, and back
        assert_eq!(store_list_row(6, Some(6), 1), 6);
        assert_eq!(store_list_row(6, Some(8), 1), 6);
        assert_eq!(store_list_row(6, None, 3), 2);
        // chosen further down (or above): brought into sight, the card before it at the top
        assert_eq!(store_list_row(0, Some(7), 1), 6);
        assert_eq!(store_list_row(9, Some(0), 1), 0);
        assert_eq!(store_list_row(5, None, 0), 5);
    }
}
