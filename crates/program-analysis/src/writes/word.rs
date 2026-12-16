use crate::superh::sh2_text;
use sh2::{Instruction as I, Register as R};
use std::collections::BTreeMap;

/// An operation on the low 16 bits of the running value, modulo 65536.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sh2WordOp {
    /// Multiply by the low word of this entry register using MULU.W.
    MultiplyUnsigned(R),
    /// Add the low word of this entry register.
    Add(R),
    /// Add a sign-extended immediate.
    AddImmediate(i8),
    /// AND with a word read from a particular immutable literal.
    Mask {
        /// Address of the MOV.W literal.
        address: u32,
        /// Expected bits in the literal.
        bits: u16,
    },
}

/// Store address in terms of registers on entry to the fragment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sh2WordAddress {
    /// MOV.W to an unmodified pointer or its copy.
    Register(R),
    /// MOV.W through a base plus R0, each holding an entry value.
    Indexed {
        /// Register supplying the base.
        base: R,
        /// Register supplying the implicit R0 index.
        index: R,
    },
}

/// A low-word expression and the one store that consumes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sh2WordStore<'a> {
    /// Entry pointer for the initial MOV.W.
    pub source: R,
    /// Required operations, in execution order.
    pub operations: &'a [Sh2WordOp],
    /// Address at the final store.
    pub destination: Sh2WordAddress,
    /// Require the store in the slot of a BRA to this address, or no branch.
    pub branch: Option<u32>,
}

/// Failure to establish the value or destination of an SH-2 store.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum Sh2WordError {
    /// Invalid code, literal or branch placement.
    #[error("invalid SH-2 word store placement")]
    Placement,
    /// Missing load or store, unexpected transfer or wrong exit.
    #[error("invalid SH-2 word store sequence")]
    Sequence,
    /// An operation does not have the required inputs.
    #[error("unproved SH-2 word operation at {0:#010x}")]
    Operation(u32),
    /// The store lacks the required final value or address.
    #[error("unproved SH-2 word store at {0:#010x}")]
    Store(u32),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Origin {
    Entry(R),
    Step(usize),
    Literal(u32, u16),
}

impl Sh2WordStore<'_> {
    /// Check one contiguous fragment, entered at its first load outside
    /// a slot. Pass the immutable word literals in image byte order.
    /// MOV copies and STS MACL preserve provenance. Only the specified
    /// arithmetic and a final optional BRA are admitted between load and
    /// store. The result holds for all values of the dynamic input word.
    ///
    /// The caller checks entry values, incoming edges, clobbers, alignment,
    /// bounds, disjointness through aliases and normal completion.
    #[doc = concat!("\n```rust\n", include_str!("../../examples/checked_sh2_store.rs"), "\n```")]
    pub fn verify(
        self,
        code: &[(u32, I)],
        literals: &[(u32, [u8; 2])],
    ) -> Result<(), Sh2WordError> {
        use Origin::*;
        use Sh2WordError::*;
        use Sh2WordOp as Op;

        let text = sh2_text(code).ok_or(Placement)?;
        let mut pool = BTreeMap::new();
        for &(at, bytes) in literals {
            if !at.is_multiple_of(2)
                || (text.first()..=text.last()).contains(&at)
                || pool.insert(at, u16::from_be_bytes(bytes)).is_some()
            {
                return Err(Placement);
            }
        }
        let [(_, I::MovWLoad { rm, rn }), body @ .., (store, last)] = code else {
            return Err(Sequence);
        };
        if *rm != self.source {
            return Err(Sequence);
        }
        let body = match (self.branch, body) {
            (None, _) => body,
            (Some(exit), [ops @ .., (pc, I::Bra { disp })])
                if pc.checked_add_signed(4 + 2 * i32::from(*disp)) == Some(exit)
                    && !(text.first()..=text.last()).contains(&exit)
                    && !pool.contains_key(&exit) =>
            {
                ops
            }
            _ => return Err(Sequence),
        };

        // A step number names the entire chain so far. A saved copy of
        // an earlier intermediate can never satisfy a later requirement.
        let reg = |r: R| usize::from(r.index());
        let mut regs: [_; 16] = std::array::from_fn(|i| Entry(R::new(i as u8).unwrap()));
        regs[reg(*rn)] = Step(0);
        let mut macl = None;
        let mut n = 0;
        for &(pc, op) in body {
            let operand = |a: R, b: R| match (regs[reg(a)], regs[reg(b)]) {
                (Step(i), other) | (other, Step(i)) if i == n => Some(other),
                _ => None,
            };
            let (operation, result) = match op {
                I::MovReg { rm, rn } => {
                    regs[reg(rn)] = regs[reg(rm)];
                    continue;
                }
                I::MovWPcRel { rn, .. } => {
                    let address = op.literal_pool_address(pc).ok_or(Operation(pc))?;
                    let bits = *pool.get(&address).ok_or(Operation(pc))?;
                    regs[reg(rn)] = Literal(address, bits);
                    continue;
                }
                I::StsMacl { rn } => {
                    regs[reg(rn)] = macl.ok_or(Operation(pc))?;
                    continue;
                }
                I::MulU { rm, rn } => {
                    let Some(Entry(r)) = operand(rm, rn) else {
                        return Err(Operation(pc));
                    };
                    (Op::MultiplyUnsigned(r), None)
                }
                I::Add { rm, rn } => {
                    let Some(Entry(r)) = operand(rm, rn) else {
                        return Err(Operation(pc));
                    };
                    (Op::Add(r), Some(rn))
                }
                I::AddImm { rn, imm } if regs[reg(rn)] == Step(n) => {
                    (Op::AddImmediate(imm), Some(rn))
                }
                I::And { rm, rn } => {
                    let Some(Literal(address, bits)) = operand(rm, rn) else {
                        return Err(Operation(pc));
                    };
                    (Op::Mask { address, bits }, Some(rn))
                }
                _ => return Err(Operation(pc)),
            };
            if self.operations.get(n) != Some(&operation) {
                return Err(Operation(pc));
            }
            n += 1;
            if let Some(rn) = result {
                regs[reg(rn)] = Step(n);
            } else {
                macl = Some(Step(n));
            }
        }
        let value = match (*last, self.destination) {
            (I::MovWStore { rm, rn }, Sh2WordAddress::Register(base))
                if regs[reg(rn)] == Entry(base) =>
            {
                rm
            }
            (I::MovWR0StoreIndexed { rm, rn }, Sh2WordAddress::Indexed { base, index })
                if regs[reg(rn)] == Entry(base) && regs[reg(R::R0)] == Entry(index) =>
            {
                rm
            }
            _ => return Err(Store(*store)),
        };
        if n != self.operations.len() || regs[reg(value)] != Step(n) {
            return Err(Store(*store));
        }
        Ok(())
    }
}
