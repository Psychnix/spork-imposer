// SPDX-License-Identifier: GPL-3.0-or-later

//! The range field of the Pages panel (spec `ui/panels-core.md` 3.4): a text is read with
//! [`spork_expr::PageRange`], the numbers it names are the positions of the reference range, and
//! the pages at these positions are the selection, in the order of the expression.

use spork_expr::{ExprError, PageRange};

/// The expressions of the entries "Select" of the context menu.
pub mod preset {
    /// Even numbers.
    pub const EVEN: &str = "even";
    /// Odd numbers.
    pub const ODD: &str = "odd";
    /// The first half.
    pub const FIRST_HALF: &str = "1-n/2";
    /// The second half.
    pub const SECOND_HALF: &str = "n/2+1-n";
    /// The first and the last page.
    pub const ENDS: &str = "1, n";

    /// Every `step`-th page from the first.
    #[must_use]
    pub fn every(step: u32) -> String {
        format!("1-n:{step}")
    }
}

/// The result of reading the text of the field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reading {
    /// The field is empty.
    Empty,
    /// The numbers (1-based positions in the reference range), in the order of the text.
    Numbers(Vec<u32>),
    /// The text is no range; the error knows where.
    Error(ExprError),
}

impl Reading {
    /// The number of pages the text names (a page named twice counts twice).
    #[must_use]
    pub fn count(&self) -> Option<usize> {
        match self {
            Self::Numbers(numbers) => Some(numbers.len()),
            _ => None,
        }
    }
}

/// Reads `text` for a reference range of `count` pages. `1-` is an error, an empty text is
/// [`Reading::Empty`].
#[must_use]
pub fn read(text: &str, count: u32) -> Reading {
    if text.trim().is_empty() {
        return Reading::Empty;
    }
    match PageRange::parse(text).and_then(|range| range.resolve(count)) {
        Ok(numbers) => Reading::Numbers(numbers),
        Err(error) => Reading::Error(error),
    }
}

/// The items for the numbers of a reading: `at(number)` gives the page at a 1-based position of
/// the reference range; a number without a page is left out and each page is named once, where
/// the text first names it (a selection holds a page once).
pub fn pick<T: Copy + PartialEq>(numbers: &[u32], at: impl Fn(u32) -> Option<T>) -> Vec<T> {
    let mut items: Vec<T> = Vec::with_capacity(numbers.len());
    for &number in numbers {
        if let Some(item) = at(number)
            && !items.contains(&item)
        {
            items.push(item);
        }
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    fn numbers(text: &str, count: u32) -> Vec<u32> {
        match read(text, count) {
            Reading::Numbers(numbers) => numbers,
            other => panic!("{text}: {other:?}"),
        }
    }

    #[test]
    fn the_expressions_of_the_spec_name_the_pages_of_a_booklet_of_16() {
        assert_eq!(numbers("1-8, 13", 16).len(), 9);
        assert_eq!(
            numbers("gerade", 16),
            (1..=8).map(|n| n * 2).collect::<Vec<_>>()
        );
        assert_eq!(numbers(preset::EVEN, 16).len(), 8);
        assert_eq!(
            numbers(preset::ODD, 16),
            (0..8).map(|n| n * 2 + 1).collect::<Vec<_>>()
        );
        assert_eq!(numbers(preset::FIRST_HALF, 16), (1..=8).collect::<Vec<_>>());
        assert_eq!(
            numbers(preset::SECOND_HALF, 16),
            (9..=16).collect::<Vec<_>>()
        );
        assert_eq!(numbers(preset::ENDS, 16), vec![1, 16]);
        assert_eq!(numbers("1-n:4", 16), vec![1, 5, 9, 13]);
        assert_eq!(numbers(&preset::every(4), 16), vec![1, 5, 9, 13]);
        assert_eq!(numbers("(n-1)-n", 16), vec![15, 16]);
    }

    #[test]
    fn the_numbers_come_in_the_order_of_the_text_and_backwards_ranges_run_backwards() {
        assert_eq!(numbers("5, 2-3, 1", 16), vec![5, 2, 3, 1]);
        assert_eq!(numbers("4-1", 16), vec![4, 3, 2, 1]);
    }

    #[test]
    fn an_open_range_is_an_error_with_the_place_and_an_empty_text_is_not() {
        let Reading::Error(error) = read("1-", 16) else {
            panic!("`1-` must not be read");
        };
        assert!(error.span.start <= 2 && error.span.end >= 2, "{error:?}");
        assert_eq!(read("  ", 16), Reading::Empty);
        assert_eq!(read("1-8, 13", 16).count(), Some(9));
        assert_eq!(read("1-", 16).count(), None);
    }

    #[test]
    fn a_number_beyond_the_range_is_an_error() {
        assert!(matches!(read("17", 16), Reading::Error(_)));
    }

    #[test]
    fn a_page_named_twice_is_picked_once_and_a_missing_page_is_left_out() {
        let pages = [10_u32, 20, 30];
        let picked = pick(&[3, 1, 3, 9, 2], |n| pages.get(n as usize - 1).copied());
        assert_eq!(picked, vec![30, 10, 20]);
    }
}
