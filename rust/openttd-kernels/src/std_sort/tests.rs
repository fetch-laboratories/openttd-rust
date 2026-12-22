/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The order of elements that compare equal, against the library the original is built with.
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

#[test]
fn order_of_equal_elements_matches_original() {
    type Key = fn(usize, usize) -> usize;
    let kinds: [(&str, Key); 5] = [
        ("equal", |_, _| 0),
        ("few", |i, _| (i * i * 31 + i * 17) % 7),
        ("ascending", |i, _| i / 2),
        ("descending", |i, n| (n - 1 - i) / 2),
        ("killer", killer),
    ];
    let oracle = oracle::parse(include_str!("order-oracle.txt"));
    for (name, key) in kinds {
        let mut rows = Vec::new();
        for n in [0_u16, 1, 16, 17, 256, 1000] {
            let mut ordering: Vec<u16> = (0..n).collect();
            let key = |id: u16| key(usize::from(id), usize::from(n));
            sort(&mut ordering, |&a, &b| key(a) < key(b));
            rows.push((format!("n {n}"), n.to_string()));
            for (row, ids) in ordering.chunks(16).enumerate() {
                let ids: Vec<String> = ids.iter().map(u16::to_string).collect();
                rows.push((format!("n {n}, row {row}"), ids.join(" ")));
            }
        }
        assert_eq!(oracle::check(&oracle, name, rows), 89, "{name}");
    }
}
