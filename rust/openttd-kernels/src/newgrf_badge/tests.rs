//! Tests of `newgrf_badge.rs`, with expectations from the original `newgrf_badge.cpp`.
//!
//! Each test holds [`testing::lock`], which serializes the process-wide badges, and resets
//! them before it fills them.
use super::testing::{fill, lock, seen};
use super::*;

/// The index and class index of the live badge `badge`.
#[expect(unsafe_code, reason = "field-sized loads of the test's live badge")]
fn ids(badge: *const Badge) -> (u32, u32) {
    (
        read_field!(badge, index).base(),
        read_field!(badge, class_index).base(),
    )
}

/// The label of the live badge `badge`.
#[expect(unsafe_code, reason = "the test's live badge, borrowed for one copy")]
fn label(badge: *const Badge) -> Vec<u8> {
    // SAFETY: The badge is live, and the borrow ends with the copy.
    unsafe { (*badge).label.as_slice() }.to_vec()
}

/// The classes' badges, in class order.
#[expect(unsafe_code, reason = "a copy of the serialized class vector")]
fn classes() -> Vec<u32> {
    // SAFETY: The test holds the lock; the borrow ends with the copy.
    unsafe { &*CLASSES.get() }
        .as_slice()
        .iter()
        .map(|c| c.base())
        .collect()
}

/// `GetOrCreateBadge`: an existing label returns its badge and creates nothing; a new label
/// with no separator is a class badge, which takes the next index and the next class index; a
/// new member of a class that does not exist creates the class badge first, so the class has
/// the lower index, and the member takes the class's class index; a label with two separators
/// belongs to the class before the first. The returned badge is live after the vector grew.
#[test]
fn get_or_create_badge_creates_classes_first() {
    let _lock = lock();
    reset_badges();

    let first = get_or_create_badge(b"power");
    assert_eq!(ids(first), (0, 0));
    assert_eq!(get_or_create_badge(b"power"), first);
    assert_eq!(badges_size(), 1);

    // A member of a new class: the class is created first.
    let member = get_or_create_badge(b"colour/red");
    assert_eq!(ids(member), (2, 1));
    assert_eq!(label(get_badge(BadgeID::from_base(1))), b"colour");
    assert_eq!(ids(get_badge(BadgeID::from_base(1))), (1, 1));
    // A member of an existing class takes its class index and creates no class.
    let blue = get_or_create_badge(b"colour/blue");
    assert_eq!(ids(blue), (3, 1));
    // Two separators: the class is the part before the first.
    let deep = get_or_create_badge(b"power/steam/high");
    assert_eq!(ids(deep), (4, 0));
    assert_eq!(classes(), [0, 1]);

    // Grow the vector well past its capacity; each returned badge is the badge at its index.
    for i in 0..64 {
        let badge = get_or_create_badge(format!("x{i}").as_bytes());
        assert_eq!(badge, get_badge(BadgeID::from_base(5 + i)));
        assert_eq!(label(badge), format!("x{i}").as_bytes());
    }
    assert_eq!(
        label(get_or_create_badge(b"colour/blue")),
        b"colour/blue".to_vec()
    );
    assert_eq!(get_badge(BadgeID::from_base(69)), std::ptr::null_mut());
    assert_eq!(
        label(get_class_badge(BadgeClassID::from_base(1))),
        b"colour"
    );
    assert_eq!(
        get_class_badge(BadgeClassID::from_base(66)),
        std::ptr::null_mut()
    );
    assert_eq!(label(get_badge_by_label(b"x7")), b"x7");
    assert_eq!(get_badge_by_label(b"x64"), std::ptr::null_mut());
    reset_badges();
}

/// `AppendCopyableBadgeList`: of the source's badges, one already present, one past the
/// table and one without `Copy` are skipped; the two copyable ones are pushed in the source's
/// order, and only they gain the feature.
#[test]
#[expect(unsafe_code, reason = "field-sized stores to the test's live badges")]
fn append_copyable_badge_list_skips_present_missing_and_uncopyable_badges() {
    let _lock = lock();
    fill(5);
    let copy = BadgeFlags::from_element(BadgeFlag::Copy);
    for index in [0, 1, 3] {
        write_field!(get_badge(BadgeID::from_base(index)), flags, copy);
    }
    let mut dst = vec![BadgeID::from_base(0)];
    let src = [0, 9, 2, 3, 1].map(BadgeID::from_base);
    append_copyable_badge_list(&mut dst, &src, GrfSpecFeature::GSF_ROADVEHICLES);
    assert_eq!(dst, [0, 3, 1].map(BadgeID::from_base));
    let road = GrfSpecFeatures::from_elements(&[GrfSpecFeature::GSF_ROADVEHICLES]);
    assert_eq!(seen(), [(1, road), (3, road)]);
    reset_badges();
}

/// `ApplyBadgeFeaturesToClassBadges`: each class badge gains the features of its members and
/// of itself, and `HasText` where any member has a name.
#[test]
#[expect(unsafe_code, reason = "field-sized accesses of the test's live badges")]
fn class_badges_gain_their_members_features_and_text() {
    let _lock = lock();
    reset_badges();
    let red = read_field!(get_or_create_badge(b"colour/red"), index);
    let size = read_field!(get_or_create_badge(b"size/big"), index);
    mark_badge_seen(red, GrfSpecFeature::GSF_TRAINS);
    mark_badge_seen(size, GrfSpecFeature::GSF_HOUSES);
    write_field!(get_badge(red), name, StringID::from_base(7));
    apply_badge_features_to_class_badges();
    let trains = GrfSpecFeatures::from_elements(&[GrfSpecFeature::GSF_TRAINS]);
    let houses = GrfSpecFeatures::from_elements(&[GrfSpecFeature::GSF_HOUSES]);
    assert_eq!(seen(), [(0, trains), (1, trains), (2, houses), (3, houses)]);
    let has_text = |index: u32| {
        read_field!(get_badge(BadgeID::from_base(index)), flags).test(BadgeFlag::HasText)
    };
    assert_eq!(
        [has_text(0), has_text(1), has_text(2), has_text(3)],
        [true, false, false, false]
    );
    reset_badges();
}
