/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The order of elements that compare equal, against the library the original is
//! built with.
use super::*;
use crate::oracle;

/// Musser's median-of-three killer with its values halved, so that each occurs twice. It
/// exhausts the partitioning depth, so its longer cases reach the heapsort.
fn killer(i: usize, n: usize) -> usize {
    let half = n / 2;
    let value = if i >= half {
        2 * (i - half + 1)
    } else if i.is_multiple_of(2) {
        i + 1
    } else {
        half + i
    };
    value / 2
}

/// A killer for the selection of the middle element, with its values halved: the median of three
/// is always among the least. From 64 elements on, it exhausts the partitioning depth, so it
/// reaches the heap.
fn middle_killer(i: usize, n: usize) -> usize {
    let half = n / 2;
    let value = if i >= half {
        2 * (i - half)
    } else if i.is_multiple_of(2) {
        n - i % 7
    } else {
        i
    };
    value / 2
}

type Key = fn(usize, usize) -> usize;
/// The kinds of keys, each a function of an ID and the number of IDs.
const KINDS: [(&str, Key); 5] = [
    ("equal", |_, _| 0),
    ("few", |i, _| (i * i * 31 + i * 17) % 7),
    ("ascending", |i, _| i / 2),
    ("descending", |i, n| (n - 1 - i) / 2),
    ("killer", killer),
];

/// The oracle's rows of an ordering: 16 IDs in each.
fn id_rows(what: &str, ordering: &[u16]) -> impl Iterator<Item = (String, String)> {
    ordering.chunks(16).enumerate().map(move |(row, ids)| {
        let ids: Vec<String> = ids.iter().map(u16::to_string).collect();
        (format!("{what}, row {row}"), ids.join(" "))
    })
}

#[test]
fn order_of_equal_elements_matches_original() {
    let oracle = oracle::parse(include_str!("order-oracle.txt"));
    for (name, key) in KINDS {
        let mut rows = Vec::new();
        for n in [0_u16, 1, 16, 17, 256, 1000] {
            let mut ordering: Vec<u16> = (0..n).collect();
            let key = |id: u16| key(usize::from(id), usize::from(n));
            sort(&mut ordering, |&a, &b| key(a) < key(b));
            rows.push((format!("n {n}"), n.to_string()));
            rows.extend(id_rows(&format!("n {n}"), &ordering));
        }
        assert_eq!(oracle::check(&oracle, name, rows), 89, "{name}");
    }
}

/// `nth_element` at the middle and `partition` below the element found there, as the k-d tree
/// calls them.
#[test]
fn selection_and_partition_of_equal_elements_match_original() {
    let oracle = oracle::parse(include_str!("order-oracle.txt"));
    for (name, key) in KINDS
        .into_iter()
        .chain([("middle-killer", middle_killer as Key)])
    {
        let mut rows = Vec::new();
        for n in [1_u16, 2, 3, 4, 16, 17, 256, 1000] {
            let mut ordering: Vec<u16> = (0..n).collect();
            let key = |id: u16| key(usize::from(id), usize::from(n));
            let mid = ordering.len() / 2;
            nth_element(&mut ordering, mid, |&a, &b| key(a) < key(b));
            let selected = ordering[mid];
            rows.push((format!("nth of {n}"), format!("{n} {selected}")));
            rows.extend(id_rows(&format!("nth of {n}"), &ordering));
            let split = partition(&mut ordering, |&id| key(id) < key(selected));
            rows.push((format!("split of {n}"), split.to_string()));
            rows.extend(id_rows(&format!("split of {n}"), &ordering));
        }
        let name = format!("nth-{name}");
        assert_eq!(oracle::check(&oracle, &name, rows), 188, "{name}");
    }
}
