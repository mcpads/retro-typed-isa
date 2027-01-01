use super::{Call, Contract, Violation};
use crate::{RegisterProfile, writes::RequiredWrites};
use ::sm83::{
    ByteOperand, ByteRegister as R, IndirectAddress, Instruction as I, InstructionSemantics,
    Location, MemoryAddress, Register16, Sm83, StackRegister,
};
use typed_isa_core::AccessKind;

/// Origin of a whole byte. A site denotes a reaching definition, not a
/// guarantee that different executions of that instruction agree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// Value in a physical register at entry.
    Input(R),
    /// Packed flags at entry.
    Flags,
    /// Byte at entry SP plus this offset.
    Stack(u16),
    /// A known numerical value.
    Constant(u8),
    /// A direct load into A at this instruction.
    Load(u16),
    /// Packed flags following a flag write at this instruction.
    FlagWrite(u16),
    /// Register supplied by a returning call at the indicated site.
    Result(u16, R),
    /// Packed flags supplied by a returning call.
    ResultFlags(u16),
    /// Declared stack output at a call site and pre-call SP offset.
    ResultByte(u16, u16),
}

type Byte = Option<Origin>;

// A unique PUSH may save different values on different paths.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct StackByte {
    value: Byte,
    push: Option<u16>,
}

fn origins(origin: impl Fn(R) -> Origin) -> [Byte; 7] {
    let mut bytes = [None; 7];
    for r in [R::A, R::B, R::C, R::D, R::E, R::H, R::L] {
        bytes[r as usize] = Some(origin(r));
    }
    bytes
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hl {
    Untracked,
    Stack(i32),
    Ambiguous,
}

impl Hl {
    fn offset(self, delta: i32) -> Self {
        match self {
            Self::Stack(i) => Self::Stack(i - delta),
            other => other,
        }
    }
}

/// Register and stack byte origins. Unresolved values have no origin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    registers: [Byte; 7],
    flags: Byte,
    // The last byte is at current SP. Indices from the bottom remain
    // stable across pushes, even when HL still points into the old frame.
    bytes: Vec<StackByte>,
    hl: Hl,
}

impl Frame {
    pub(super) fn new(len: u16) -> Self {
        Self {
            registers: origins(Origin::Input),
            flags: Some(Origin::Flags),
            bytes: (0..len)
                .rev()
                .map(|n| StackByte {
                    value: Some(Origin::Stack(n)),
                    push: None,
                })
                .collect(),
            hl: Hl::Untracked,
        }
    }

    /// Identity of the byte currently held in a physical register.
    pub fn register(&self, reg: R) -> Option<Origin> {
        self.registers[reg as usize]
    }

    /// Identity of the packed upper nibble of F, with the low bits zero.
    pub fn flags(&self) -> Option<Origin> {
        self.flags
    }

    /// Number of live bytes, including remaining incoming bytes.
    pub fn depth(&self) -> u16 {
        self.bytes.len() as u16
    }

    /// Byte at current SP plus an offset. None for unknown or outside.
    pub fn stack(&self, offset: u16) -> Option<Origin> {
        self.bytes
            .iter()
            .rev()
            .nth(usize::from(offset))
            .and_then(|b| b.value)
    }

    #[cfg(feature = "sm83")]
    pub(super) fn pushed_word(&self, pc: u16, prior_depth: u16) -> Option<u16> {
        let index = usize::from(prior_depth);
        self.bytes
            .get(index..index + 2)?
            .iter()
            .all(|b| b.push == Some(pc))
            .then(|| self.depth() - prior_depth - 2)
    }

    #[cfg(feature = "sm83")]
    pub(super) fn hl_stack_offset(&self) -> Option<u16> {
        let Hl::Stack(index) = self.hl else {
            return None;
        };
        let offset = i32::from(self.depth()) - 1 - index;
        u16::try_from(offset).ok().filter(|&n| n < self.depth())
    }

    pub(super) fn join(&self, other: &Self) -> Option<Self> {
        if self.depth() != other.depth() {
            return None;
        }
        let mut result = self.clone();
        if self.hl != other.hl {
            result.hl = Hl::Ambiguous;
        }
        for (a, b) in result.bytes.iter_mut().zip(&other.bytes) {
            if a.value != b.value {
                a.value = None;
            }
            if a.push != b.push {
                a.push = None;
            }
        }
        for (a, b) in result
            .registers
            .iter_mut()
            .chain([&mut result.flags])
            .zip(other.registers.iter().chain([&other.flags]))
        {
            if a != b {
                *a = None;
            }
        }
        Some(result)
    }

    pub(super) fn link_depth(&self, pc: u16) -> Result<u16, Violation> {
        self.depth()
            .checked_add(2)
            .ok_or(Violation::Frame(pc, "stack depth overflow"))
    }

    pub(super) fn check_return(&self, pc: u16, c: &Contract<'_>) -> Result<(), Violation> {
        let n = c
            .return_offset
            .ok_or(Violation::Frame(pc, "unexpected RET"))?;
        if self.depth() != c.stack_bytes - n
            || self.stack(0) != Some(Origin::Stack(n))
            || self.stack(1) != Some(Origin::Stack(n + 1))
        {
            return Err(Violation::Frame(
                pc,
                "unbalanced or overwritten return word",
            ));
        }
        Ok(())
    }

    // A grant is needed for a callee or a direct store to change an
    // incoming byte. The private area below entry SP belongs to this body.
    fn write(
        &mut self,
        pc: u16,
        index: usize,
        byte: Byte,
        c: &Contract<'_>,
    ) -> Result<(), Violation> {
        if index < usize::from(c.stack_bytes) {
            let n = c.stack_bytes - 1 - index as u16;
            if !c.writable.contains(&n) {
                return Err(Violation::Frame(pc, "write to protected entry byte"));
            }
        }
        self.bytes[index] = StackByte {
            value: byte,
            push: None,
        };
        Ok(())
    }

    pub(super) fn resume(&mut self, call: &Call, c: &Contract<'_>) -> Result<(), Violation> {
        if call.stack_results > self.depth() {
            return Err(Violation::Frame(call.site, "missing call output area"));
        }
        self.registers = origins(|r| Origin::Result(call.site, r));
        self.flags = Some(Origin::ResultFlags(call.site));
        self.hl = Hl::Untracked;
        for n in 0..call.stack_results {
            let i = usize::from(self.depth() - 1 - n);
            self.write(call.site, i, Some(Origin::ResultByte(call.site, n)), c)?;
        }
        Ok(())
    }

    fn push(&mut self, pc: u16, reg: StackRegister, c: &Contract<'_>) -> Result<(), Violation> {
        self.link_depth(pc)?;
        let (high, low) = pair(reg);
        for byte in [
            self.register(high),
            low.map_or(self.flags, |r| self.register(r)),
        ] {
            if self.depth() < c.stack_bytes {
                let n = c.stack_bytes - self.depth() - 1;
                if byte != Some(Origin::Stack(n)) && !c.writable.contains(&n) {
                    return Err(Violation::Frame(pc, "PUSH replaces protected entry byte"));
                }
            }
            self.bytes.push(StackByte {
                value: byte,
                push: Some(pc),
            });
        }
        Ok(())
    }

    fn pop(&mut self, pc: u16, reg: StackRegister, c: &Contract<'_>) -> Result<(), Violation> {
        let protected = c.return_offset.map_or(0, |r| c.stack_bytes - r);
        if self.depth().saturating_sub(protected) < 2 {
            return Err(Violation::Frame(pc, "POP crosses frame or return address"));
        }
        let (high, low) = pair(reg);
        let value = self.bytes.pop().unwrap().value;
        if let Some(r) = low {
            self.registers[r as usize] = value;
        } else {
            self.flags = match value {
                Some(Origin::Flags | Origin::FlagWrite(_) | Origin::ResultFlags(_)) => value,
                Some(Origin::Constant(n)) => Some(Origin::Constant(n & 0xf0)),
                _ => None,
            };
        }
        self.registers[high as usize] = self.bytes.pop().unwrap().value;
        if high == R::H {
            self.hl = Hl::Untracked;
        }
        Ok(())
    }

    pub(super) fn step(
        &mut self,
        pc: u16,
        op: I,
        facts: &InstructionSemantics,
        c: &Contract<'_>,
        writes: &mut RequiredWrites<'_, u16, Origin>,
        disjoint: &impl Fn(u16, MemoryAddress) -> bool,
    ) -> Result<(), Violation> {
        match op {
            I::Push(r) => return self.push(pc, r, c),
            I::Pop(r) => return self.pop(pc, r, c),
            _ => {}
        }
        let mut registers = self.registers;
        let mut hl = self.hl;
        let mut load = None;
        for access in &facts.location_accesses {
            let Location::Memory(address) = access.location else {
                continue;
            };
            let through_hl = address == MemoryAddress::RegisterIndirect(Register16::Hl);
            if through_hl && self.hl == Hl::Ambiguous {
                return Err(Violation::Frame(pc, "ambiguous stack address"));
            }
            if let (true, Hl::Stack(index)) = (through_hl, self.hl) {
                let index = usize::try_from(index)
                    .ok()
                    .filter(|&i| i < self.bytes.len())
                    .ok_or(Violation::Frame(pc, "access outside live frame"))?;
                if access.kind == AccessKind::Read {
                    load = self.bytes[index].value;
                } else {
                    let value = match op {
                        I::LoadIndirectFromA(_) => self.register(R::A),
                        I::Load8(_, src) => src.register().and_then(|r| self.register(r)),
                        I::Load8Immediate(_, n) => Some(Origin::Constant(n)),
                        _ => None,
                    };
                    self.write(pc, index, value, c)?;
                }
            } else if access.kind == AccessKind::Write {
                if let MemoryAddress::Direct(addr) = address
                    && writes.contains(addr)
                {
                    // A two-byte SP store has two direct access facts. Neither
                    // part is a byte store from A, even on a partial overlap.
                    let value = match op {
                        I::LoadAddressFromA(_) | I::LoadHighAddressFromA(_) => self.register(R::A),
                        _ => None,
                    }
                    .ok_or(Violation::Unresolved(pc, addr))?;
                    writes
                        .record(addr, value)
                        .map_err(|e| Violation::Write(pc, e))?;
                } else if !disjoint(pc, address) {
                    return Err(Violation::Frame(pc, "unapproved non-stack store"));
                }
            }
        }
        for access in &facts.location_accesses {
            if access.kind != AccessKind::Write {
                continue;
            }
            match access.location {
                Location::StackPointer => {
                    return Err(Violation::Frame(pc, "unsupported SP change"));
                }
                Location::Status(_) => self.flags = Some(Origin::FlagWrite(pc)),
                Location::Register(r) => {
                    if matches!(r, R::H | R::L) {
                        hl = Hl::Untracked;
                    }
                    registers[r as usize] = match op {
                        I::Load8(_, ByteOperand::IndirectHl) => load,
                        I::Load8(_, src) => src.register().and_then(|s| self.register(s)),
                        I::LoadAFromIndirect(_) if r == R::A => load,
                        I::LoadAFromAddress(_) | I::LoadAFromHighAddress(_) => {
                            Some(Origin::Load(pc))
                        }
                        _ => Sm83::constant(&op, &pc, &access.location, |l| match l {
                            Location::Register(src) => match self.register(*src)? {
                                Origin::Constant(n) => Some(u32::from(n)),
                                _ => None,
                            },
                            _ => None,
                        })
                        .map(|v| Origin::Constant(v as u8)),
                    };
                }
                _ => {}
            }
        }
        self.hl = match op {
            I::LoadHlFromSpPlus(n) => Hl::Stack(i32::from(self.depth()) - 1 - i32::from(n)),
            _ => hl_step(op).map_or(hl, |delta| self.hl.offset(i32::from(delta))),
        };
        self.registers = registers;
        Ok(())
    }
}

pub(super) fn hl_step(op: I) -> Option<i16> {
    match op {
        I::Increment16(Register16::Hl)
        | I::LoadAFromIndirect(IndirectAddress::HlIncrement)
        | I::LoadIndirectFromA(IndirectAddress::HlIncrement) => Some(1),
        I::Decrement16(Register16::Hl)
        | I::LoadAFromIndirect(IndirectAddress::HlDecrement)
        | I::LoadIndirectFromA(IndirectAddress::HlDecrement) => Some(-1),
        _ => None,
    }
}

fn pair(r: StackRegister) -> (R, Option<R>) {
    match r {
        StackRegister::Af => (R::A, None),
        StackRegister::Bc => (R::B, Some(R::C)),
        StackRegister::De => (R::D, Some(R::E)),
        StackRegister::Hl => (R::H, Some(R::L)),
    }
}
