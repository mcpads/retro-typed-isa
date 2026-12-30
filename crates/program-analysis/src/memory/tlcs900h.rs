//! Toshiba TLCS-900/H CPU manual, pp. 4, 16–21, 57–58, 100,
//! 110, 119–129, 148, 151 and 159. Resolve every typed effect using
//! pre-instruction values, including conditional stack transfers.
use super::{Error, MemoryProfile, Operand, Parts, collect};
use crate::{
    ByteSpan, RegisterAnalysis,
    profiles::tlcs900h::{LAST_BYTE, address, stack, valid_step},
};
use ::tlcs900h::{
    AnalysisPoint, EffectiveAddress as Ea, Instruction, Location as L, MemoryLocation,
    SourceMemoryInstruction as S, SourceMemoryOperation, Tlcs900H,
};

impl MemoryProfile for Tlcs900H {
    fn operands_with<'a>(
        analysis: &'a RegisterAnalysis<Self>,
        index: usize,
        read: impl Fn(&L) -> Option<u32> + Copy,
    ) -> Option<Vec<Operand<'a, L>>> {
        let item = analysis.graph().facts().instructions().get(index)?;
        // The static facts for a block repeat describe one element.
        // A single successful access cannot discharge the full stream.
        let repeated = matches!(
            analysis.retained_instruction(index)?,
            Instruction::SourceMemory(SourceMemoryOperation {
                instruction: S::LoadIncrementRepeat
                    | S::LoadDecrementRepeat
                    | S::CompareIncrementRepeat
                    | S::CompareDecrementRepeat,
                ..
            })
        );
        Some(collect(&item.semantics.location_accesses, |access| {
            let L::Memory(location) = access.location else {
                return None;
            };
            Some(if repeated {
                Err(Error::Unsupported)
            } else {
                resolve(location, item.point, read)
            })
        }))
    }
}

fn resolve(
    m: MemoryLocation,
    at: AnalysisPoint,
    read: impl Fn(&L) -> Option<u32>,
) -> Result<Parts, Error> {
    let start = match m.address {
        Ea::Operand(a) if !valid_step(a, m.byte_len) => return Err(Error::Unsupported),
        Ea::Operand(a) => address(a, at, read),
        Ea::Stack => stack(read),
        Ea::StackPush => stack(read).map(|sp| sp.wrapping_sub(m.byte_len.into())),
        // A product vector base, implicit/explicit XSP ordering or a
        // legacy string destination cannot be inferred from this operand.
        Ea::SoftwareInterruptVector(_) | Ea::StackWithUpdate(_) | Ea::StringDestination => {
            return Err(Error::Unsupported);
        }
    }
    .ok_or(Error::Unresolved)?;
    parts(start, m.byte_len)
}

fn parts(start: u32, width: u8) -> Result<Parts, Error> {
    let first = start & LAST_BYTE;
    let len = u32::from(width);
    let head = len.min(LAST_BYTE + 1 - first);
    Ok((
        ByteSpan::new(first, head).ok_or(Error::Unsupported)?,
        ByteSpan::new(0, len - head),
    ))
}

#[cfg(kani)]
mod proofs;
