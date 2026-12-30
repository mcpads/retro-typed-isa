//! A numeric bound does not substitute for a symbolic entry identity.
use super::{Contract, Output, architecture::Register};
use std::ops::RangeInclusive;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Value<R> {
    Unknown,
    Entry(R),
    Upper(R),
    // Bits 31..0 still agree with this entry, with no extension guarantee.
    Low32(R),
    // Retain the source of exactly the low 32 bits, when known. This is
    // enough for JR on EE and insufficient for a scalar preservation claim.
    Word { source: Option<R>, signed: bool },
    Range(u64, u64),
}

pub(super) fn fits(first: u64, last: u64, signed: bool) -> bool {
    if signed {
        last <= 0x7fff_ffff || first >= 0xffff_ffff_8000_0000
    } else {
        last <= u64::from(u32::MAX)
    }
}

fn extend(n: u64, bytes: u8, signed: bool) -> u64 {
    let shift = 64 - 8 * bytes;
    if signed {
        (((n << shift) as i64) >> shift) as u64
    } else {
        (n << shift) >> shift
    }
}

impl<R: Register> Value<R> {
    pub(super) fn constant(v: u64) -> Self {
        Self::Range(v, v)
    }

    fn bounds(self, contract: &Contract<'_, R>) -> Option<(u64, u64)> {
        match self {
            Self::Range(a, b) => Some((a, b)),
            Self::Entry(r) => contract
                .requires
                .iter()
                .find(|(reg, _)| *reg == r)
                .map(|(_, x)| (*x.start(), *x.end())),
            Self::Word { signed: false, .. } => Some((0, u64::from(u32::MAX))),
            _ => None,
        }
    }

    pub(super) fn exact(self, contract: &Contract<'_, R>) -> Option<u64> {
        let (a, b) = self.bounds(contract)?;
        (a == b).then_some(a)
    }

    pub(super) fn within(self, contract: &Contract<'_, R>, bound: &RangeInclusive<u64>) -> bool {
        self.bounds(contract)
            .is_some_and(|(a, b)| bound.contains(&a) && bound.contains(&b))
    }

    pub(super) fn word(self, contract: &Contract<'_, R>) -> bool {
        matches!(self, Self::Word { signed: true, .. })
            || matches!(self, Self::Entry(r) if r==R::SP || contract.word_inputs.contains(&r))
            || self.bounds(contract).is_some_and(|(a, b)| fits(a, b, true))
    }

    pub(super) fn matches_entry(self, r: R, contract: &Contract<'_, R>) -> bool {
        self == Self::Entry(r)
            || self
                .exact(contract)
                .is_some_and(|n| Self::Entry(r).exact(contract) == Some(n))
    }

    fn low_source(self) -> Option<R> {
        match self {
            Self::Entry(r) | Self::Low32(r) => Some(r),
            Self::Word { source, .. } => source,
            _ => None,
        }
    }

    pub(super) fn low_only(self) -> Self {
        self.low_source().map_or(Self::Unknown, Self::Low32)
    }

    pub(super) fn returns_to_caller(self) -> bool {
        self == Self::Entry(R::RA) || (R::EE && self.low_source() == Some(R::RA))
    }

    pub(super) fn join(self, other: Self, contract: &Contract<'_, R>) -> Self {
        if self == other {
            return self;
        }
        if let Some(r) = self.low_source()
            && other.low_source() == Some(r)
        {
            return Self::Low32(r);
        }
        // Never turn equality of two ranges into identity. Arithmetic
        // requires singletons, so an expanding interval cannot drive
        // successive exact increments around a loop.
        if let (Some((a, b)), Some((c, d))) = (self.bounds(contract), other.bounds(contract)) {
            return Self::Range(a.min(c), b.max(d));
        }
        if self.word(contract) && other.word(contract) {
            return Self::Word {
                source: None,
                signed: true,
            };
        }
        Self::Unknown
    }

    pub(super) fn load(self, bytes: u8, signed: bool, contract: &Contract<'_, R>) -> Self {
        if bytes == 8 {
            return self;
        }
        if let Some(n) = self.exact(contract) {
            return Self::constant(extend(n, bytes, signed));
        }
        if bytes == 4 {
            if (signed && self.word(contract))
                || (!signed
                    && self
                        .bounds(contract)
                        .is_some_and(|(a, b)| fits(a, b, false)))
            {
                return self;
            }
            let source = self.low_source();
            // For instance, SW/LWU followed by SW/LW can restore a
            // sign-extended entry even when the intermediate value differs.
            if let Some(r) = source {
                let original = Self::Entry(r);
                if (signed && original.word(contract))
                    || (!signed
                        && original
                            .bounds(contract)
                            .is_some_and(|(a, b)| fits(a, b, false)))
                {
                    return original;
                }
            }
            return Self::Word { source, signed };
        }
        if signed {
            Self::Word {
                source: None,
                signed: true,
            }
        } else {
            Self::Range(0, extend(u64::MAX, bytes, false))
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Registers<R> {
    pub low: [Value<R>; 32],
    pub high: [Value<R>; 32],
}

impl<R: Register> Registers<R> {
    pub(super) fn entry() -> Self {
        Self {
            low: std::array::from_fn(|i| {
                if i == 0 {
                    Value::constant(0)
                } else {
                    Value::Entry(R::at(i))
                }
            }),
            high: std::array::from_fn(|i| {
                if i == 0 {
                    Value::constant(0)
                } else if R::EE {
                    Value::Upper(R::at(i))
                } else {
                    Value::Unknown
                }
            }),
        }
    }
    pub(super) fn get(&self, r: R) -> Value<R> {
        self.low[r.number()]
    }

    pub(super) fn assign(&mut self, r: R, v: Value<R>) {
        if r != R::ZERO {
            self.low[r.number()] = v;
        }
    }

    pub(super) fn after_call(&self, callee: &Contract<'_, R>) -> Self {
        let mut next = Self {
            low: [Value::Unknown; 32],
            high: [Value::Unknown; 32],
        };
        next.low[0] = Value::constant(0);
        next.high[0] = Value::constant(0);
        next.assign(R::SP, self.get(R::SP));
        for &r in callee.preserves {
            next.assign(r, self.get(r));
        }
        for &r in callee.preserves_upper {
            next.high[r.number()] = self.high[r.number()];
        }
        for (r, value) in callee.returns {
            let v = match value {
                Output::Entry(source) => self.get(*source),
                Output::Range(b) => Value::Range(*b.start(), *b.end()),
            };
            next.assign(*r, v);
        }
        next
    }

    pub(super) fn join(&mut self, other: &Self, contract: &Contract<'_, R>) {
        for (a, b) in self
            .low
            .iter_mut()
            .chain(&mut self.high)
            .zip(other.low.iter().chain(&other.high))
        {
            *a = a.join(*b, contract);
        }
    }
}
