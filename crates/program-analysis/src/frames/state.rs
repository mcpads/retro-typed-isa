//! Identity of register contents and private stack saves. Offset zero
//! denotes the current SP. Keys in the map count down from the entry SP.
use super::Violation;
use std::collections::BTreeMap;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Save<R> {
    bytes: u32,
    source: Value<R>,
}

impl<R> Save<R> {
    // A slot covers (key - bytes, key] in descending stack coordinates.
    fn inside(&self, key: u32, depth: u32) -> bool {
        key <= depth
    }

    fn disjoint(&self, key: u32, low: u32, high: u32) -> bool {
        key <= low || key - self.bytes >= high
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Value<R> {
    Entry(R),
    #[cfg(feature = "m68000-core")]
    FramePointer(u32),
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct State<R> {
    registers: Vec<(R, Option<Value<R>>)>,
    saves: BTreeMap<u32, Save<R>>,
    pub depth: u32,
}

impl<R: Copy + Eq> State<R> {
    pub fn new(domain: &[R]) -> Self {
        Self {
            registers: domain.iter().map(|&r| (r, Some(Value::Entry(r)))).collect(),
            saves: BTreeMap::new(),
            depth: 0,
        }
    }
    pub fn join(&self, other: &Self) -> Option<Self> {
        if self.depth != other.depth {
            return None;
        }
        let mut common = self.clone();
        for ((_, v), (_, b)) in common.registers.iter_mut().zip(&other.registers) {
            if *v != *b {
                *v = None;
            }
        }
        common.saves.retain(|k, v| other.saves.get(k) == Some(v));
        Some(common)
    }
    pub fn get(&self, r: R) -> Option<Value<R>> {
        self.registers.iter().find(|(reg, _)| *reg == r)?.1
    }
    #[cfg(feature = "m68000-core")]
    pub fn mark(&mut self, r: R) {
        self.set(r, Some(Value::FramePointer(self.depth)))
    }
    #[cfg(feature = "m68000-core")]
    pub fn unwind(&mut self, r: R) -> Result<(), Violation> {
        let Some((_, Some(Value::FramePointer(depth)))) =
            self.registers.iter().find(|(reg, _)| *reg == r)
        else {
            return Err(Violation::Stack);
        };
        self.release(self.depth.checked_sub(*depth).ok_or(Violation::Stack)?)
    }
    pub fn set(&mut self, r: R, value: Option<Value<R>>) {
        if let Some((_, v)) = self.registers.iter_mut().find(|(reg, _)| *reg == r) {
            *v = value
        }
    }
    pub fn forget(&mut self, mut written: impl FnMut(R) -> bool) {
        for (reg, value) in &mut self.registers {
            if written(*reg) {
                *value = None
            }
        }
    }
    pub fn reserve(&mut self, bytes: u32) -> Result<(), Violation> {
        self.depth = self.depth.checked_add(bytes).ok_or(Violation::Stack)?;
        Ok(())
    }
    pub fn release(&mut self, bytes: u32) -> Result<(), Violation> {
        self.depth = self.depth.checked_sub(bytes).ok_or(Violation::Stack)?;
        self.saves.retain(|&k, saved| saved.inside(k, self.depth));
        Ok(())
    }
    // In the reversed coordinate system this access occupies (low,high].
    fn key(&self, offset: u32, bytes: u32) -> Result<u32, Violation> {
        self.depth
            .checked_sub(offset)
            .filter(|&k| bytes > 0 && k >= bytes)
            .ok_or(Violation::Stack)
    }
    pub fn store(
        &mut self,
        offset: u32,
        bytes: u32,
        source: Option<Value<R>>,
    ) -> Result<(), Violation> {
        let high = self.key(offset, bytes)?;
        let low = high - bytes;
        self.saves.retain(|&k, saved| saved.disjoint(k, low, high));
        if let Some(source) = source {
            self.saves.insert(high, Save { bytes, source });
        }
        Ok(())
    }
    pub fn load(&self, offset: u32, bytes: u32) -> Result<Option<Value<R>>, Violation> {
        let k = self.key(offset, bytes)?;
        Ok(self
            .saves
            .get(&k)
            .filter(|s| s.bytes == bytes)
            .map(|s| s.source))
    }
}

#[cfg(kani)]
mod proofs;
