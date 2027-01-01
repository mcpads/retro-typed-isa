//! Bind output checks to the original definitions before losing their
//! instruction types. The graph can be moved without losing this evidence.
use crate::memory::{ImagePart, OutputError, image::output::Checker};
use typed_isa_core::InlineEncode;

// The call checkers admit at most one 32-bit word per instruction. A
// future longer encoding must fail closed, never silently lose a suffix.
#[derive(Debug)]
pub(super) struct Encoding<A> {
    pc: A,
    data: [u8; 4],
    len: u8,
}

impl<A> Encoding<A> {
    pub(super) fn new<S: InlineEncode<CodeLocation = A>>(
        pc: A,
        instruction: &S::Instruction,
    ) -> Result<Self, &'static str> {
        let mut data = [0; 4];
        let len = S::encode_into(instruction, &pc, &mut data)
            .map_err(|_| "invalid instruction")?
            .get();
        let bytes = &data[..len];
        if !S::with_decoded(bytes, &pc, |op, source| {
            &op == instruction && source == bytes
        })
        .unwrap_or(false)
        {
            return Err("instruction changes on encoding");
        }
        Ok(Self {
            pc,
            data,
            len: len as u8,
        })
    }
}

// A typed call graph may admit an instruction alias. Preserve that result
// while remembering that exact installation cannot be certified.
#[derive(Debug)]
pub(super) struct Inventory<A>(pub(super) Result<Vec<Encoding<A>>, usize>);

impl<A: Copy> Inventory<A> {
    #[cfg(any(
        feature = "allegrex-core",
        feature = "psx-r3000a-core",
        feature = "sh2-core",
        feature = "sh4-core",
        feature = "vr4300",
        feature = "r5900"
    ))]
    pub(super) fn capture<'a, S: InlineEncode<CodeLocation = A>>(
        bodies: impl Iterator<Item = &'a [(A, S::Instruction)]>,
    ) -> Self
    where
        A: 'a,
        S::Instruction: 'a,
    {
        Self(
            bodies
                .flatten()
                .enumerate()
                .map(|(i, (pc, ins))| Encoding::new::<S>(*pc, ins).map_err(|_| i))
                .collect(),
        )
    }
}

impl<A: Copy + Into<u64> + TryFrom<u64>> Inventory<A> {
    pub(super) fn check(
        &self,
        checker: &mut Checker<'_, A, impl Fn(A) -> Option<usize>>,
    ) -> Result<(), OutputError<A>> {
        let code = self.0.as_ref().map_err(|&i| OutputError::Decode(i))?;
        if code.is_empty() {
            return Err(OutputError::Empty);
        }
        for (i, ins) in code.iter().enumerate() {
            for (j, &byte) in ins.data[..usize::from(ins.len)].iter().enumerate() {
                let address = at(ins.pc, j as u8).ok_or(OutputError::Decode(i))?;
                checker.byte(ImagePart::Instruction(i), address, byte)?;
            }
        }
        Ok(())
    }
}

fn at<A: Into<u64> + TryFrom<u64>>(start: A, delta: u8) -> Option<A> {
    A::try_from(start.into().checked_add(u64::from(delta))?).ok()
}

#[cfg(kani)]
mod proofs;
