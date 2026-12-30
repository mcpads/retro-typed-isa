//! Compare the two big-endian VR4300 profiles and little-endian EE.
//! Assemble raw fields independently of the Rust instruction catalogs.
use super::{
    Rows,
    operand_policy::{Width, decode, memory, registers},
};
use program_analysis::{
    AnalysisError, RegisterAnalysis,
    memory::{ImageAddress, MemoryProfile},
};
use std::hash::Hash;
use typed_isa_core::{AccessKind, AccessOccurrence, LocatedPoint};

const VR_PC: u64 = 0xffff_ffff_8000_1000;
const EE_PC: u32 = 0x0010_0000;

fn word(op: u32, rs: u32, rt: u32, immediate: u32) -> u32 {
    (op << 26) | (rs << 21) | (rt << 16) | immediate
}

struct Profile<S: MemoryProfile> {
    id: u32,
    entry: S::AnalysisPoint,
    instruction: fn(u32, u32) -> (S::CodeLocation, S::Instruction),
    register: fn(u32, u8, u8) -> S::Location,
    width: fn(&S::Location) -> Option<Width>,
}

impl<S: MemoryProfile> Profile<S>
where
    S::CodeLocation: Hash,
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
{
    fn base(&self, reg: u32) -> S::Location {
        (self.register)(reg, 0, if self.id == 2 { 4 } else { 8 })
    }

    fn operands(&self, rows: &mut Rows) {
        let mut check = |[op, rs, rt, imm, bound, value]: [u32; 6]| {
            let key = [self.id, op, rs, rt, imm, bound, value];
            let expected = rows.expected("mipsOperand", &key);
            let code = [(self.instruction)(0, word(op, rs, rt, imm))];
            let locations = [self.base(0), self.base(1)];
            let inputs = [(self.base(rs), value)];
            let a = RegisterAnalysis::<S>::analyze_with_inputs(
                &code,
                self.entry.clone(),
                &locations,
                &inputs[..bound as usize],
            )
            .unwrap();
            assert_eq!(a.before(0, &locations[0]).unwrap().constant, Some(0));
            assert_eq!(a.after(0, &locations[0]).unwrap().constant, Some(0));
            memory(&a, 0, &key, &expected, self.width);
        };
        // Primary opcode fields. Include LL/SC pairs on VR4300, and
        // both the aligned-down and alignment-requiring quadwords on EE.
        let extra: &[u32] = if self.id == 2 {
            &[0x1e, 0x1f, 0x36, 0x3e]
        } else {
            &[0x30, 0x34, 0x35, 0x38, 0x3c, 0x3d]
        };
        for op in [
            0x20, 0x21, 0x23, 0x24, 0x25, 0x27, 0x28, 0x29, 0x2b, 0x31, 0x37, 0x39, 0x3f,
        ]
        .into_iter()
        .chain(extra.iter().copied())
        {
            check([op, 1, 2, 0, 1, 0x1000]);
        }
        for op in [0x22, 0x26, 0x2a, 0x2e, 0x1a, 0x1b, 0x2c, 0x2d] {
            let width = if matches!(op, 0x22 | 0x26 | 0x2a | 0x2e) {
                4
            } else {
                8
            };
            for imm in [0, 1, width - 1] {
                check([op, 1, 2, imm, 1, 0x1000]);
            }
        }
        // Missing base, architectural zero, misalignment, signed-window
        // edges, modulo arithmetic, and an unsupported cache operation.
        for fields in [
            [0x23, 1, 2, 0, 0, 0],
            [0x2b, 1, 2, 0, 0, 0],
            [0x20, 0, 2, 0xffff, 0, 0],
            [0x28, 0, 2, 0, 0, 0],
            [0x23, 1, 0, 0xfffc, 1, 4],
            [0x21, 1, 2, 1, 1, 0x1000],
            [0x3f, 1, 2, 4, 1, 0x1000],
            [0x23, 1, 2, 1, 1, 0xffff_ffff],
            [0x20, 1, 2, 1, 1, 0x7fff_ffff],
            [0x28, 1, 2, 0xffff, 1, 0x8000_0000],
            [0x23, 1, 2, 0, 1, 0x7fff_ffff],
            [0x2b, 1, 2, 0, 1, 0xffff_ffff],
            [0x20, 1, 2, 0x8000, 1, 0x7fff],
            [0x2f, 1, 0, 0, 1, 0x1000],
        ] {
            check(fields);
        }
        if self.id == 2 {
            check([0x1e, 1, 2, 2, 1, 0x100f]);
            check([0x1f, 1, 2, 0xffff, 1, 0]);
            check([0x36, 1, 2, 1, 1, 0x1000]);
            check([0x3e, 1, 2, 1, 1, 0x1000]);
            check([0x33, 1, 2, 0, 1, 0x1000]);
        } else {
            check([0x38, 1, 2, 0, 0, 0]);
            check([0x3c, 1, 2, 0, 1, 0]);
        }
    }

    fn addresses(&self, rows: &mut Rows) {
        let mut regs = vec![self.base(1)];
        if self.id == 2 {
            // EE ADDIU requires evidence of the source's sign extension.
            // LUI establishes both words of the low 64-bit register view.
            regs.push((self.register)(1, 4, 4));
        }
        for (hi, lo, op, disp) in [
            (0x8000, 0xffff, 0x0d, 1),
            (0xffff, 0x8000, 0x0d, 0x7fff),
            (0, 0xffff, 0x09, 1),
            (0x8000, 0xffff, 0x09, 1),
            (0, 0x8000, 0x19, 0x8000),
            (0x8000, 0xffff, 0x19, 1),
        ] {
            let key = [self.id, hi, lo, op, disp];
            let expected = rows.expected("mipsAddress", &key);
            let code = [
                (self.instruction)(0, word(0x0f, 0, 1, hi)),   // LUI
                (self.instruction)(4, word(op, 1, 1, lo)),     // ORI, ADDIU or DADDIU
                (self.instruction)(8, word(0x20, 1, 2, disp)), // LB
            ];
            let a = RegisterAnalysis::<S>::analyze(&code, self.entry.clone(), &regs).unwrap();
            assert_eq!(registers(&a, 1, &regs[..1]), expected[..2], "{key:x?}");
            assert_eq!(a.values_after(1, &regs[0]), a.values_before(2, &regs[0]));
            memory(&a, 2, &key, &expected[2..], self.width);
        }
    }

    fn register_views(&self, rows: &mut Rows) {
        let views: &[(u8, u8)] = if self.id == 2 {
            &[(0, 4), (4, 4), (8, 4), (0, 8), (0, 16)]
        } else {
            &[(0, 8)]
        };
        let nop = [(self.instruction)(0, 0)];
        for reg in [0, 1] {
            for &(offset, len) in views {
                let key = [self.id, reg, offset.into(), len.into()];
                let location = (self.register)(reg, offset, len);
                let tracked = std::slice::from_ref(&location);
                let analyze = |inputs: &[(S::Location, u32)]| {
                    RegisterAnalysis::<S>::analyze_with_inputs(
                        &nop,
                        self.entry.clone(),
                        tracked,
                        inputs,
                    )
                };
                let valid = match analyze(&[]) {
                    Ok(a) => {
                        assert_eq!(
                            a.before(0, &location).unwrap().constant,
                            (reg == 0).then_some(0)
                        );
                        true
                    }
                    Err(AnalysisError::Register(0)) => false,
                    Err(e) => panic!("unexpected register failure {key:?}: {e:?}"),
                };
                let seeded = match analyze(&[(location.clone(), 1)]) {
                    Ok(a) => {
                        assert_eq!(a.before(0, &location).unwrap().constant, Some(1));
                        true
                    }
                    Err(AnalysisError::Register(0)) if !valid => false,
                    Err(AnalysisError::Input(0)) if valid => false,
                    Err(e) => panic!("unexpected input failure {key:?}: {e:?}"),
                };
                if valid && reg == 0 {
                    assert!(matches!(
                        analyze(&[(location.clone(), 0)]),
                        Err(AnalysisError::Input(0))
                    ));
                }
                rows.check("mipsRegister", &key, [valid.into(), seeded.into()]);
            }
        }
    }
}

// A clobber can be recorded as a single write or as adjacent pieces.
// Check every byte including the part left undefined by the instruction.
fn floating<S>(bits: u32, writes_only: bool) -> [u32; 4]
where
    S: MemoryProfile<
            CodeLocation = u64,
            AnalysisPoint = vr4300::AnalysisPoint,
            Location = vr4300::Location,
            DecodeError = vr4300::DecodeError,
        >,
{
    if let Err(error) = S::decode_one(&bits.to_be_bytes(), &VR_PC) {
        assert_eq!(error, vr4300::DecodeError::ReservedWord { word: bits });
        return [0; 4];
    }
    let code = [decode::<S>(VR_PC, &bits.to_be_bytes())];
    let a = RegisterAnalysis::<S>::analyze(&code, vr4300::AnalysisPoint::new(VR_PC), &[]).unwrap();
    let accesses = &a.graph().facts().instructions()[0]
        .semantics
        .location_accesses;
    let mut bytes = Vec::new();
    let mut direction = None;
    for access in accesses {
        if writes_only && access.kind != AccessKind::Write {
            continue;
        }
        if let vr4300::Location::Floating(f) = access.location {
            assert_eq!(access.occurrence, AccessOccurrence::Always);
            assert_eq!(*direction.get_or_insert(access.kind), access.kind);
            bytes.extend(f.byte_offset..f.byte_offset + u16::from(f.byte_len));
        }
    }
    bytes.sort_unstable();
    assert!(bytes.windows(2).all(|w| w[1] == w[0] + 1));
    let write = direction.expect("floating transfer") == AccessKind::Write;
    [1, bytes[0].into(), bytes.len() as u32, write.into()]
}

fn vr<S>(rows: &mut Rows, id: u32)
where
    S: MemoryProfile<
            CodeLocation = u64,
            AnalysisPoint = vr4300::AnalysisPoint,
            Location = vr4300::Location,
            DecodeError = vr4300::DecodeError,
        >,
{
    use vr4300::{GeneralRegister, ImplicitState, Location, MemoryWidth};
    let profile = Profile::<S> {
        id,
        entry: vr4300::AnalysisPoint::new(VR_PC),
        instruction: |offset, bits| decode::<S>(VR_PC + u64::from(offset), &bits.to_be_bytes()),
        register: |reg, offset, len| {
            assert_eq!((offset, len), (0, 8));
            Location::GeneralRegister(GeneralRegister::new(reg as u8).unwrap())
        },
        width: |loc| match loc {
            Location::Memory(m) => Some(match m.width {
                MemoryWidth::Known(n) => Width::Fixed(n),
                MemoryWidth::Merge(n) => Width::Bounded(n),
            }),
            Location::Implicit(ImplicitState::Cache(_)) => Some(Width::Unsupported),
            _ => None,
        },
    };
    profile.operands(rows);
    profile.addresses(rows);

    // LWC1, LDC1, SWC1, SDC1. Check physical storage independently
    // of the memory width, including the FR=0 odd-register boundary.
    for op in [0x31, 0x35, 0x39, 0x3d] {
        for rt in [2, 3] {
            let key = [id, op, rt];
            let bits = word(op, 1, rt, 0);
            rows.check("mipsFloating", &key, floating::<S>(bits, false));
        }
    }
    profile.register_views(rows);
}

fn ee() -> Profile<r5900::R5900> {
    use r5900::{
        GeneralRegister, GeneralStorage, ImplicitState, Location, MemoryWidth, R5900, VectorState,
    };
    Profile::<R5900> {
        id: 2,
        entry: r5900::AnalysisPoint::new(EE_PC),
        instruction: |offset, bits| decode::<R5900>(EE_PC + offset, &bits.to_le_bytes()),
        register: |reg, byte_offset, byte_len| {
            Location::General(GeneralStorage {
                register: GeneralRegister::new(reg as u8).unwrap(),
                byte_offset,
                byte_len,
            })
        },
        width: |loc| match loc {
            Location::Memory(m) => Some(match m.width {
                MemoryWidth::Known(n) => Width::Fixed(n),
                MemoryWidth::Merge(n) => Width::Bounded(n),
            }),
            Location::Implicit(ImplicitState::Cache(_))
            | Location::VectorMemory(_)
            | Location::VectorState(VectorState::MicroExecution) => Some(Width::Unsupported),
            _ => None,
        },
    }
}

fn addiu(rows: &mut Rows, profile: &Profile<r5900::R5900>) {
    let code = [(profile.instruction)(0, word(9, 1, 2, 1))]; // ADDIU r2,r1,1
    let locations = [
        profile.base(1),
        (profile.register)(1, 4, 4),
        profile.base(2),
    ];
    for (low, known, high) in [
        (0x7fff_ffff, 0, 0),
        (0x7fff_ffff, 1, 0),
        (0x7fff_ffff, 1, 0xffff_ffff),
        (0x8000_0000, 1, 0),
        (0x8000_0000, 1, 0xffff_ffff),
        (0xffff_ffff, 1, 0xffff_ffff),
    ] {
        let inputs = [(locations[0], low), (locations[1], high)];
        let a = RegisterAnalysis::<r5900::R5900>::analyze_with_inputs(
            &code,
            profile.entry,
            &locations,
            &inputs[..=known as usize],
        )
        .unwrap();
        rows.check(
            "mipsAddiu",
            &[low, known, high],
            registers(&a, 0, &locations[2..]),
        );
    }
}

pub(super) fn compare(rows: &mut Rows) {
    vr::<vr4300::Vr4300Fr0>(rows, 0);
    vr::<vr4300::Vr4300Fr1>(rows, 1);
    let ee = ee();
    ee.operands(rows);
    ee.addresses(rows);
    ee.register_views(rows);

    // Only sign-extended 32-bit PCs have an image coordinate. The
    // entire byte range must remain contiguous in that window.
    for (hi, lo, width) in [
        (0, 0, 4),
        (0, 0x7fff_fffc, 4),
        (0, 0x7fff_ffff, 2),
        (0, 0x8000_0000, 4),
        (0xffff_ffff, 0x8000_0000, 4),
        (0xffff_ffff, 0x7fff_ffff, 1),
        (0xffff_ffff, 0xffff_fffc, 4),
        (0xffff_ffff, 0xffff_ffff, 2),
        (1, 0, 1),
    ] {
        let pc = u64::from(hi) << 32 | u64::from(lo);
        let result = match pc.instruction_bytes(width) {
            Some(bytes) => [1, bytes.first(), bytes.last()],
            None => [0, 0, 0],
        };
        rows.check("mipsImage", &[hi, lo, width], result);
    }

    addiu(rows, &ee);
    for id in [0, 1] {
        // MTC1 and ADD.S to f2/f3, followed by CVT.S.D and CVT.W.D to f2.
        for bits in [
            0x4481_1000,
            0x4481_1800,
            0x4606_2080,
            0x4606_20c0,
            0x4620_20a0,
            0x4620_20a4,
        ] {
            let [valid, offset, len, write] = if id == 0 {
                floating::<vr4300::Vr4300Fr0>(bits, true)
            } else {
                floating::<vr4300::Vr4300Fr1>(bits, true)
            };
            assert_eq!(valid, write);
            rows.check("mipsFprWrite", &[id, bits], [valid, offset, len]);
        }
    }

    // VU-local VLQI and VSQI with all lanes or no lanes, then VCALLMS.
    // Local transfers and microprogram effects cannot use main-memory grants.
    for bits in [
        0x4be2_037c,
        0x4be0_137d,
        0x4a02_037c,
        0x4a00_137d,
        0x4a00_0038,
    ] {
        let expected = rows.expected("mipsExternal", &[bits]);
        let code = [(ee.instruction)(0, bits)];
        let a = RegisterAnalysis::<r5900::R5900>::analyze(&code, ee.entry, &[]).unwrap();
        memory(&a, 0, &[bits], &expected, ee.width);
    }
}
