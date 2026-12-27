//! All rs,rt fields for equal, unequal and likely variants. Check
//! the *set* of feasible edges and delay-slot outcomes from Lean.
use super::Rows;
use super::flags::reads;
use super::placement::placed;
use std::fmt::Debug;
use typed_isa_core::{ControlAction, ControlFlow, ControlTarget, DelaySlot, DelaySlotExecution};

struct Case {
    equal: bool,
    likely: bool,
    transfer: bool,
    fallthrough: bool,
    slot: Option<DelaySlotExecution>,
    registers: u32,
}

impl Case {
    fn read(rows: &mut Rows, opcode: u8, s: u8, t: u8) -> Self {
        let fields = rows.expected("mips", &[opcode.into(), s.into(), t.into()]);
        let [equal, likely, transfer, fallthrough, run, annul]: [u32; 6] =
            fields.try_into().unwrap();
        let slot = match (run, annul) {
            (1, 0) => Some(DelaySlotExecution::Always),
            (1, 1) => Some(DelaySlotExecution::WhenTransferOccurs),
            (0, 1) => None,
            _ => panic!("no slot decision"),
        };
        assert!(
            [equal, likely, transfer, fallthrough]
                .iter()
                .all(|&x| x <= 1)
        );
        Self {
            equal: equal != 0,
            likely: likely != 0,
            transfer: transfer != 0,
            fallthrough: fallthrough != 0,
            slot,
            // Some profiles expose a read of the constant r0 and others
            // omit it. Only nonzero registers supply data from the caller.
            registers: ((1u32 << s) | (1u32 << t)) & !1,
        }
    }

    #[track_caller]
    fn check<P: Eq + Debug, I: Eq + Debug, B: Eq + Debug>(
        &self,
        profile: &str,
        reads: u32,
        flow: ControlFlow<P, I, B>,
        dest: P,
        slot: P,
        next: P,
    ) {
        assert_eq!(reads & !1, self.registers, "{profile} equality inputs");
        let action = if self.transfer {
            ControlAction::Transfer {
                target: ControlTarget::Direct(dest),
            }
        } else {
            ControlAction::Continue
        };
        let delay_slot = self.slot.map(|execution| DelaySlot {
            point: slot,
            execution,
        });
        assert_eq!(
            flow,
            ControlFlow {
                action,
                delay_slot,
                fallthrough: self.fallthrough.then_some(next)
            },
            "{profile} equality paths"
        );
    }

    fn psx(&self, s: u8, t: u8, bytes: &[u8]) {
        use psx_r3000a::{Instruction as Op, Location, PsxR3000A, Register};
        let rs = Register::new(s).unwrap();
        let rt = Register::new(t).unwrap();
        let op = if self.equal {
            Op::Beq { rs, rt, target: 12 }
        } else {
            Op::Bne { rs, rt, target: 12 }
        };
        let facts = placed::<PsxR3000A>(&0, bytes, op);
        let mask = reads(&facts.location_accesses, |loc| match loc {
            Location::Gpr(r) => 1 << r.index(),
            other => panic!("unexpected PS1 input {other:?}"),
        });
        self.check("PS1", mask, facts.control_flow, 12, 4, 8);
    }

    fn psp(&self, s: u8, t: u8, bytes: &[u8]) {
        use allegrex::{
            Allegrex, AnalysisPoint as At, EqualityCondition as Eq, GeneralRegister as R,
            Instruction, Location, VfpuPrefixState as Prefix,
        };
        let op = Instruction::EqualityBranch {
            condition: if self.equal { Eq::Equal } else { Eq::NotEqual },
            likely: self.likely,
            left: R::new(s).unwrap(),
            right: R::new(t).unwrap(),
            target: 12,
        };
        let before = |pc| At::new(pc, Prefix::inactive());
        let after = |pc| At::new(pc, Prefix::unknown());
        let facts = placed::<Allegrex>(&before(0), bytes, op);
        let mask = reads(&facts.location_accesses, |loc| match loc {
            Location::GeneralRegister(r) => 1 << r.index(),
            other => panic!("unexpected PSP input {other:?}"),
        });
        // An annulled slot cannot consume or replace VFPU prefixes.
        self.check(
            "Allegrex",
            mask,
            facts.control_flow,
            after(12),
            before(4),
            if self.likely { before(8) } else { after(8) },
        );
    }

    fn vr(&self, s: u8, t: u8, bytes: &[u8]) {
        use vr4300::{
            AnalysisPoint as At, EqualityCondition as Eq, GeneralRegister as R, Instruction,
            Location, Vr4300Fr0, Vr4300Fr1,
        };
        let op = Instruction::EqualityBranch {
            condition: if self.equal { Eq::Equal } else { Eq::NotEqual },
            likely: self.likely,
            left: R::new(s).unwrap(),
            right: R::new(t).unwrap(),
            target: 12,
        };
        for facts in [
            placed::<Vr4300Fr0>(&At::new(0), bytes, op),
            placed::<Vr4300Fr1>(&At::new(0), bytes, op),
        ] {
            let mask = reads(&facts.location_accesses, |loc| match loc {
                Location::GeneralRegister(r) => 1 << r.index(),
                other => panic!("unexpected VR4300 input {other:?}"),
            });
            self.check(
                "VR4300",
                mask,
                facts.control_flow,
                At::new(12),
                At::new(4),
                At::new(8),
            );
        }
    }

    fn ee(&self, s: u8, t: u8, bytes: &[u8]) {
        use r5900::{
            AnalysisPoint as At, GeneralRegister as R, Instruction, InstructionForm::*, Location,
            Operands, R5900,
        };
        let form = match (self.equal, self.likely) {
            (true, false) => Beq,
            (false, false) => Bne,
            (true, true) => Beql,
            (false, true) => Bnel,
        };
        let op = Instruction::new(
            form,
            Operands::BranchTwo {
                left: R::new(s).unwrap(),
                right: R::new(t).unwrap(),
                target: 12,
            },
        )
        .unwrap();
        let facts = placed::<R5900>(&At::new(0), bytes, op);
        let mask = reads(&facts.location_accesses, |loc| match loc {
            Location::General(x) if x.byte_offset == 0 && x.byte_len == 8 => {
                1 << x.register.index()
            }
            other => panic!("unexpected EE input {other:?}"),
        });
        self.check(
            "R5900",
            mask,
            facts.control_flow,
            At::new(12),
            At::new(4),
            At::new(8),
        );
    }
}

pub(super) fn compare(rows: &mut Rows) {
    for opcode in [4, 5, 20, 21] {
        for s in 0..32 {
            for t in 0..32 {
                let case = Case::read(rows, opcode, s, t);
                let raw =
                    (u32::from(opcode) << 26) | (u32::from(s) << 21) | (u32::from(t) << 16) | 2;
                if opcode < 16 {
                    case.psx(s, t, &raw.to_le_bytes());
                }
                case.psp(s, t, &raw.to_le_bytes());
                case.ee(s, t, &raw.to_le_bytes());
                case.vr(s, t, &raw.to_be_bytes());
            }
        }
    }
}
