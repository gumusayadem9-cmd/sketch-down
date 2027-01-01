//! A list that is cheap to copy. Its slots lie in blocks that copies share until one of them
//! is written to, so that a document kept for undo costs only what has changed since.

use serde::de::{SeqAccess, Visitor};
use serde::ser::SerializeSeq;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::array::from_fn;
use std::ops::{Index, IndexMut};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

pub const BLOCK: usize = 64;

pub type Block<T> = [Option<T>; BLOCK];

#[derive(Clone, Debug)]
pub struct Store<T> {
    /// Slots beyond the end are empty.
    blocks: Vec<Arc<Block<T>>>,
    len: usize,
    /// Differs whenever the contents may, except for what `touch_up` changed.
    stamp: u64,
}

fn next_stamp() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

impl<T> Default for Store<T> {
    fn default() -> Self {
        Self { blocks: vec![], len: 0, stamp: 0 }
    }
}

impl<T> Store<T> {
    pub fn len(&self) -> usize {
        self.len
    }
    pub fn stamp(&self) -> u64 {
        self.stamp
    }
    pub fn get(&self, i: usize) -> Option<&T> {
        self.blocks.get(i / BLOCK)?[i % BLOCK].as_ref()
    }
    fn slots(&self) -> impl Iterator<Item = &Option<T>> {
        self.blocks.iter().flat_map(|b| b.iter()).take(self.len)
    }
    /// Size of what is not shared with another list, `more` being what a slot has on the heap.
    pub fn bytes_beside(&self, other: &Self, more: usize) -> usize {
        let shared = self.blocks.iter().zip(&other.blocks).filter(|(a, b)| Arc::ptr_eq(a, b)).count();
        (self.blocks.len() - shared) * BLOCK * (size_of::<Option<T>>() + more) + self.blocks.len() * 8
    }
    /// What is in use, with its number.
    pub fn live(&self) -> Live<'_, T> {
        Live { blocks: self.blocks.iter(), slots: [].iter(), at: 0 }
    }
}

impl<T: Clone> Store<T> {
    pub fn push(&mut self, x: T) -> u32 {
        let i = self.len;
        if i % BLOCK == 0 {
            self.blocks.push(Arc::new(from_fn(|_| None)));
        }
        self.len += 1;
        self[i] = Some(x);
        i as u32
    }
    /// Adds what is in another list, its empty slots as well, which keeps the numbers in step.
    pub fn extend(&mut self, other: &Self) {
        let all = self.slots().chain(other.slots()).cloned().collect();
        *self = all;
    }
    pub fn get_mut(&mut self, i: usize) -> Option<&mut T> {
        // Without writing to an empty slot's block.
        self.get(i)?;
        self[i].as_mut()
    }
    /// Changes something the stamp does not stand for.
    pub fn touch_up(&mut self, i: usize, f: impl FnOnce(&mut T)) {
        let stamp = self.stamp;
        if let Some(x) = self.get_mut(i) {
            f(x);
        }
        self.stamp = stamp;
    }
    pub fn take(&mut self, i: usize) -> Option<T> {
        self.get(i)?;
        self[i].take()
    }
    /// Changes those for which `when` holds, leaving blocks without any shared.
    pub fn change(&mut self, when: impl Fn(u32, &T) -> bool, mut f: impl FnMut(u32, &mut T)) {
        let mut any = false;
        for (k, b) in self.blocks.iter_mut().enumerate() {
            let number = |i: usize| (k * BLOCK + i) as u32;
            let wanted = |(i, x): (usize, &Option<T>)| x.as_ref().is_some_and(|x| when(number(i), x));
            let Some(first) = b.iter().enumerate().position(wanted) else { continue };
            any = true;
            for (i, x) in Arc::make_mut(b).iter_mut().enumerate().skip(first) {
                if let Some(x) = x
                    && (i == first || when(number(i), x))
                {
                    f(number(i), x);
                }
            }
        }
        if any {
            self.stamp = next_stamp();
        }
    }
    /// Forgets empty slots at the end.
    pub fn trim(&mut self) {
        while self.len > 0 && self.get(self.len - 1).is_none() {
            self.len -= 1;
        }
        self.blocks.truncate(self.len.div_ceil(BLOCK));
    }
}

impl<T> Index<usize> for Store<T> {
    type Output = Option<T>;
    fn index(&self, i: usize) -> &Option<T> {
        &self.blocks[i / BLOCK][i % BLOCK]
    }
}
impl<T: Clone> IndexMut<usize> for Store<T> {
    fn index_mut(&mut self, i: usize) -> &mut Option<T> {
        assert!(i < self.len);
        self.stamp = next_stamp();
        &mut Arc::make_mut(&mut self.blocks[i / BLOCK])[i % BLOCK]
    }
}

pub struct Live<'a, T> {
    blocks: std::slice::Iter<'a, Arc<Block<T>>>,
    slots: std::slice::Iter<'a, Option<T>>,
    at: u32,
}

impl<'a, T> Iterator for Live<'a, T> {
    type Item = (u32, &'a T);
    fn next(&mut self) -> Option<Self::Item> {
        loop {
            for x in self.slots.by_ref() {
                self.at += 1;
                if let Some(x) = x {
                    return Some((self.at - 1, x));
                }
            }
            self.slots = self.blocks.next()?.iter();
        }
    }
    fn fold<B, F: FnMut(B, Self::Item) -> B>(self, init: B, mut f: F) -> B {
        let (mut out, mut at) = (init, self.at);
        let mut run = |mut out: B, slots: std::slice::Iter<'a, Option<T>>| {
            for x in slots {
                if let Some(x) = x {
                    out = f(out, (at, x));
                }
                at += 1;
            }
            out
        };
        out = run(out, self.slots);
        for b in self.blocks {
            out = run(out, b.iter());
        }
        out
    }
}

impl<T: Clone> FromIterator<Option<T>> for Store<T> {
    fn from_iter<I: IntoIterator<Item = Option<T>>>(all: I) -> Self {
        let mut all = all.into_iter().fuse();
        let (mut blocks, mut len) = (vec![], 0);
        loop {
            let before = len;
            let b: Block<T> = from_fn(|_| {
                let x = all.next()?;
                len += 1;
                x
            });
            if len > before {
                blocks.push(Arc::new(b));
            }
            if len < before + BLOCK {
                return Self { blocks, len, stamp: next_stamp() };
            }
        }
    }
}

impl<T: Serialize> Serialize for Store<T> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut out = s.serialize_seq(Some(self.len))?;
        for x in self.slots() {
            out.serialize_element(x)?;
        }
        out.end()
    }
}
impl<'de, T: Deserialize<'de> + Clone> Deserialize<'de> for Store<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct List<T>(std::marker::PhantomData<T>);
        impl<'de, T: Deserialize<'de> + Clone> Visitor<'de> for List<T> {
            type Value = Store<T>;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a list")
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut all: A) -> Result<Store<T>, A::Error> {
                let mut fault = None;
                let next = std::iter::from_fn(|| all.next_element::<Option<T>>().unwrap_or_else(|e| {
                    fault = Some(e);
                    None
                }));
                let s = next.collect();
                fault.map_or(Ok(s), Err)
            }
        }
        d.deserialize_seq(List(std::marker::PhantomData))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_share_what_neither_changed() {
        let mut a: Store<u32> = (0..200).map(Some).collect();
        let b = a.clone();
        let shared = |a: &Store<u32>, b: &Store<u32>| a.blocks.iter().zip(&b.blocks).filter(|(x, y)| Arc::ptr_eq(x, y)).count();
        assert_eq!((a.len(), a.blocks.len(), shared(&a, &b)), (200, 4, 4));
        // Asking in vain changes nothing.
        a.change(|_, x| *x > 500, |_, _| unreachable!());
        assert!(a.get_mut(300).is_none() && a.take(300).is_none());
        assert_eq!((shared(&a, &b), a.stamp()), (4, b.stamp()));
        a.change(|i, _| i == 70 || i == 72, |i, x| *x = i * 10);
        assert_eq!((shared(&a, &b), a[70], a[71], a[72], b[70]), (3, Some(700), Some(71), Some(720), Some(70)));
        assert_ne!(a.stamp(), b.stamp());
        assert_eq!(a.take(199), Some(199));
        a[198] = None;
        a.trim();
        assert_eq!((a.len(), a.live().count(), a.live().last()), (198, 198, Some((197, &197))));
        for _ in 198..=192 + 64 {
            a.push(7);
        }
        assert_eq!((a.len(), a.blocks.len(), b.live().count()), (257, 5, 200));
        // Step by step and at once.
        a[3] = None;
        let mut steps = vec![];
        let mut l = a.live();
        while let Some(x) = l.next() {
            steps.push(x);
        }
        assert_eq!(steps, a.live().fold(vec![], |mut v, x| (v.push(x), v).1));
    }

    #[test]
    fn written_as_a_plain_list() {
        for n in [0, 1, 64, 65, 128] {
            let a: Store<u32> = (0..n).map(|i| Some(i).filter(|i| i % 3 != 1)).collect();
            let text = serde_json::to_string(&a).unwrap();
            assert_eq!(text, serde_json::to_string(&(0..n).map(|i| Some(i).filter(|i| i % 3 != 1)).collect::<Vec<_>>()).unwrap());
            let b: Store<u32> = serde_json::from_str(&text).unwrap();
            assert_eq!((b.len(), b.blocks.len(), serde_json::to_string(&b).unwrap()), (a.len(), a.blocks.len(), text));
        }
        assert!(serde_json::from_str::<Store<u32>>("[1,null,\"x\"]").is_err());
        assert!(serde_json::from_str::<Store<u32>>("[1,2").is_err());
    }
}
