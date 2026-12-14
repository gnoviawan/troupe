//! [`Revised`]: a value that takes a new revision on every mutable borrow, so a view can keep
//! what it derives from the value (a transcript's rows) until the revision moves, instead of
//! comparing or hashing the value each frame.

use std::ops::{Deref, DerefMut};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Revisions are unique across every `Revised` in the process, so a revision read from one
/// state never matches another state's, even after the first is dropped.
static NEXT: AtomicU64 = AtomicU64::new(1);

fn next() -> u64 {
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// `T` with a revision that moves whenever it is borrowed mutably, whether or not the borrow
/// changes anything. Reads go through `Deref`; equality, `Debug` and serde see only `T`.
pub struct Revised<T> {
    value: T,
    rev: u64,
}

impl<T> Revised<T> {
    pub fn new(value: T) -> Self {
        Revised { value, rev: next() }
    }

    /// The revision: equal across two reads only when no mutable borrow came between them.
    #[must_use]
    pub fn rev(&self) -> u64 {
        self.rev
    }
}

impl<T> Deref for Revised<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.value
    }
}

impl<T> DerefMut for Revised<T> {
    fn deref_mut(&mut self) -> &mut T {
        self.rev = next();
        &mut self.value
    }
}

impl<T> From<T> for Revised<T> {
    fn from(value: T) -> Self {
        Revised::new(value)
    }
}

impl<T: Default> Default for Revised<T> {
    fn default() -> Self {
        Revised::new(T::default())
    }
}

impl<T: Clone> Clone for Revised<T> {
    fn clone(&self) -> Self {
        Revised { value: self.value.clone(), rev: self.rev }
    }
}

impl<T: PartialEq> PartialEq for Revised<T> {
    fn eq(&self, other: &Self) -> bool {
        self.value == other.value
    }
}

impl<T: std::fmt::Debug> std::fmt::Debug for Revised<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.value.fmt(f)
    }
}

impl<T: Serialize> Serialize for Revised<T> {
    fn serialize<Z: Serializer>(&self, serializer: Z) -> Result<Z::Ok, Z::Error> {
        self.value.serialize(serializer)
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Revised<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        T::deserialize(deserializer).map(Revised::new)
    }
}

impl<'a, T> IntoIterator for &'a Revised<T>
where
    &'a T: IntoIterator,
{
    type Item = <&'a T as IntoIterator>::Item;
    type IntoIter = <&'a T as IntoIterator>::IntoIter;

    fn into_iter(self) -> Self::IntoIter {
        IntoIterator::into_iter(&self.value)
    }
}

impl<'a, T> IntoIterator for &'a mut Revised<T>
where
    &'a mut T: IntoIterator,
{
    type Item = <&'a mut T as IntoIterator>::Item;
    type IntoIter = <&'a mut T as IntoIterator>::IntoIter;

    fn into_iter(self) -> Self::IntoIter {
        self.rev = next();
        IntoIterator::into_iter(&mut self.value)
    }
}
