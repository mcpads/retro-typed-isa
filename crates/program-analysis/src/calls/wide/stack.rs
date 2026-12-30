//! Signed offsets from entry SP. Saves are separate from allocated
//! space: freeing and reallocating bytes never resurrects their values.
use super::{
    Contract,
    architecture::{Data, Register},
    values::{Registers, Value},
};
use std::collections::BTreeMap;

// A store supplies the low bytes of its source at each supported
// subwidth. Invalidate these projections independently on a partial
// write. Never assemble unrelated pieces into a new 64-bit identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Stack<R>(BTreeMap<(i64, u8), Value<R>>);

pub(super) fn low_at(first: i64, width: u8, part: u8, little: bool) -> i64 {
    first + if little { 0 } else { i64::from(width - part) }
}

pub(super) fn start(depth: u32, args: u32, alignment: u32, disp: i16, size: u8) -> Option<i64> {
    if alignment < u32::from(size) {
        return None;
    }
    let sp = -i64::from(depth);
    let address = sp + i64::from(disp);
    // Only EE SQ and LQ use a containing block. The addition is
    // performed before discarding the low four bits (EE pp. 141, 287).
    let first = if size == 16 { address & !15 } else { address };
    let n = i64::from(size);
    (first % n == 0 && first >= sp && first + n <= i64::from(args)).then_some(first)
}

pub(super) fn separate(at: i64, size: u8, first: i64, end: i64) -> bool {
    first == end || at + i64::from(size) <= first || at >= end
}

impl<R: Register> Stack<R> {
    pub(super) fn new() -> Self {
        Self(BTreeMap::new())
    }

    pub(super) fn join(&mut self, other: &Self, contract: &Contract<'_, R>) {
        self.0.retain(|at, value| {
            let Some(b) = other.0.get(at) else {
                return false;
            };
            *value = value.join(*b, contract);
            *value != Value::Unknown
        });
    }

    pub(super) fn forget(&mut self, first: i64, end: i64) {
        self.0
            .retain(|&(at, size), _| separate(at, size, first, end));
    }

    fn store(&mut self, first: i64, size: u8, value: Value<R>) {
        if value == Value::Unknown {
            return;
        }
        for part in [1, 2, 4, 8] {
            if part <= size {
                self.0
                    .insert((low_at(first, size, part, R::EE), part), value);
            }
        }
    }

    fn load(&self, at: i64, size: u8) -> Value<R> {
        if let Some(&saved) = self.0.get(&(at, size)) {
            return saved;
        }
        if size == 8
            && let Some(&word) = self.0.get(&(low_at(at, 8, 4, R::EE), 4))
        {
            return word.low_only();
        }
        Value::Unknown
    }

    pub(super) fn access(
        &mut self,
        regs: &mut Registers<R>,
        contract: &Contract<'_, R>,
        depth: u32,
        alignment: u32,
        operand: (Data, R, i16),
    ) -> Option<()> {
        let (op, r, disp) = operand;
        let (Data::Load(size, _) | Data::Store(size)) = op;
        let first = start(depth, contract.stack_arguments, alignment, disp, size)?;
        let scalar = size.min(8);
        // EE is little endian. Treat each half of a quadword separately.
        match op {
            Data::Store(_) => {
                self.forget(first, first + i64::from(size));
                self.store(first, scalar, regs.get(r));
                if size == 16 {
                    self.store(first + 8, 8, regs.high[r.number()]);
                }
            }
            Data::Load(_, signed) => {
                if r == R::SP {
                    return None;
                }
                let v = self.load(first, scalar).load(scalar, signed, contract);
                regs.assign(r, v);
                if size == 16 && r != R::ZERO {
                    regs.high[r.number()] = self.load(first + 8, 8);
                }
            }
        }
        Some(())
    }
}
