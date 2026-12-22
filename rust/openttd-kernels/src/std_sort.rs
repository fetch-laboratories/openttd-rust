/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `std::sort` with the element order the original's Linux build gives. The C++ standard leaves
//! the order of elements that compare equal to the library, so where the original sorts such
//! elements the order its library produces is the specification, on every platform.
//!
//! The order is libstdc++'s: quicksort partitions around a median of three until a range has at
//! most [`THRESHOLD`] elements, heapsort for a range whose partitioning went too deep, and an
//! insertion sort over the nearly sorted whole.

/// The longest range partitioning leaves to the final insertion sort.
const THRESHOLD: usize = 16;

/// `std::sort(range, less)`, `less` being a strict weak ordering.
pub(crate) fn sort<T: Copy>(range: &mut [T], mut less: impl FnMut(&T, &T) -> bool) {
    let Some(log2) = range.len().checked_ilog2() else {
        return;
    };
    partition(range, 2 * log2, &mut less);
    insertion_sort(range, &mut less);
}

/// Partitions `range` until each part has at most [`THRESHOLD`] elements, every element of a
/// part ordering no later than those of the next. A part still longer after `depth`
/// partitionings is sorted outright.
fn partition<T: Copy>(mut range: &mut [T], mut depth: u32, less: &mut impl FnMut(&T, &T) -> bool) {
    while range.len() > THRESHOLD {
        if depth == 0 {
            heapsort(range, less);
            return;
        }
        depth -= 1;
        let pivot = median_of_three(range, less);
        range.swap(0, pivot);
        let cut = split(range, less);
        let (head, tail) = std::mem::take(&mut range).split_at_mut(cut);
        partition(tail, depth, less);
        range = head;
    }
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

/// Sorts `range` through a heap whose root is the greatest element.
fn heapsort<T: Copy>(range: &mut [T], less: &mut impl FnMut(&T, &T) -> bool) {
    for parent in (0..range.len() / 2).rev() {
        let value = range[parent];
        sift(range, parent, value, less);
    }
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
        let child = if right < heap.len() {
            if less(&heap[right], &heap[right - 1]) {
                right - 1
            } else {
                right
            }
        } else if right == heap.len() {
            // The last parent of a heap of even length has a left child only.
            right - 1
        } else {
            break;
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
fn insertion_sort<T: Copy>(range: &mut [T], less: &mut impl FnMut(&T, &T) -> bool) {
    for i in 1..range.len() {
        let value = range[i];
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
