//! SH-2 and SH-4 MOV.B/W/L, MAC.W/L and the two SH-4 conversions.
//! Keep both MAC operands in the symbolic storage set and check resolved spans.
use super::{Rows, fact};
use program_analysis::{RegisterAnalysis, memory::Operand};
use sh4::{
    FloatBank, GeneralRegisterBank, GeneralRegisterLocation as G, Sh4Pr0Sz0, Sh4Pr0Sz1, Sh4Pr1Sz0,
    Sh4Pr1Sz1, Sh4Profile,
};
use typed_isa_core::{AccessKind, AccessOccurrence, StaticSemantics, TypedIsa};

fn mode(state: usize) -> sh4::FpscrState {
    [
        Sh4Pr0Sz0::FPSCR,
        Sh4Pr0Sz1::FPSCR,
        Sh4Pr1Sz0::FPSCR,
        Sh4Pr1Sz1::FPSCR,
    ][state]
}

fn conversion_map(state: usize) -> Vec<u32> {
    use sh4::Instruction::{Fcnvds, Fcnvsd};
    let mut hits = Vec::new();
    for word in 0..=u16::MAX {
        let (direction, reg) = match sh4::decode_word(word, mode(state)) {
            Ok(Fcnvsd { drn }) => (1, drn),
            Ok(Fcnvds { drm }) => (0, drm),
            _ => continue,
        };
        hits.extend([u32::from(word), direction, u32::from(reg.index())]);
    }
    hits
}

fn conversion(state: usize, bank: usize, word: u16) -> Vec<u32> {
    use sh4::{FloatLaneBank as B, FpscrField as F, Instruction as I, Location as L};
    let fpscr = mode(state);
    let Ok(op) = sh4::decode_word(word, fpscr) else {
        return vec![0];
    };
    let (dir, dr) = match op {
        I::Fcnvsd { drn } => (1, drn),
        I::Fcnvds { drm } => (0, drm),
        _ => panic!("wrong opcode {op:?}"),
    };
    let b = [FloatBank::Primary, FloatBank::Alternate, FloatBank::Unknown][bank];
    let at = sh4::AnalysisPoint::new(0x1000, GeneralRegisterBank::Primary, b, Some(fpscr));
    assert_eq!(
        Sh4Pr1Sz0::encode_one(&op, &0x1000).unwrap().as_slice(),
        word.to_le_bytes()
    );
    let sem = Sh4Pr1Sz0::semantics(&op, &at).unwrap();
    assert!(sem.static_references.is_empty());
    let mut data = Vec::new();
    for a in &sem.location_accesses {
        let (role, n) = match a.location {
            L::FloatLane { bank, index } => (
                u32::from(index)
                    + match bank {
                        B::Primary => 0,
                        B::Extended => 16,
                        B::CurrentUnknown => 32,
                        _ => panic!("{bank:?}"),
                    },
                4,
            ),
            L::Fpul => (48, 4),
            L::FpscrField(F::Cause) => (49, 0),
            L::FpscrField(F::Flag) => (50, 0),
            L::FpscrField(F::DenormalMode) => (51, 0),
            L::FpscrField(F::RoundingMode) => (52, 0),
            _ => panic!("{a:?}"),
        };
        data.push(fact(a, role, n));
    }
    data.sort_unstable();
    let mut out = vec![1, dir, dr.index().into()];
    out.extend(data);
    out
}

fn result<L>(
    m: Option<u32>,
    n: Option<u32>,
    operands: Vec<Operand<'_, L>>,
    mut facts: Vec<u32>,
) -> Vec<u32> {
    assert!(m != Some(0) && n != Some(0));
    let mut out = vec![m.unwrap_or(0), n.unwrap_or(0), operands.len() as u32];
    let mut spans = Vec::new();
    for op in operands {
        assert_eq!(op.source.occurrence, AccessOccurrence::Always);
        let span = op.bytes.unwrap();
        spans.push([
            span.first(),
            span.last(),
            (op.source.kind == AccessKind::Write).into(),
        ]);
    }
    spans.sort_unstable();
    facts.sort_unstable();
    out.extend(spans.into_iter().flatten());
    out.extend(facts);
    out
}

fn sh2(word: u16, m: u8, n: u8) -> Vec<u32> {
    use sh2::{Addressing::*, Location as L, Sh2, SrField};
    let regs = (0..16)
        .map(|n| L::Register(sh2::Register::new(n).unwrap()))
        .collect::<Vec<_>>();
    let values = regs
        .iter()
        .enumerate()
        .map(|(i, &r)| (r, 0x1000 + 64 * i as u32))
        .collect::<Vec<_>>();
    let (decoded, sem) = Sh2::decode_with_semantics(&word.to_be_bytes(), &0).unwrap();
    let mut facts = Vec::new();
    for a in &sem.location_accesses {
        let (role, len) = match a.location {
            L::Register(r) => (u32::from(r.index()), 4),
            L::Mach => (96, 4),
            L::Macl => (97, 4),
            L::SrField(SrField::S) => (98, 0),
            L::Memory(mem) => (
                match mem.addressing {
                    PreDecrement(r) => 64 + u32::from(r.index()),
                    PostIncrement(r) => 32 + u32::from(r.index()),
                    Displacement {
                        base: r,
                        displacement,
                    } if displacement == u16::from(mem.byte_len) => 128 + u32::from(r.index()),
                    _ => panic!("{mem:?}"),
                },
                mem.byte_len,
            ),
            _ => panic!("{a:?}"),
        };
        facts.push(fact(a, role, len));
    }
    let analysis = RegisterAnalysis::<Sh2>::analyze_with_inputs(
        &[(0, *decoded.instruction())],
        0,
        &regs,
        &values,
    )
    .unwrap();
    let after = |r: u8| analysis.after(0, &regs[r as usize]).unwrap().constant;
    for r in 0..16 {
        if r != m && r != n {
            assert_eq!(after(r), Some(values[r as usize].1));
        }
    }
    result(
        after(m),
        after(n),
        analysis.memory_operands(0).unwrap(),
        facts,
    )
}

fn physical(r: G) -> u32 {
    match r {
        G::Primary(r) => r.index().into(),
        G::Banked(r) => 16 + u32::from(r.index()),
        _ => panic!("{r:?}"),
    }
}

fn sh4(word: u16, bank: u32, m: u8, n: u8) -> Vec<u32> {
    use sh4::{Addressing::*, Location as L, SrField};
    let regs = (0..16)
        .map(|i| G::Primary(sh4::Register::new(i).unwrap()))
        .chain((0..8).map(|i| G::Banked(sh4::BankedRegister::new(i).unwrap())))
        .map(L::General)
        .collect::<Vec<_>>();
    let values = regs
        .iter()
        .enumerate()
        .map(|(i, &r)| (r, 0x1000 + 64 * i as u32))
        .collect::<Vec<_>>();
    let current = if bank == 1 {
        GeneralRegisterBank::Primary
    } else {
        GeneralRegisterBank::Banked
    };
    let at = sh4::AnalysisPoint::for_profile::<Sh4Pr0Sz0>(0, current, FloatBank::Primary);
    let (decoded, sem) = Sh4Pr0Sz0::decode_with_semantics(&word.to_le_bytes(), &at).unwrap();
    let mut facts = Vec::new();
    for a in &sem.location_accesses {
        let (role, len) = match a.location {
            L::General(r) => (physical(r), 4),
            L::Mach => (96, 4),
            L::Macl => (97, 4),
            L::SrField(SrField::S) => (98, 0),
            L::Memory(mem) => (
                match mem.addressing {
                    PreDecrement(r) => 64 + physical(r),
                    PostIncrement(r) => 32 + physical(r),
                    Displacement {
                        base: r,
                        displacement,
                    } if displacement == u16::from(mem.byte_len) => 128 + physical(r),
                    _ => panic!("{mem:?}"),
                },
                mem.byte_len,
            ),
            _ => panic!("{a:?}"),
        };
        facts.push(fact(a, role, len));
    }
    let analysis = RegisterAnalysis::<Sh4Pr0Sz0>::analyze_with_inputs(
        &[(0, *decoded.instruction())],
        at,
        &regs,
        &values,
    )
    .unwrap();
    let index = |r: u8| {
        if bank == 2 && r < 8 {
            usize::from(r) + 16
        } else {
            usize::from(r)
        }
    };
    let after = |i| analysis.after(0, &regs[i]).unwrap().constant;
    for (r, (_, value)) in values.iter().enumerate() {
        if r != index(m) && r != index(n) {
            assert_eq!(after(r), Some(*value));
        }
    }
    result(
        after(index(m)),
        after(index(n)),
        analysis.memory_operands(0).unwrap(),
        facts,
    )
}

pub(super) fn compare(rows: &mut Rows) {
    for state in 0..4 {
        rows.check("fpul-map", &[state as u32], conversion_map(state));
        for bank in 0..3 {
            for n in 0..16 {
                for low in [0xad, 0xbd] {
                    let word = u16::from_le_bytes([low, 0xf0 + n]);
                    rows.check(
                        "fpul",
                        &[state as u32, bank as u32, word.into()],
                        conversion(state, bank, word),
                    );
                }
            }
        }
    }
    for bank in 0..3 {
        for m in 0u8..16 {
            for n in 0u8..16 {
                for (i, base) in [
                    0x2004, 0x2005, 0x2006, 0x6004, 0x6005, 0x6006, 0x400f, 0x000f,
                ]
                .into_iter()
                .enumerate()
                {
                    let word = base | u16::from(m) << 4 | u16::from(n) << 8;
                    let out = if bank == 0 {
                        sh2(word, m, n)
                    } else {
                        sh4(word, bank, m, n)
                    };
                    rows.check("sh-update", &[bank, m.into(), n.into(), i as u32], out);
                }
            }
        }
    }
    for pc in [u32::MAX - 3, u32::MAX - 1] {
        for first in [0x8d00, 0x8f00] {
            for owner in first..=first + 255 {
                for op in [0x9300, 0x93ff, 0xd500, 0xd5ff, 0xc700, 0xc7ff] {
                    rows.check(
                        "sh2-slot",
                        &[pc, owner.into(), op.into()],
                        sh2_slot(pc, owner, op),
                    );
                }
            }
        }
    }
}

fn sh2_slot(pc: u32, owner: u16, op: u16) -> Vec<u32> {
    use sh2::{Reference, SemanticError::UnresolvedSlotAddress, Sh2, decode_word};
    let at = pc.wrapping_add(2);
    let transfer = decode_word(owner).unwrap();
    let slot = decode_word(op).unwrap();
    let mut facts = Sh2::semantics(&slot, &at).unwrap();
    match Sh2::refine_delay_slot(&transfer, &slot, &at, &mut facts) {
        Err(UnresolvedSlotAddress { location }) if location == at => vec![0],
        Err(e) => panic!("{e}"),
        Ok(()) => {
            assert_eq!(facts.static_references.len(), 1);
            match facts.static_references[0].target {
                Reference::Memory { address, byte_len } => vec![1, byte_len.into(), address],
                Reference::Address(address) => vec![1, 0, address],
            }
        }
    }
}
