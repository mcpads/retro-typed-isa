//! CPU900H-42–46, -57–58, -119–129, -148. XSP is the last
//! long register. It does not follow the current register file pointer.
use super::*;

impl MemoryLocation {
    /// First byte relative to the incoming XSP, if the stack address
    /// can be isolated from all other register values and updates.
    pub fn stack_offset(self) -> Option<i32> {
        use EffectiveAddress::{Operand, Stack, StackPush};
        use OperandAddress::*;
        match self.address {
            Stack => Some(0),
            StackPush => Some(-i32::from(self.byte_len)),
            Operand(CurrentIndirect(r)) if r.index() == 7 => Some(0),
            Operand(CurrentDisplacement { base, displacement }) if base.index() == 7 => {
                Some(displacement.into())
            }
            Operand(Register(r) | PostIncrement { register: r, .. }) if r.code() == 0xfc => Some(0),
            Operand(RegisterDisplacement { base, displacement }) if base.code() == 0xfc => {
                Some(displacement.into())
            }
            Operand(PreDecrement { register, step }) if register.code() == 0xfc => {
                Some(-i32::from(step.bytes()))
            }
            _ => None,
        }
    }
}

// The addressing table and implicit transfer specify two adjustments
// to XSP. Keep both facts without assigning either a guessed offset.
pub(super) fn simultaneous(instruction: &Instruction, accesses: &mut [LocationAccess<Location>]) {
    use DestinationMemoryInstruction::{Call, PopByte, PopWord};
    use EffectiveAddress::{Operand, Stack, StackPush, StackWithUpdate};
    use OperandAddress::{PostIncrement, PreDecrement};
    let ea = match *instruction {
        Instruction::SourceMemory(SourceMemoryOperation {
            source,
            instruction: SourceMemoryInstruction::Push,
            ..
        }) => source,
        Instruction::DestinationMemory(DestinationMemoryOperation {
            destination,
            instruction: PopByte | PopWord | Call(_),
            ..
        }) => destination,
        _ => return,
    };
    if !matches!(ea,PreDecrement{register,..}|PostIncrement{register,..} if register.code()==0xfc) {
        return;
    }
    for a in accesses {
        if let Location::Memory(m) = &mut a.location {
            m.address = match m.address {
                Operand(op) => StackWithUpdate(Some(op)),
                Stack | StackPush => StackWithUpdate(None),
                other => other,
            };
        }
    }
}
