//! Process-private, demand-committed route pools. No pointers in the protocol.
use super::route::Node;
use std::{mem::size_of, ptr::NonNull};
use windows_sys::Win32::System::Memory::*;

pub struct Storage {
    base: NonNull<u8>,
    count: usize,
    stride: usize,
    live: Vec<bool>,
    committed: usize,
}

impl Storage {
    pub fn new(count: usize, slots: usize, budget: usize) -> Option<Self> {
        if count == 0 || count > 524288 || !(1..=65536).contains(&slots) {
            return None;
        }
        let stride = (count * size_of::<Node>()).next_power_of_two().max(65536);
        let bytes = stride.checked_mul(slots)?;
        if bytes > 16usize << 30 || budget < stride || budget > 12usize << 30 {
            return None;
        }
        // SAFETY: reserve a private range. It is never represented by a single
        // Rust slice, nor read before committing and initializing a slot.
        let base = NonNull::new(
            unsafe { VirtualAlloc(std::ptr::null(), bytes, MEM_RESERVE, PAGE_NOACCESS) }.cast(),
        )?;
        Some(Self {
            base,
            count,
            stride,
            live: vec![false; slots],
            committed: budget / stride,
        })
    }
    pub fn offset(&self, slot: usize) -> Option<usize> {
        self.live.get(slot).map(|_| slot * self.stride)
    }
    pub fn insert(&mut self, slot: usize, values: &[Node]) -> Option<usize> {
        let offset = self.offset(slot)?;
        if self.live[slot] || values.len() != self.count || self.committed == 0 {
            return None;
        }
        // SAFETY: the aligned disjoint slot lies within this reservation.
        // Node has no drop glue and all of its fields have plain value semantics.
        const {
            assert!(!std::mem::needs_drop::<Node>());
        }
        unsafe {
            let at = self.base.as_ptr().add(offset);
            if VirtualAlloc(
                at.cast(),
                self.count * size_of::<Node>(),
                MEM_COMMIT,
                PAGE_READWRITE,
            )
            .is_null()
            {
                return None;
            }
            std::ptr::copy_nonoverlapping(values.as_ptr(), at.cast(), self.count);
        }
        self.live[slot] = true;
        self.committed -= 1;
        Some(offset)
    }
    pub fn nodes(&mut self, slot: usize) -> Option<&mut [Node]> {
        let offset = self.offset(slot)?;
        if !self.live[slot] {
            return None;
        }
        // SAFETY: only initialized slots are live, and the exclusive borrow
        // prevents both aliasing and decommit for the lifetime of the slice.
        Some(unsafe {
            std::slice::from_raw_parts_mut(self.base.as_ptr().add(offset).cast(), self.count)
        })
    }
    pub fn remove(&mut self, slot: usize) -> Option<()> {
        let offset = self.offset(slot)?;
        if !self.live[slot] {
            return None;
        }
        // SAFETY: the exclusive borrow excludes surviving node references.
        if unsafe {
            VirtualFree(
                self.base.as_ptr().add(offset).cast(),
                self.stride,
                MEM_DECOMMIT,
            )
        } == 0
        {
            return None;
        }
        self.live[slot] = false;
        self.committed += 1;
        Some(())
    }
}
impl Drop for Storage {
    fn drop(&mut self) {
        // SAFETY: unique owner of the initial reservation, including holes.
        unsafe {
            VirtualFree(self.base.as_ptr().cast(), 0, MEM_RELEASE);
        }
    }
}
