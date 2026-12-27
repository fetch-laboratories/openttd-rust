/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `std::sort`, `std::nth_element` and `std::partition` with the element order the original's
//! Linux build gives. The C++ standard leaves the order of elements that compare equal to the
//! library, so where the original reorders such elements the order its library produces is the
//! specification, on every platform.
//!
//! The order is libstdc++'s. `sort` is a quicksort that partitions around a median of three until
//! a range has at most [`THRESHOLD`] elements, a heapsort for a range whose partitioning went too
//! deep, and an insertion sort over the nearly sorted whole. `nth_element` partitions the same way
//! but follows only the part that holds the element it selects.

use std::cmp::Ordering;

/// The longest range partitioning leaves to the final insertion sort.
const THRESHOLD: usize = 16;

/// `std::sort(range, less)`, `less` being a strict weak ordering.
pub fn sort<T: Copy>(range: &mut [T], mut less: impl FnMut(&T, &T) -> bool) {
    let Some(log2) = range.len().checked_ilog2() else {
        return;
    };
    quicksort(range, 2 * log2, &mut less);
    insertion_sort(range, &mut less);
}

/// `std::nth_element(range.begin(), range.begin() + nth, range.end(), less)`: puts at `nth` the
/// element a sort would put there, no element before it ordering later and none after it earlier.
pub(crate) fn nth_element<T: Copy>(
    mut range: &mut [T],
    mut nth: usize,
    mut less: impl FnMut(&T, &T) -> bool,
) {
    if nth >= range.len() {
        return;
    }
    let mut depth = 2 * range.len().ilog2();
    while range.len() > 3 {
        if depth == 0 {
            heap_select(range, nth, &mut less);
            return;
        }
        depth -= 1;
        let cut = partition_around_median(range, &mut less);
        let (head, tail) = std::mem::take(&mut range).split_at_mut(cut);
        if cut <= nth {
            range = tail;
            nth -= cut;
        } else {
            range = head;
        }
    }
    insertion_sort(range, &mut less);
}

/// `std::partition(range, first)`: moves the elements for which `first` holds before the others and
/// returns where the others begin.
pub(crate) fn partition<T>(range: &mut [T], mut first: impl FnMut(&T) -> bool) -> usize {
    let (mut i, mut j) = (0, range.len());
    loop {
        while i < j && first(&range[i]) {
            i += 1;
        }
        if i == j {
            return i;
        }
        j -= 1;
        while i < j && !first(&range[j]) {
            j -= 1;
        }
        if i == j {
            return i;
        }
        range.swap(i, j);
        i += 1;
    }
}

/// Partitions `range` until each part has at most [`THRESHOLD`] elements, every element of a
/// part ordering no later than those of the next. A part still longer after `depth`
/// partitionings is sorted outright.
fn quicksort<T: Copy>(mut range: &mut [T], mut depth: u32, less: &mut impl FnMut(&T, &T) -> bool) {
    while range.len() > THRESHOLD {
        if depth == 0 {
            heapsort(range, less);
            return;
        }
        depth -= 1;
        let cut = partition_around_median(range, less);
        let (head, tail) = std::mem::take(&mut range).split_at_mut(cut);
        quicksort(tail, depth, less);
        range = head;
    }
}

/// Partitions `range` around the median of three of its elements and returns where the second
/// part begins.
fn partition_around_median<T: Copy>(
    range: &mut [T],
    less: &mut impl FnMut(&T, &T) -> bool,
) -> usize {
    let pivot = median_of_three(range, less);
    range.swap(0, pivot);
    split(range, less)
}

/// The index of the median of the second, the middle and the last element.
fn median_of_three<T>(range: &[T], less: &mut impl FnMut(&T, &T) -> bool) -> usize {
    let (a, b, c) = (1, range.len() / 2, range.len() - 1);
    if less(&range[a], &range[b]) {
        if less(&range[b], &range[c]) {
            b
        } else if less(&range[a], &range[c]) {
            c
        } else {
            a
        }
    } else if less(&range[a], &range[c]) {
        a
    } else if less(&range[b], &range[c]) {
        c
    } else {
        b
    }
}

/// Splits the elements after the pivot `range[0]` and returns where the second part begins.
/// Elements equal to the pivot stop both scans and are exchanged.
fn split<T: Copy>(range: &mut [T], less: &mut impl FnMut(&T, &T) -> bool) -> usize {
    let pivot = range[0];
    let mut i = 1;
    let mut j = range.len();
    loop {
        while less(&range[i], &pivot) {
            i += 1;
        }
        j -= 1;
        while less(&pivot, &range[j]) {
            j -= 1;
        }
        if i >= j {
            return i;
        }
        range.swap(i, j);
        i += 1;
    }
}

/// Makes `range` a heap whose root is the greatest element.
fn make_heap<T: Copy>(range: &mut [T], less: &mut impl FnMut(&T, &T) -> bool) {
    for parent in (0..range.len() / 2).rev() {
        let value = range[parent];
        sift(range, parent, value, less);
    }
}

/// Puts the element a sort would put at `nth` there, through a heap of the first `nth + 1`
/// elements whose root each later, smaller element replaces.
fn heap_select<T: Copy>(range: &mut [T], nth: usize, less: &mut impl FnMut(&T, &T) -> bool) {
    let (heap, rest) = range.split_at_mut(nth + 1);
    make_heap(heap, less);
    for element in rest {
        if less(element, &heap[0]) {
            let value = std::mem::replace(element, heap[0]);
            sift(heap, 0, value, less);
        }
    }
    heap.swap(0, nth);
}

/// Sorts `range` through a heap.
fn heapsort<T: Copy>(range: &mut [T], less: &mut impl FnMut(&T, &T) -> bool) {
    make_heap(range, less);
    for end in (1..range.len()).rev() {
        let value = range[end];
        range[end] = range[0];
        sift(&mut range[..end], 0, value, less);
    }
}

/// Places `value` in the subheap below `top`, whose own element is free: the hole goes down to
/// a leaf along the greater children, then up again to where `value` belongs.
fn sift<T: Copy>(heap: &mut [T], top: usize, value: T, less: &mut impl FnMut(&T, &T) -> bool) {
    let mut hole = top;
    loop {
        let right = 2 * hole + 2;
        let child = match right.cmp(&heap.len()) {
            Ordering::Less if !less(&heap[right], &heap[right - 1]) => right,
            // The last parent of a heap of even length has a left child only.
            Ordering::Less | Ordering::Equal => right - 1,
            Ordering::Greater => break,
        };
        heap[hole] = heap[child];
        hole = child;
    }
    while hole > top {
        let parent = (hole - 1) / 2;
        if !less(&heap[parent], &value) {
            break;
        }
        heap[hole] = heap[parent];
        hole = parent;
    }
    heap[hole] = value;
}

/// Sorts `range`, keeping the order of elements that compare equal.
///
/// Each of the first [`THRESHOLD`] elements is compared with the front of the range before the
/// search from behind. That changes no order, as an element less than the front is less than all
/// between, but the comparisons of a list of engines call `NewGRF` callbacks, which the profiler
/// writes down.
fn insertion_sort<T: Copy>(range: &mut [T], less: &mut impl FnMut(&T, &T) -> bool) {
    for i in 1..range.len() {
        let value = range[i];
        if i < THRESHOLD && less(&value, &range[0]) {
            range.copy_within(..i, 1);
            range[0] = value;
            continue;
        }
        let mut hole = i;
        while hole > 0 && less(&value, &range[hole - 1]) {
            range[hole] = range[hole - 1];
            hole -= 1;
        }
        range[hole] = value;
    }
}

#[cfg(test)]
mod tests;
