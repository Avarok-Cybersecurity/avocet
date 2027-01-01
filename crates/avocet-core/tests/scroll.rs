//! `analysis::scroll`: the distance a picture scrolled by, read off rows that repeat exactly.

use avocet_core::analysis::scroll::RowHashes;
use avocet_core::frame::Plane;
use avocet_core::params::presets::PRESETS;

const W: usize = 64;
const H: usize = 192;

/// Row `y` of an endless page: noise, or one flat colour where `flat` says so.
fn page(y: i32, x: usize, flat: fn(i32) -> bool) -> u8 {
    let mut s = (y as u32).wrapping_mul(0x9e37_79b9) ^ (x as u32).wrapping_mul(0x85eb_ca6b);
    s = (s ^ (s >> 15)).wrapping_mul(0x2c1b_3c6d);
    if flat(y) { 200 } else { (s >> 24) as u8 }
}

fn picture(px: impl Fn(usize, usize) -> u8) -> RowHashes {
    let mut p = Plane::new(W, H);
    for y in 0..H {
        for x in 0..W {
            p.set(x, y, px(x, y));
        }
    }
    RowHashes::of(&p)
}

fn scrolled(by: i32, flat: fn(i32) -> bool) -> RowHashes {
    picture(|x, y| page(y as i32 + by, x, flat))
}

#[test]
fn a_scrolled_page_gives_its_distance_in_either_direction() {
    let never = |_| false;
    let first = scrolled(1000, never);
    for by in [-150, -49, -1, 1, 37, 64, 150] {
        assert_eq!(scrolled(1000 + by, never).distance_from(&first), by, "scrolled by {by}");
    }
}

#[test]
fn the_moved_macroblocks_are_named() {
    let still = |_| false;
    let copied = scrolled(5, still).copied_from(&scrolled(0, still), 5);
    let across = 4;
    assert_eq!(copied.len() % across, 0);
    let last = copied.len() - across;
    assert!(copied[..last].iter().all(|&c| c), "moved whole");
    assert!(
        !copied[last..].iter().any(|&c| c),
        "their rows come from below the picture"
    );
    let wrong = scrolled(5, still).copied_from(&scrolled(0, still), 4);
    assert!(!wrong.iter().any(|&c| c));
}

#[test]
fn flat_rows_do_not_vote() {
    // Nine rows in ten are blank; the others still say how far the page went.
    let blank = |y: i32| y % 10 != 0;
    assert_eq!(scrolled(47, blank).distance_from(&scrolled(0, blank)), 47);
}

#[test]
fn a_still_or_an_unrelated_picture_has_distance_0() {
    let never = |_| false;
    let first = scrolled(0, never);
    assert_eq!(first.distance_from(&first), 0, "still");
    assert_eq!(scrolled(5000, never).distance_from(&first), 0, "unrelated");
}

#[test]
fn a_repeating_pattern_gives_no_distance() {
    // Every row occurs many times, so none says where it came from.
    let stripes = |by: usize| picture(move |x, y| if (y + by) % 8 < 4 { x as u8 } else { 255 - x as u8 });
    assert_eq!(stripes(3).distance_from(&stripes(0)), 0);
}

#[test]
fn a_few_rows_that_match_by_chance_are_no_scroll() {
    let never = |_| false;
    let first = scrolled(0, never);
    let mostly_new = picture(|x, y| page(if y < 7 { y as i32 + 20 } else { y as i32 + 9000 }, x, never));
    assert_eq!(mostly_new.distance_from(&first), 0);
}

#[test]
fn every_row_searches_for_scrolls() {
    assert!(PRESETS.iter().all(|r| r.scroll));
}

/// A picture 16 columns wide whose columns `moved` says so scrolled by 5 rows; the others show
/// rows never seen before.
fn partly_scrolled(moved: fn(usize) -> bool) -> [RowHashes; 2] {
    partly_scrolled_as(moved, RowHashes::of)
}

/// `partly_scrolled`, hashed by `hashes`.
fn partly_scrolled_as(moved: fn(usize) -> bool, hashes: fn(&Plane) -> RowHashes) -> [RowHashes; 2] {
    let never = |_| false;
    [0, 5].map(|by| {
        let mut p = Plane::new(256, H);
        for y in 0..H {
            for x in 0..256 {
                let row = if moved(x / 16) || by == 0 {
                    y as i32 + by
                } else {
                    y as i32 + 9000
                };
                p.set(x, y, page(row, x, never));
            }
        }
        hashes(&p)
    })
}

#[test]
fn a_scroll_is_looked_for_in_every_fourth_column_first() {
    let [first, half] = partly_scrolled(|column| column < 8);
    assert_eq!(half.distance_from(&first), 5, "half of the picture scrolled");
    // Camera pictures leave after the sample, so a scroll that the sample cannot see is none.
    let [first, between] = partly_scrolled(|column| column % 4 != 0);
    assert_eq!(
        between.distance_from(&first),
        0,
        "only columns outside the sample scrolled"
    );
}

/// A row that codes no B pictures by content hashes one column in sixteen and reads the
/// distance off those alone.
#[test]
fn a_sample_of_the_columns_gives_the_distance_too() {
    let page_at = |by: i32| {
        let mut p = Plane::new(256, H);
        for y in 0..H {
            for x in 0..256 {
                p.set(x, y, page(y as i32 + by, x, |_| false));
            }
        }
        p
    };
    let first = RowHashes::sample_of(&page_at(1000));
    for by in [-49, 5, 64] {
        let moved = RowHashes::sample_of(&page_at(1000 + by));
        assert_eq!(moved.distance_from(&first), by, "scrolled by {by}");
    }
    assert_eq!(RowHashes::sample_of(&page_at(1000)).distance_from(&first), 0, "still");
    assert_eq!(
        RowHashes::sample_of(&page_at(5000)).distance_from(&first),
        0,
        "unrelated"
    );
    assert_ne!(
        first,
        RowHashes::of(&page_at(1000)),
        "fifteen columns in sixteen are not hashed"
    );
}

/// What the sample does not hold it cannot see, and a picture that did not scroll pays for a
/// sixteenth of its columns.
#[test]
fn the_sample_holds_one_column_in_sixteen() {
    let [first, one] = partly_scrolled_as(|column| column == 0, RowHashes::sample_of);
    assert_eq!(one.distance_from(&first), 5, "the column it holds scrolled");
    let [first, others] = partly_scrolled_as(|column| column != 0, RowHashes::sample_of);
    assert_eq!(others.distance_from(&first), 0, "only the other fifteen scrolled");
    let [first, others] = partly_scrolled_as(|column| column != 0, RowHashes::of);
    assert_eq!(others.distance_from(&first), 5, "every column held");
}
