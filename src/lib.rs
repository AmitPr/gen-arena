//! A generational Arena allocator.
#![allow(unused)]

use std::marker::PhantomData;

/// A generational arena.
///
/// Implementations hand back opaque handles that become invalid once their slot
/// is removed and later reused with a newer generation.
trait Arena<T> {
    /// The handle type used to address entries in the arena.
    type Handle;

    /// Inserts `value` and returns a handle for later access.
    fn insert(&mut self, value: T) -> Self::Handle;

    /// Removes the value for `handle` if the handle still refers to a live slot.
    fn remove(&mut self, handle: Self::Handle) -> Option<T>;

    /// Returns a shared reference for `handle` if it is still valid.
    fn get(&self, handle: Self::Handle) -> Option<&T>;

    /// Returns a mutable reference for `handle` if it is still valid.
    fn get_mut(&mut self, handle: Self::Handle) -> Option<&mut T>;

    /// Iterates over all live values in the arena.
    fn iter<'a>(&'a self) -> impl Iterator<Item = &'a T>
    where
        T: 'a;

    /// Iterates mutably over all live values in the arena.
    fn iter_mut<'a>(&'a mut self) -> impl Iterator<Item = &'a mut T>
    where
        T: 'a;
}

#[derive(Copy, Clone)]
/// A single arena slot containing an optional value and its generation counter.
struct Slot<T> {
    generation: u32,
    value: Option<T>,
}

impl<T> Slot<T> {
    /// Creates an empty slot with the provided generation.
    const fn new(generation: u32) -> Self {
        Self {
            generation,
            value: None,
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
/// A stable reference into an arena.
///
/// Handles combine a slot index with a generation so stale handles can be
/// rejected after removal and reuse.
pub struct Handle {
    generation: u32,
    index: usize,
}

impl Handle {
    /// Creates a handle for `index` at `generation`.
    const fn new(generation: u32, index: usize) -> Self {
        Self { generation, index }
    }
}

/// A fixed-capacity generational arena backed by an array.
///
/// Removed slots are placed on a free list and reused on future inserts. When a
/// slot is reused, its generation is incremented so older handles stop working.
pub struct SizedArena<T, const CAP: usize = { u16::MAX as usize }> {
    slots: [Slot<T>; CAP],
    free_list: Vec<usize>,
    next_free: usize,
}

impl<T, const CAP: usize> SizedArena<T, CAP> {
    /// Creates an empty arena with capacity `CAP`.
    pub const fn new() -> Self {
        Self {
            slots: [const { Slot::new(0) }; CAP],
            free_list: Vec::new(),
            next_free: 0,
        }
    }
}

impl<T, const CAP: usize> Arena<T> for SizedArena<T, CAP> {
    type Handle = Handle;

    fn insert(&mut self, value: T) -> Self::Handle {
        let (index, reused) = if let Some(index) = self.free_list.pop() {
            (index, true)
        } else {
            let index = self.next_free;
            self.next_free += 1;
            (index, false)
        };

        let slot = &mut self.slots[index];
        slot.generation += u32::from(reused);
        slot.value = Some(value);
        Handle::new(slot.generation, index)
    }

    fn remove(&mut self, handle: Self::Handle) -> Option<T> {
        let slot = &mut self.slots[handle.index];
        if slot.generation != handle.generation {
            return None;
        }
        slot.value
            .take()
            .inspect(|_| self.free_list.push(handle.index))
    }

    fn get(&self, handle: Self::Handle) -> Option<&T> {
        let slot = &self.slots[handle.index];
        if slot.generation == handle.generation {
            slot.value.as_ref()
        } else {
            None
        }
    }

    fn get_mut(&mut self, handle: Self::Handle) -> Option<&mut T> {
        let slot = &mut self.slots[handle.index];
        if slot.generation == handle.generation {
            slot.value.as_mut()
        } else {
            None
        }
    }

    fn iter<'a>(&'a self) -> impl Iterator<Item = &'a T>
    where
        T: 'a,
    {
        self.slots.iter().filter_map(|slot| slot.value.as_ref())
    }

    fn iter_mut<'a>(&'a mut self) -> impl Iterator<Item = &'a mut T>
    where
        T: 'a,
    {
        self.slots.iter_mut().filter_map(|slot| slot.value.as_mut())
    }
}

/// A growable generational arena backed by a `Vec`.
///
/// Like `SizedArena`, this arena invalidates stale handles by bumping slot
/// generations when removed slots are reused, but it can grow as needed.
pub struct DynArena<T> {
    slots: Vec<Slot<T>>,
    free_list: Vec<usize>,
}

impl<T> DynArena<T> {
    /// Creates an empty growable arena.
    pub const fn new() -> Self {
        Self {
            slots: Vec::new(),
            free_list: Vec::new(),
        }
    }
}

impl<T> Arena<T> for DynArena<T> {
    type Handle = Handle;

    fn insert(&mut self, value: T) -> Self::Handle {
        if let Some(index) = self.free_list.pop() {
            let slot = &mut self.slots[index];
            slot.generation += 1;
            slot.value = Some(value);
            Handle::new(slot.generation, index)
        } else {
            let index = self.slots.len();
            self.slots.push(Slot {
                generation: 0,
                value: Some(value),
            });
            Handle::new(0, index)
        }
    }

    fn remove(&mut self, handle: Self::Handle) -> Option<T> {
        let slot = self.slots.get_mut(handle.index)?;
        if slot.generation != handle.generation {
            return None;
        }
        slot.value
            .take()
            .inspect(|_| self.free_list.push(handle.index))
    }

    fn get(&self, handle: Self::Handle) -> Option<&T> {
        let slot = self.slots.get(handle.index)?;
        if slot.generation == handle.generation {
            slot.value.as_ref()
        } else {
            None
        }
    }

    fn get_mut(&mut self, handle: Self::Handle) -> Option<&mut T> {
        let slot = self.slots.get_mut(handle.index)?;
        if slot.generation == handle.generation {
            slot.value.as_mut()
        } else {
            None
        }
    }

    fn iter<'a>(&'a self) -> impl Iterator<Item = &'a T>
    where
        T: 'a,
    {
        self.slots.iter().filter_map(|slot| slot.value.as_ref())
    }

    fn iter_mut<'a>(&'a mut self) -> impl Iterator<Item = &'a mut T>
    where
        T: 'a,
    {
        self.slots.iter_mut().filter_map(|slot| slot.value.as_mut())
    }
}

impl<T, const CAP: usize> Default for SizedArena<T, CAP> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> Default for DynArena<T> {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::{Arena, DynArena, Handle, SizedArena};

    fn stale_handle_is_invalidated_after_reuse<A>(mut arena: A)
    where
        A: Arena<String, Handle = Handle>,
    {
        let first = arena.insert("first".to_owned());
        let second = arena.insert("second".to_owned());

        assert_eq!(arena.remove(first), Some("first".to_owned()));

        let replacement = arena.insert("replacement".to_owned());
        // Reusing a slot must advance its generation so the old handle cannot
        // accidentally read, mutate, or remove the replacement value.
        assert!(arena.get(first).is_none());
        assert!(arena.get_mut(first).is_none());
        assert_eq!(arena.remove(first), None);

        assert_eq!(
            arena.get(replacement).map(String::as_str),
            Some("replacement")
        );
        assert_eq!(arena.get(second).map(String::as_str), Some("second"));
    }

    fn iterators_skip_holes_and_iter_mut_touches_only_live_values<A>(mut arena: A)
    where
        A: Arena<i32, Handle = Handle>,
    {
        let first = arena.insert(10);
        let removed = arena.insert(20);
        let third = arena.insert(30);

        assert_eq!(arena.remove(removed), Some(20));

        let values: Vec<_> = arena.iter().copied().collect();
        assert_eq!(values, vec![10, 30]);

        for value in arena.iter_mut() {
            *value *= -1;
        }

        assert_eq!(arena.get(first), Some(&-10));
        assert_eq!(arena.get(third), Some(&-30));
    }

    #[test]
    fn sized_arena_invalidates_stale_handles_after_slot_reuse() {
        stale_handle_is_invalidated_after_reuse(SizedArena::<String, 4>::new());
    }

    #[test]
    fn sized_arena_iterators_skip_removed_slots() {
        iterators_skip_holes_and_iter_mut_touches_only_live_values(SizedArena::<i32, 4>::new());
    }

    #[test]
    fn sized_arena_reuses_recently_freed_slot_first() {
        let mut arena = SizedArena::<&str, 4>::new();
        let first = arena.insert("first");
        let second = arena.insert("second");
        let third = arena.insert("third");

        assert_eq!(arena.remove(first), Some("first"));
        assert_eq!(arena.remove(third), Some("third"));

        let reused_third = arena.insert("reused-third");
        let reused_first = arena.insert("reused-first");

        // `free_list` is a stack, so the most recently freed slot should be
        // reused first.
        assert_eq!(reused_third.index, third.index);
        assert_eq!(reused_first.index, first.index);
        assert_eq!(arena.get(second), Some(&"second"));
    }

    #[test]
    fn dynamic_arena_invalidates_stale_handles_after_slot_reuse() {
        stale_handle_is_invalidated_after_reuse(DynArena::<String>::new());
    }

    #[test]
    fn dynamic_arena_iterators_skip_removed_slots() {
        iterators_skip_holes_and_iter_mut_touches_only_live_values(DynArena::<i32>::new());
    }

    #[test]
    fn dynamic_arena_ignores_out_of_bounds_handles() {
        let mut arena = DynArena::<&str>::new();
        let valid = arena.insert("value");
        // Forge a handle with a valid-looking generation but an index past the
        // end of the backing storage.
        let invalid = Handle::new(valid.generation, valid.index + 10);

        assert_eq!(arena.get(invalid), None);
        assert_eq!(arena.get_mut(invalid), None);
        assert_eq!(arena.remove(invalid), None);
        assert_eq!(arena.get(valid), Some(&"value"));
    }

    #[test]
    fn removing_same_dynamic_handle_twice_does_not_reuse_slot_twice() {
        let mut arena = DynArena::<&str>::new();
        let handle = arena.insert("value");

        assert_eq!(arena.remove(handle), Some("value"));
        assert_eq!(arena.remove(handle), None);

        let first_reuse = arena.insert("next");
        let second_insert = arena.insert("other");

        // A failed second removal must not push the same index into the free
        // list again, or we'd hand out the same slot twice here.
        assert_eq!(first_reuse.index, handle.index);
        assert_ne!(second_insert.index, handle.index);
    }
}
