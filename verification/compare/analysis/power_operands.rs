//! IBM Gekko User's Manual v1.2, §§2.3, 4.5.6 and ch. 12. Build
//! big-endian words from the D, X, DW and indexed paired-single fields.
//! The reference sees the actual word, including W, I, NB and Rc.
use super::{
    Rows,
    operand_policy::{Width, decode, memory, registers},
};
use powerpc_gekko_750cl::{
    AnalysisPoint, GeneralRegister, IntegerExceptionField, Location, MemoryAddress, MemoryWidth,
    PairedSingleWidth, PowerPc750Cl, PowerPcGekko, QuantizationRegister, QuantizationSource,
    SpecialPurposeRegister,
};
use program_analysis::{RegisterAnalysis, memory::MemoryProfile};

const PC: u32 = 0x1000;
const BASE: Option<u32> = Some(0x1008);

fn reg(n: u8) -> GeneralRegister {
    GeneralRegister::new(n).unwrap()
}

fn gpr(n: u8) -> Location {
    Location::GeneralRegister(reg(n))
}

fn d(op: u32, data: u32, ra: u32, imm: u32) -> u32 {
    op << 26 | data << 21 | ra << 16 | imm
}

fn x(xo: u32, ra: u32, rb: u32) -> u32 {
    // Only stwcx. in this selection sets Rc.
    d(31, 8, ra, rb << 11 | xo << 1 | u32::from(xo == 150))
}

#[derive(Clone, Copy)]
struct Inputs {
    r0: Option<u32>,
    r3: Option<u32>,
    xer: Option<u32>,
    gqr: Option<u32>,
}

const NORMAL: Inputs = Inputs {
    r0: Some(0x20),
    r3: BASE,
    xer: None,
    gqr: None,
};

fn transfers(mut visit: impl FnMut(u32, Inputs)) {
    // Ordinary and updating integer, multiple-register and FP transfers.
    // LMW/STMW start at R30, so they cover two registers.
    for op in 32..=55 {
        let data = if matches!(op, 46 | 47) { 30 } else { 8 };
        for r3 in [BASE, Some(0x1009), None] {
            visit(d(op, data, 3, 0xfffc), Inputs { r3, ..NORMAL });
        }
        if op % 2 == 0 || op == 47 {
            visit(d(op, data, 0, 4), NORMAL);
        }
    }
    visit(
        d(32, 8, 3, 0),
        Inputs {
            r3: Some(0xffff_fffe),
            ..NORMAL
        },
    );

    // LWZX, LWZUX, STWX, STWUX, LWARX, STWCX., LWBRX, STWBRX.
    for xo in [23, 55, 151, 183, 20, 150, 534, 662] {
        for r0 in [Some(0x20), Some(1), None] {
            visit(x(xo, 3, 0), Inputs { r0, ..NORMAL });
        }
        if !matches!(xo, 55 | 183) {
            visit(x(xo, 0, 4), NORMAL);
        }
    }
    // DCBZ and DCBZ_L on opposite sides of a block boundary.
    for op in [0x7c00_07ec, 0x1000_07ec] {
        for r3 in [BASE, Some(0x101b), Some(0x101c), None] {
            visit(op | 3 << 16 | 4 << 11, Inputs { r3, ..NORMAL });
        }
    }
    for xo in [597, 725] {
        for nb in [0, 1, 5, 31] {
            visit(x(xo, 3, nb), NORMAL);
        }
    }
    for xo in [533, 661] {
        let word = x(xo, 3, 4);
        visit(word, NORMAL);
        // LSWX from R8 can fill R8..R31 and R0..R2. Byte 109
        // reaches the address register R3. STSWX has no such write.
        let counts: &[u32] = if xo == 533 {
            &[0, 1, 7, 32, 108, 109, 127]
        } else {
            &[0, 1, 7, 32, 127]
        };
        for &count in counts {
            visit(
                word,
                Inputs {
                    xer: Some(0x8000_0000 | count),
                    ..NORMAL
                },
            );
        }
        visit(
            word,
            Inputs {
                r3: None,
                xer: Some(0),
                ..NORMAL
            },
        );
    }

    // PSQ_L, PSQ_LU, PSQ_ST, PSQ_STU and the corresponding X forms.
    // Deliberately distinguish the two type fields of GQR2.
    let displacements = [56, 57, 60, 61].map(|op| (d(op, 8, 3, 2 << 12 | 0xffc), 15));
    let indexed = [6, 38, 7, 39].map(|xo| (d(4, 8, 3, 4 << 11 | 2 << 7 | xo << 1), 10));
    for (base, bit) in displacements.into_iter().chain(indexed) {
        for w in [0, 1] {
            let word = base | w << bit;
            visit(word, NORMAL);
            for value in [0, 0x40005, 0x50004, 0x60007, 0x70006, 0x10003] {
                visit(
                    word,
                    Inputs {
                        gqr: Some(value),
                        ..NORMAL
                    },
                );
            }
            for value in [0, 0x50007] {
                visit(
                    word,
                    Inputs {
                        r3: Some(0x1009),
                        gqr: Some(value),
                        ..NORMAL
                    },
                );
            }
        }
    }
}

fn bindings<const N: usize>(
    key: &mut Vec<u32>,
    locations: [Location; N],
    values: [Option<u32>; N],
) -> Vec<(Location, u32)> {
    let mut inputs = Vec::new();
    for (loc, value) in locations.into_iter().zip(values) {
        key.extend([u32::from(value.is_some()), value.unwrap_or(0)]);
        if let Some(n) = value {
            inputs.push((loc, n));
        }
    }
    inputs
}

fn address(word: u32) -> MemoryAddress {
    let ra = ((word >> 16) & 31) as u8;
    let base = (ra != 0).then(|| reg(ra));
    let index = reg(((word >> 11) & 31) as u8);
    match word >> 26 {
        // NB occupies the RB field of LSWI and STSWI.
        31 if matches!((word >> 1) & 1023, 597 | 725) => {
            MemoryAddress::BaseOffset { base, offset: 0 }
        }
        4 | 31 => MemoryAddress::BaseIndex { base, index },
        56 | 57 | 60 | 61 => MemoryAddress::BaseOffset {
            base,
            offset: ((word << 20) as i32 >> 20) as i16,
        },
        _ => MemoryAddress::BaseOffset {
            base,
            offset: word as i16,
        },
    }
}

fn data<S>(rows: &mut Rows, profile: u32)
where
    S: MemoryProfile<CodeLocation = u32, AnalysisPoint = AnalysisPoint, Location = Location>,
{
    let gqr = QuantizationRegister::new(2).unwrap();
    let locations = [
        gpr(0),
        gpr(3),
        gpr(4),
        Location::SpecialPurposeRegister(SpecialPurposeRegister::Xer),
        Location::QuantizationRegister(gqr),
    ];
    transfers(|word, state| {
        let mut key = vec![profile, word];
        let inputs = bindings(
            &mut key,
            locations,
            [state.r0, state.r3, Some(4), state.xer, state.gqr],
        );
        let code = [decode::<S>(PC, &word.to_be_bytes())];
        let a = RegisterAnalysis::<S>::analyze_with_inputs(
            &code,
            AnalysisPoint::new(PC),
            &locations,
            &inputs,
        )
        .unwrap();
        let expected = rows.expected("power-memory", &key);
        let width = |loc: &Location| {
            let Location::Memory(m) = *loc else {
                return None;
            };
            let request = match m.address {
                MemoryAddress::EvictedCacheBlock { base, index } => {
                    assert_eq!(m.width, MemoryWidth::CacheBlock);
                    MemoryAddress::BaseIndex { base, index }
                }
                other => other,
            };
            assert_eq!(request, address(word), "{key:x?}");
            Some(match m.width {
                MemoryWidth::Known(n) | MemoryWidth::Sequence(n) => Width::Fixed(n),
                MemoryWidth::CacheBlock => Width::Fixed(32),
                MemoryWidth::XerSelectedSequence => {
                    if state.xer.is_some_and(|n| n & 127 == 0) {
                        return None;
                    }
                    Width::Bounded(127)
                }
                MemoryWidth::Quantized { width, source } => {
                    let indexed = word >> 26 == 4;
                    let load = if indexed {
                        word & 2 == 0
                    } else {
                        word >> 26 < 60
                    };
                    let field = if load {
                        QuantizationSource::Load(gqr)
                    } else {
                        QuantizationSource::Store(gqr)
                    };
                    assert_eq!(source, field, "{key:x?}");
                    let single = word & (1 << if indexed { 10 } else { 15 }) != 0;
                    assert_eq!(width == PairedSingleWidth::Single, single, "{key:x?}");
                    Width::Bounded(if single { 4 } else { 8 })
                }
            })
        };
        memory(&a, 0, &key, &expected, width);
        // The separately bindable count is XER[25..31] in IBM numbering.
        // Check the same oracle with only that view, including XER.SO=1.
        if let Some(xer) = state.xer {
            let mut fields = locations;
            fields[3] = Location::IntegerExceptionField(IntegerExceptionField::StringByteCount);
            let mut parts = inputs;
            parts.retain(|&(loc, _)| loc != locations[3]);
            parts.push((fields[3], xer & 127));
            let projected = RegisterAnalysis::<S>::analyze_with_inputs(
                &code,
                AnalysisPoint::new(PC),
                &fields,
                &parts,
            )
            .unwrap();
            memory(&projected, 0, &key, &expected, width);
        }
    });
}

fn integer<S>(rows: &mut Rows, profile: u32)
where
    S: MemoryProfile<CodeLocation = u32, AnalysisPoint = AnalysisPoint, Location = Location>,
{
    let locations = [gpr(0), gpr(3), gpr(4), gpr(8)];
    for r3 in [BASE, None] {
        let loads = [32, 33, 37, 51, 55].map(|op| d(op, 8, 3, 0xfffc));
        for word in loads.into_iter().chain([
            x(55, 3, 0),
            x(183, 3, 0),
            d(14, 8, 0, 0xffff),
            d(15, 8, 3, 0xfffe),
            d(24, 3, 8, 0xa5),
        ]) {
            let mut key = vec![profile, word];
            let inputs = bindings(
                &mut key,
                locations,
                [Some(0x20), r3, Some(4), Some(0xabcd_1234)],
            );
            let code = [decode::<S>(PC, &word.to_be_bytes())];
            let a = RegisterAnalysis::<S>::analyze_with_inputs(
                &code,
                AnalysisPoint::new(PC),
                &locations,
                &inputs,
            )
            .unwrap();
            rows.check("power-register", &key, registers(&a, 0, &locations));
        }
    }
}

// Only instructions capable of changing the address translation invalidate
// a fixed map. The two SPR writes distinguish BATs from ordinary XER state.
fn mapping<S: MemoryProfile<CodeLocation = u32>>() {
    for (word, invalidates) in [
        (0x7c60_0124_u32, true), // mtmsr r3
        (0x7c64_01a4, true),     // mtsr 4,r3
        (0x7c70_83a6, true),     // mtibatu 0,r3
        (0x7c00_2264, true),     // tlbie r4
        (0x7c64_04a6, false),    // mfsr r3,4
        (0x7c61_03a6, false),    // mtxer r3
        (d(32, 8, 3, 0), false),
    ] {
        let (_, ins) = decode::<S>(PC, &word.to_be_bytes());
        assert_eq!(S::changes_mapping(&ins), invalidates, "{word:08x}");
    }
}

pub(super) fn compare(rows: &mut Rows) {
    data::<PowerPcGekko>(rows, 0);
    data::<PowerPc750Cl>(rows, 1);
    integer::<PowerPcGekko>(rows, 0);
    integer::<PowerPc750Cl>(rows, 1);
    mapping::<PowerPcGekko>();
    mapping::<PowerPc750Cl>();
}
