//! .NET behaviour the C# core relies on, where Rust's standard library does something else.
//!
//! - `MathF.Round` and `Math.Round` round halves to even; Rust's `round` rounds them away from zero.
//! - `List<T>.Sort` is an unstable introsort, and the C# median cut sorts colours whose sort key ties, so the order it
//!   leaves equal keys in changes the palette. [`list_sort`] is a port of .NET's `ArraySortHelper<T>.IntrospectiveSort`
//!   for a `Comparison<T>`, so ties land where they land in C#.
//! - `Math.Clamp` throws when `min > max`; [`clamp`] returns `max` there instead of panicking.

use std::cmp::Ordering;

/// `(int)MathF.Round(x)`.
pub(crate) fn round_to_i32(x: f32) -> i32 {
    x.round_ties_even() as i32
}

/// `Math.Clamp(value, min, max)` for a valid range. C# throws for `min > max`; this gives `max` instead, so a call the
/// C# code would have failed on does not take the app down.
pub(crate) fn clamp(value: i32, min: i32, max: i32) -> i32 {
    value.max(min).min(max)
}

/// `Math.Clamp` for floats.
pub(crate) fn clamp_f32(value: f32, min: f32, max: f32) -> f32 {
    if value < min {
        min
    } else if value > max {
        max
    } else {
        value
    }
}

const INTROSORT_SIZE_THRESHOLD: usize = 16;

/// `List<T>.Sort(Comparison<T>)`: .NET's introsort, element moves included.
pub(crate) fn list_sort<T: Clone>(keys: &mut [T], mut cmp: impl FnMut(&T, &T) -> Ordering) {
    if keys.len() > 1 {
        // 2 * (BitOperations.Log2((uint)length) + 1)
        let depth = 2 * ((usize::BITS - 1 - keys.len().leading_zeros()) as i32 + 1);
        intro_sort(keys, depth, &mut cmp);
    }
}

fn less<T>(cmp: &mut impl FnMut(&T, &T) -> Ordering, a: &T, b: &T) -> bool {
    cmp(a, b) == Ordering::Less
}

fn swap_if_greater<T>(keys: &mut [T], cmp: &mut impl FnMut(&T, &T) -> Ordering, i: usize, j: usize) {
    if cmp(&keys[i], &keys[j]) == Ordering::Greater {
        keys.swap(i, j);
    }
}

fn intro_sort<T: Clone>(keys: &mut [T], mut depth_limit: i32, cmp: &mut impl FnMut(&T, &T) -> Ordering) {
    let mut partition_size = keys.len();
    while partition_size > 1 {
        if partition_size <= INTROSORT_SIZE_THRESHOLD {
            if partition_size == 2 {
                swap_if_greater(keys, cmp, 0, 1);
                return;
            }
            if partition_size == 3 {
                swap_if_greater(keys, cmp, 0, 1);
                swap_if_greater(keys, cmp, 0, 2);
                swap_if_greater(keys, cmp, 1, 2);
                return;
            }
            insertion_sort(&mut keys[..partition_size], cmp);
            return;
        }
        if depth_limit == 0 {
            heap_sort(&mut keys[..partition_size], cmp);
            return;
        }
        depth_limit -= 1;
        let p = pick_pivot_and_partition(&mut keys[..partition_size], cmp);
        intro_sort(&mut keys[p + 1..partition_size], depth_limit, cmp);
        partition_size = p;
    }
}

fn pick_pivot_and_partition<T: Clone>(keys: &mut [T], cmp: &mut impl FnMut(&T, &T) -> Ordering) -> usize {
    let hi = keys.len() - 1;
    let middle = hi >> 1;
    swap_if_greater(keys, cmp, 0, middle);
    swap_if_greater(keys, cmp, 0, hi);
    swap_if_greater(keys, cmp, middle, hi);
    let pivot = keys[middle].clone();
    keys.swap(middle, hi - 1);
    let (mut left, mut right) = (0usize, hi - 1);
    while left < right {
        loop {
            left += 1;
            if !less(cmp, &keys[left], &pivot) {
                break;
            }
        }
        loop {
            right -= 1;
            if !less(cmp, &pivot, &keys[right]) {
                break;
            }
        }
        if left >= right {
            break;
        }
        keys.swap(left, right);
    }
    if left != hi - 1 {
        keys.swap(left, hi - 1);
    }
    left
}

fn heap_sort<T: Clone>(keys: &mut [T], cmp: &mut impl FnMut(&T, &T) -> Ordering) {
    let n = keys.len();
    let mut i = n >> 1;
    while i >= 1 {
        down_heap(keys, i, n, cmp);
        i -= 1;
    }
    let mut i = n;
    while i > 1 {
        keys.swap(0, i - 1);
        down_heap(keys, 1, i - 1, cmp);
        i -= 1;
    }
}

fn down_heap<T: Clone>(keys: &mut [T], mut i: usize, n: usize, cmp: &mut impl FnMut(&T, &T) -> Ordering) {
    let d = keys[i - 1].clone();
    while i <= n >> 1 {
        let mut child = 2 * i;
        if child < n && less(cmp, &keys[child - 1], &keys[child]) {
            child += 1;
        }
        if !less(cmp, &d, &keys[child - 1]) {
            break;
        }
        keys[i - 1] = keys[child - 1].clone();
        i = child;
    }
    keys[i - 1] = d;
}

fn insertion_sort<T: Clone>(keys: &mut [T], cmp: &mut impl FnMut(&T, &T) -> Ordering) {
    for i in 0..keys.len() - 1 {
        let t = keys[i + 1].clone();
        let mut j = i as isize;
        while j >= 0 && less(cmp, &t, &keys[j as usize]) {
            keys[j as usize + 1] = keys[j as usize].clone();
            j -= 1;
        }
        keys[(j + 1) as usize] = t;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounds_halves_to_even() {
        assert_eq!(round_to_i32(2.5), 2);
        assert_eq!(round_to_i32(3.5), 4);
        assert_eq!(round_to_i32(-0.5), 0);
    }

    #[test]
    fn list_sort_sorts() {
        let mut values: Vec<i32> = (0..500).map(|i| (i * 7919) % 101).collect();
        list_sort(&mut values, |a, b| a.cmp(b));
        assert!(values.windows(2).all(|w| w[0] <= w[1]));
    }
}
