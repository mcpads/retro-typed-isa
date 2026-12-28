//! Sony VFPU User's Manual §8.5, PSPDEV VFPU docs (prefixes and
//! operand sizes) and the PSPDEV assembler's inline prefix restrictions.
//! No production descriptor, prefix rule or successor selects a case.
#[path = "../../crates/allegrex/tests/fixtures/vfpu_forms.rs"]
mod forms;
#[path = "../../crates/allegrex/tests/fixtures/vfpu_prefix.rs"]
mod rules;
use allegrex::{
    Allegrex, AnalysisPoint, DestinationPrefixLane as Out, DestinationPrefixState as D,
    DestinationSaturation as Sat, InstructionSemantics, Location as L, SemanticError,
    SourcePrefixConstant::*,
    SourcePrefixLane as In, SourcePrefixState as S,
    SourcePrefixValue::*,
    VectorComponent::{W, X, Y, Z},
    VectorSize::{Pair, Quad, Single, Triple},
    VfpuControlRegister as C, VfpuPrefixState as State, VfpuPrefixUse as Rule, decode_word,
};
use typed_isa_core::{
    AccessKind::{Read, Write},
    AccessOccurrence::{Always, Conditional},
    StaticSemantics,
};
const WIDTHS: [u32; 4] = [0, 0x80, 0x8000, 0x8080];

// The two component bits denote a constant index when CST is set.
fn input(code: u32) -> In {
    let value = if code & 8 != 0 {
        Constant(
            [
                Zero, One, Two, OneHalf, Three, OneThird, OneQuarter, OneSixth,
            ][(code & 7) as usize],
        )
    } else {
        Component {
            component: [X, Y, Z, W][(code & 3) as usize],
            absolute: code & 4 != 0,
        }
    };
    In {
        value,
        negate: code & 16 != 0,
    }
}

fn output(saturation: Sat, mask: bool) -> D {
    D::Known([Out { saturation, mask }; 4])
}

fn sources() -> [S; 8] {
    [
        S::Inactive,
        S::Unknown,
        S::Known([input(0); 4]),
        S::Known([input(1); 4]),
        S::Known([input(2); 4]),
        S::Known([input(3); 4]),
        S::Known([input(8); 4]),
        S::Known([input(16); 4]),
    ]
}

fn destinations() -> [D; 5] {
    [
        D::Inactive,
        D::Unknown,
        output(Sat::None, false),
        output(Sat::None, true),
        output(Sat::NegativeOneToOne, false),
    ]
}

fn legal_source(rule: Rule, variant: usize, width: usize) -> bool {
    use Rule::*;
    match (rule, variant) {
        (_, 0) | (NoEffect | Overwrite, _) => true,
        (Prohibited, _) => false,
        (Valid, 1) => width == 4,
        (Valid | OnlySwizzle, 2..=5) => variant - 2 < width,
        (_, _) => rule == Valid,
    }
}

fn successor(name: &str, mut state: State, unaffected: bool) -> State {
    match name {
        "mtvc" | "vmtvc" => state.source = S::Unknown, // fixture uses VFPU_PFXS
        "vpfxs" => state.source = S::Known([input(0); 4]),
        "vpfxt" => state.target = S::Known([input(0); 4]),
        "vpfxd" => state.destination = output(Sat::None, false),
        _ if !unaffected => return State::inactive(),
        _ => {}
    }
    state
}

#[test]
fn prefix_classes_in_each_manual_form() {
    let mut count = 0;
    let mut mismatched = 0;
    for &(name, word) in forms::MANUAL_VFPU_FORMS {
        let rule = rules::MANUAL_PREFIX_RULE_GROUPS
            .iter()
            .find(|(_, names)| names.contains(&name))
            .unwrap()
            .0;
        let i = decode_word(word, 0).unwrap();
        // VCMP.FL in the fixture consumes prefixes without indexing VS/VT.
        let constant = matches!(name, "vcmp.s" | "vcmp.p" | "vcmp.t" | "vcmp.q");
        let width = WIDTHS
            .iter()
            .position(|&bits| word & 0x8080 == bits)
            .unwrap()
            + 1;
        let no_effect = [rule.source, rule.target, rule.destination]
            .iter()
            .all(|&x| x == Rule::NoEffect);
        for (s, source) in sources().into_iter().enumerate() {
            for (t, target) in sources().into_iter().enumerate() {
                for (d, destination) in destinations().into_iter().enumerate() {
                    count += 1;
                    let state = State {
                        source,
                        target,
                        destination,
                    };
                    let forbidden = if !constant && !legal_source(rule.source, s, width) {
                        Some(C::SourcePrefix)
                    } else if !constant && !legal_source(rule.target, t, width) {
                        Some(C::TargetPrefix)
                    } else if (rule.destination == Rule::Prohibited && d != 0)
                        || (rule.destination == Rule::OnlyWriteMask && matches!(d, 1 | 4))
                    {
                        Some(C::DestinationPrefix)
                    } else {
                        None
                    };
                    match Allegrex::semantics(&i, &AnalysisPoint::new(0, state)) {
                        Err(SemanticError::ProhibitedPrefix { control, .. })
                            if Some(control) == forbidden => {}
                        Ok(facts) if forbidden.is_none() => {
                            let flow = facts.control_flow;
                            let after = match flow.delay_slot {
                                Some(slot) => slot.point,
                                None => flow.fallthrough.unwrap(),
                            };
                            assert_eq!(after.prefixes, successor(name, state, no_effect), "{name}");
                            assert_eq!(after.location, 4);
                        }
                        actual => {
                            if mismatched == 0 {
                                eprintln!(
                                    "{name} ({s},{t},{d}) expected {forbidden:?}, got {:?}",
                                    actual.err()
                                );
                            }
                            mismatched += 1;
                        }
                    }
                }
            }
        }
    }
    assert_eq!(count, 268 * 8 * 8 * 5);
    assert_eq!(mismatched, 0);
}

fn read_mask(facts: &InstructionSemantics, index: u8, n: usize) -> u8 {
    let mut seen = 0;
    for a in &facts.location_accesses {
        if let L::VfpuVectorLane {
            register,
            size,
            component,
        } = a.location
            && register.index() == index
            && a.kind == Read
        {
            assert_eq!(a.occurrence, Always);
            assert_eq!(size, [Single, Pair, Triple, Quad][n - 1]);
            seen |= 1 << (component as u8);
        }
    }
    seen
}

fn selectors(raw: u32) -> [u32; 4] {
    std::array::from_fn(|i| {
        ((raw >> (i * 2)) & 3)
            | (((raw >> (8 + i)) & 1) << 2)
            | (((raw >> (12 + i)) & 1) << 3)
            | (((raw >> (16 + i)) & 1) << 4)
    })
}

#[test]
fn all_source_prefix_fields() {
    // Raw prefix first, then VADD (both inputs) or VABS (swizzle only).
    let mut bad = [0usize; 3];
    let mut valid = [0usize; 3];
    for raw in 0..1 << 20 {
        let fields = selectors(raw);
        let known = S::Known(fields.map(input));
        for (prefix, which) in [
            (0xdc00_0000u32, C::SourcePrefix),
            (0xdd00_0000, C::TargetPrefix),
        ] {
            let before = AnalysisPoint::new(0, State::inactive());
            let (_, f) =
                Allegrex::decode_with_semantics(&(prefix | raw).to_le_bytes(), &before).unwrap();
            let mut want = State::inactive();
            if which == C::SourcePrefix {
                want.source = known;
            } else {
                want.target = known;
            }
            assert_eq!(
                f.control_flow.fallthrough,
                Some(AnalysisPoint::new(4, want))
            );
        }
        let mut mask = 0u8;
        for (size, bits) in WIDTHS.iter().enumerate() {
            let c = fields[size];
            if c & 8 == 0 {
                mask |= 1 << (c & 3);
            }
            let n = size + 1;
            for (k, base, register, control) in [
                (0, 0x6008_0400, 4, C::SourcePrefix),
                (1, 0x6008_0400, 8, C::TargetPrefix),
                (2, 0xd001_0400, 4, C::SourcePrefix),
            ] {
                let legal = mask < (1 << n) && (k != 2 || raw < 256);
                valid[k] += usize::from(legal);
                let mut entry = State::inactive();
                if k == 1 {
                    entry.target = known;
                } else {
                    entry.source = known;
                }
                let word = base | bits;
                let op = decode_word(word, 4).unwrap();
                match Allegrex::semantics(&op, &AnalysisPoint::new(4, entry)) {
                    Ok(f) if legal => {
                        assert_eq!(read_mask(&f, register, n), mask);
                        assert_eq!(
                            f.control_flow.fallthrough.unwrap().prefixes,
                            State::inactive()
                        );
                    }
                    Err(SemanticError::ProhibitedPrefix { control: which, .. })
                        if !legal && which == control => {}
                    _ => bad[k] += 1,
                }
            }
        }
    }
    // A live position may select any of n components with abs/neg
    // or one of eight signed constants. Each unused field has 32 choices.
    let total = (1..=4u32)
        .map(|n| (16 + 4 * n).pow(n) * 32u32.pow(4 - n))
        .sum::<u32>() as usize;
    assert_eq!(valid, [total, total, 64 + 64 + 108 + 256]);
    assert_eq!(bad, [0; 3]);
}

#[test]
fn every_destination_prefix_and_mask() {
    for raw in 0..4096u32 {
        let sat = [
            Some(Sat::None),
            Some(Sat::ZeroToOne),
            None,
            Some(Sat::NegativeOneToOne),
        ];
        let state = std::array::from_fn::<_, 4, _>(|k| sat[((raw >> (2 * k)) & 3) as usize]);
        let before = AnalysisPoint::new(0, State::inactive());
        let value = Allegrex::decode_with_semantics(&(0xde00_0000 | raw).to_le_bytes(), &before);
        if state.contains(&None) {
            assert!(value.is_err());
            continue;
        }
        let after = value.unwrap().1.control_flow.fallthrough.unwrap();
        let lanes = std::array::from_fn(|k| Out {
            saturation: state[k].unwrap(),
            mask: raw & (1 << (k + 8)) != 0,
        });
        assert_eq!(after.prefixes.destination, D::Known(lanes));
        for (i, bits) in WIDTHS.iter().enumerate() {
            for base in [0x6008_0400, 0xd200_0400] {
                let op = decode_word(base | bits, 4).unwrap();
                let f = Allegrex::semantics(&op, &after);
                if base == 0xd200_0400 && raw & 255 != 0 {
                    assert!(matches!(
                        f,
                        Err(SemanticError::ProhibitedPrefix {
                            control: C::DestinationPrefix,
                            ..
                        })
                    ));
                    continue;
                }
                let mut written = 0;
                for a in f.unwrap().location_accesses {
                    if let L::VfpuVectorLane {
                        register,
                        component,
                        ..
                    } = a.location
                        && a.kind == Write
                    {
                        assert_eq!(register.index(), 0);
                        assert_eq!(a.occurrence, Always);
                        written |= 1u32 << (component as u8);
                    }
                }
                assert_eq!(written, ((1 << (i + 1)) - 1) & !(raw >> 8));
            }
        }
    }
}

#[test]
fn compare_uses_only_the_operands_required_by_the_predicate() {
    for (i, bits) in WIDTHS.iter().enumerate() {
        for cond in 0..16u32 {
            let op = decode_word(0x6c08_0400 | bits | cond, 0).unwrap();
            for (s, source) in sources().into_iter().enumerate() {
                for (t, target) in sources().into_iter().enumerate() {
                    let mut entry = State::inactive();
                    entry.source = source;
                    entry.target = target;
                    let legal = matches!(cond, 0 | 4)
                        || (legal_source(Rule::Valid, s, i + 1)
                            && (cond >= 8 || legal_source(Rule::Valid, t, i + 1)));
                    let result = Allegrex::semantics(&op, &AnalysisPoint::new(0, entry));
                    assert_eq!(
                        result.is_ok(),
                        legal,
                        "size {} pred {cond} s {s} t {t}",
                        i + 1
                    );
                    let Ok(facts) = result else { continue };
                    let mut reads = [0u8; 2];
                    let mut cc = 0;
                    for access in facts.location_accesses {
                        match access.location {
                            L::VfpuVectorLane {
                                register,
                                size,
                                component,
                            } => {
                                let operand = match register.index() {
                                    4 => 0,
                                    8 => 1,
                                    _ => panic!("unexpected comparison input"),
                                };
                                assert_eq!(size, [Single, Pair, Triple, Quad][i]);
                                assert_eq!(access.kind, Read);
                                let unknown = [s, t][operand] == 1;
                                assert_eq!(
                                    access.occurrence,
                                    if unknown { Conditional } else { Always }
                                );
                                reads[operand] |= 1 << component as u8;
                            }
                            L::VfpuCondition(bit) => {
                                assert_eq!(access.kind, Write);
                                assert_eq!(access.occurrence, Always);
                                cc |= 1u8 << bit.index();
                            }
                            L::VfpuControl(_) => {}
                            _ => panic!("unexpected comparison effect {access:?}"),
                        }
                    }
                    let lanes = (1u8 << (i + 1)) - 1;
                    let mask = |v| [lanes, lanes, 1, 2, 4, 8, 0, 1][v];
                    let expected = match cond {
                        0 | 4 => [0, 0],
                        8.. => [mask(s), 0],
                        _ => [mask(s), mask(t)],
                    };
                    assert_eq!(reads, expected);
                    assert_eq!(cc, lanes | 0x30);
                    assert_eq!(
                        facts.control_flow.fallthrough.unwrap().prefixes,
                        State::inactive()
                    );
                }
            }
        }
    }
}
