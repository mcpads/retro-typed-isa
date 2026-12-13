use super::*;
use psx_r3000a as p;
use sh2 as h;

/// SH-2 state, including the delayed transfer latch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sh2Registers {
    /// R0 through R15. R15 must match the sample's SP.
    pub gpr: [u32; 16],
    /// Procedure register.
    pub pr: u32,
    /// Status register.
    pub sr: u32,
    /// Global base.
    pub gbr: u32,
    /// Vector base.
    pub vbr: u32,
    /// Multiply-accumulate high and low words.
    pub mac: [u32; 2],
    /// Latched destination during a delay slot only.
    pub delay_target: Option<u32>,
}

impl TraceProfile for h::Sh2 {
    type Word = u32;
    type Registers = Sh2Registers;
    fn valid_boundary(_: &Sample<Self>, s: &Sample<Self>, target: Option<&u32>) -> bool {
        s.registers.gpr[15] == s.sp && s.registers.delay_target.as_ref() == target
    }
    fn data_matches(
        ins: &h::Instruction,
        _: &Sh2Registers,
        after: &Sh2Registers,
        bytes: &[u8],
    ) -> bool {
        use h::Instruction::*;
        match (ins, bytes) {
            (MovLPcRel { rn, .. }, [_, _, _, _]) => {
                after.gpr[usize::from(rn.index())].to_be_bytes() == bytes
            }
            (MovWPcRel { rn, .. }, [hi, lo]) => {
                after.gpr[usize::from(rn.index())]
                    == i32::from(i16::from_be_bytes([*hi, *lo])) as u32
            }
            _ => false,
        }
    }
    fn values(_: &u32, r: &Sh2Registers) -> Option<Vec<(h::Location, u32)>> {
        use h::Location::*;
        let gprs = (0..16)
            .map(|n| Register(h::Register::new(n).unwrap()))
            .zip(r.gpr);
        Some(
            gprs.chain([
                (Pr, r.pr),
                (Sr, r.sr),
                (Gbr, r.gbr),
                (Vbr, r.vbr),
                (Mach, r.mac[0]),
                (Macl, r.mac[1]),
            ])
            .collect(),
        )
    }
}

/// PSX integer state. The admitted hooks never issue a delayed load.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PsxRegisters {
    /// GPR 0 through 31. GPR 29 must match the sample's SP.
    pub gpr: [u32; 32],
    /// Multiply/divide high and low words.
    pub hi_lo: [u32; 2],
    /// Latched destination during a delay slot only.
    pub delay_target: Option<u32>,
    /// Any pending load into a nonzero GPR.
    pub pending_load: Option<p::Register>,
}

impl TraceProfile for p::PsxR3000A {
    type Word = u32;
    type Registers = PsxRegisters;
    fn valid_boundary(_: &Sample<Self>, s: &Sample<Self>, target: Option<&u32>) -> bool {
        s.registers.gpr[0] == 0
            && s.registers.gpr[29] == s.sp
            && s.registers.pending_load.is_none()
            && s.registers.delay_target.as_ref() == target
    }
    fn values(_: &u32, r: &PsxRegisters) -> Option<Vec<(p::Location, u32)>> {
        use p::Location::*;
        let gprs = (0..32)
            .map(|n| Gpr(p::Register::new(n).unwrap()))
            .zip(r.gpr);
        Some(gprs.chain([(Hi, r.hi_lo[0]), (Lo, r.hi_lo[1])]).collect())
    }
}
