//! Exact forward partitions of two input bytes.

use super::{
    GuardError, Proof,
    guard::{taken, target},
};
use ::sm83::{AluOperation::Cp, ByteOperand::A, ByteRegister, Condition, Instruction as I};
use std::{collections::BTreeMap, ops::Range};

use GuardError::{Invalid, WordRoute};

#[derive(Clone, Copy)]
enum Half {
    High,
    Low,
}

// Each group is a Cartesian product. A comparison splits just one axis.
// Keep groups separate at a join so correlated high and low bytes stay paired.
#[derive(Clone)]
struct Group {
    high: Vec<u8>,
    low: Vec<u8>,
    accumulator: Half,
    comparison: Option<(Half, u8)>,
}

impl Group {
    fn all() -> Self {
        Self {
            high: (0..=u8::MAX).collect(),
            low: (0..=u8::MAX).collect(),
            accumulator: Half::High,
            comparison: None,
        }
    }

    fn axis(&mut self, half: Half) -> &mut Vec<u8> {
        match half {
            Half::High => &mut self.high,
            Half::Low => &mut self.low,
        }
    }

    fn split(mut self, pc: u16, cc: Condition) -> Result<(Self, Self), GuardError> {
        let (half, n) = self
            .comparison
            .ok_or(Invalid(pc, "no comparison for word test"))?;
        // Copy only the unchanged axis. Each byte on the compared axis
        // belongs to exactly one successor.
        let values = std::mem::take(self.axis(half));
        let mut other = self.clone();
        (*self.axis(half), *other.axis(half)) = values.into_iter().partition(|&x| taken(cc, x, n));
        Ok((self, other))
    }
}

impl Proof {
    /// Check the first exit for every 16-bit input with the high byte in
    /// A and the low byte in `low` at entry. The caller establishes where
    /// those bytes came from. [Self::verify_padded_words] verifies the loads
    /// and the surrounding loop for a length-delimited array.
    ///
    /// Admit CP immediate, loading A from the low register, NOP and forward
    /// JR/JP decisions. A load preserves the comparison that set the flags.
    /// An outside destination is a first exit regardless of its address.
    pub fn verify_word_routes(
        &self,
        interval: Range<u16>,
        low: ByteRegister,
        expected: impl Fn(u16) -> u16,
    ) -> Result<(), GuardError> {
        self.verify_single_entry(interval.clone())?;
        if low == ByteRegister::A {
            return Err(Invalid(interval.start, "low byte aliases the accumulator"));
        }
        let mut pending = BTreeMap::from([(interval.start, vec![Group::all()])]);
        for (&pc, (_, op)) in self.before.range(interval.clone()) {
            let op = op.ok_or(Invalid(pc, "missing word decision"))?;
            let next = pc + op.encoded_len() as u16;
            let branch = target(pc, &op);
            if branch.is_some_and(|dest| interval.contains(&dest) && dest <= pc) {
                return Err(Invalid(pc, "back edge inside word test"));
            }
            let groups = pending.remove(&pc).unwrap_or_default();
            let mut send = |dest: u16, group: Group| -> Result<(), GuardError> {
                if group.high.is_empty() || group.low.is_empty() {
                    return Ok(());
                }
                if interval.contains(&dest) {
                    pending.entry(dest).or_default().push(group);
                } else {
                    for &hi in &group.high {
                        for &lo in &group.low {
                            let word = u16::from_be_bytes([hi, lo]);
                            let want = expected(word);
                            if dest != want {
                                return Err(WordRoute(pc, word, want, dest));
                            }
                        }
                    }
                }
                Ok(())
            };
            match op {
                I::JumpIf(cc, _) | I::JumpRelativeIf(cc, _) => {
                    let dest = branch.ok_or(Invalid(pc, "missing conditional target"))?;
                    for group in groups {
                        let (yes, no) = group.split(pc, cc)?;
                        send(dest, yes)?;
                        send(next, no)?;
                    }
                }
                I::Jump(_) | I::JumpRelative(_) | I::Nop => {
                    let dest = if op == I::Nop {
                        next
                    } else {
                        branch.ok_or(Invalid(pc, "missing jump target"))?
                    };
                    for group in groups {
                        send(dest, group)?;
                    }
                }
                I::Load8(A, src) if src.register() == Some(low) => {
                    for mut group in groups {
                        group.accumulator = Half::Low;
                        send(next, group)?;
                    }
                }
                I::AluImmediate(Cp, n) => {
                    for mut group in groups {
                        group.comparison = Some((group.accumulator, n));
                        send(next, group)?;
                    }
                }
                _ => return Err(Invalid(pc, "unsupported word test instruction")),
            }
        }
        if let Some((&pc, _)) = pending.first_key_value() {
            return Err(Invalid(pc, "word test destination is not an instruction"));
        }
        Ok(())
    }
}
