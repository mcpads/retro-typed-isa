//! DDI 0100I A2.8, A4.1.26, A4.1.102, A5.3 and A7.
//! ARM946E-S is a pre-v6 core. A doubleword needs eight-byte alignment.
use arm7tdmi::Register;
use arm946e_s::{
    AnalysisPoint, Arm946EsArm as Arm, Arm946EsThumb as Thumb, Location, ProcessorMode::Irq,
    decode_arm_bytes, decode_thumb_bytes,
};
use program_analysis::{
    ByteSpan, RegisterAnalysis,
    alignment::Error,
    memory::{Policy, Reason, Violation, arm946},
};
use typed_isa_core::{
    AccessKind::{Read, Write},
    AccessOccurrence::{Always, Conditional},
};

const AT: AnalysisPoint = AnalysisPoint::arm(0x4000, Irq);
fn reg(r: u8) -> Location {
    Location::Register(AT.register_location(Register::new(r).unwrap()))
}
fn span(start: u32, len: u32) -> ByteSpan {
    ByteSpan::new(start, len).unwrap()
}
fn facts(words: &[u32], inputs: &[(Location, u32)]) -> RegisterAnalysis<Arm> {
    let code = words
        .iter()
        .enumerate()
        .map(|(i, w)| {
            (
                AT.location + 4 * i as u32,
                decode_arm_bytes(&w.to_le_bytes()).unwrap(),
            )
        })
        .collect::<Vec<_>>();
    let tracked = inputs.iter().map(|&(r, _)| r).collect::<Vec<_>>();
    RegisterAnalysis::analyze_with_inputs(&code, AT, &tracked, inputs).unwrap()
}

#[test]
fn doubleword_postindex_and_inherited_updates_reach_subsequent_operands() {
    // STRD r0,[r4],#8 / LDR r2,[r4],#4 / STMIA r4!,{r0,r1} / STR r3,[r4]
    let r4 = reg(4);
    let a = facts(
        &[0xe0c4_00f8, 0xe494_2004, 0xe8a4_0003, 0xe584_3000],
        &[(r4, 0x2000)],
    );
    for (i, base) in [0x2000, 0x2008, 0x200c, 0x2014].into_iter().enumerate() {
        assert_eq!(a.before(i, &r4).unwrap().constant, Some(base), "input {i}");
    }
    for (i, start, len) in [
        (0, 0x2000, 8),
        (1, 0x2008, 4),
        (2, 0x200c, 8),
        (3, 0x2014, 4),
    ] {
        assert_eq!(a.memory_operands(i).unwrap()[0].bytes, Ok(span(start, len)));
    }
}

#[test]
fn thumb_multiple_transfers_update_the_incoming_bank_before_the_next_access() {
    // STMIA r1!,{r2,r3} / LDR r0,[r1] / PUSH {r0,lr} / STR r1,[sp]
    let at = AnalysisPoint::thumb(0x1000, Irq);
    let code = [0xc10cu16, 0x6808, 0xb501, 0x9100]
        .into_iter()
        .enumerate()
        .map(|(i, h)| {
            (
                0x1000 + 2 * i as u32,
                decode_thumb_bytes(&h.to_le_bytes()).unwrap(),
            )
        })
        .collect::<Vec<_>>();
    let (r1, sp) = (reg(1), reg(13));
    let a = RegisterAnalysis::<Thumb>::analyze_with_inputs(
        &code,
        at,
        &[r1, sp],
        &[(r1, 0x2000), (sp, 0x4000)],
    )
    .unwrap();
    assert_eq!(a.before(1, &r1).unwrap().constant, Some(0x2008));
    assert_eq!(a.before(3, &sp).unwrap().constant, Some(0x3ff8));
    for (i, start, len) in [
        (0, 0x2000, 8),
        (1, 0x2008, 4),
        (2, 0x3ff8, 8),
        (3, 0x3ff8, 4),
    ] {
        assert_eq!(a.memory_operands(i).unwrap()[0].bytes, Ok(span(start, len)));
    }
}

#[test]
fn predicated_pairs_check_both_words_without_assuming_writeback() {
    // STRDNE r0,[r4,#8]! / LDR r2,[r4]
    let a = facts(&[0x11e4_00f8, 0xe594_2000], &[(reg(4), 0x2000)]);
    let operands = a.memory_operands(0).unwrap();
    assert_eq!(operands.len(), 1);
    assert_eq!(operands[0].source.occurrence, Conditional);
    assert_eq!(operands[0].source.kind, Write);
    assert_eq!(operands[0].bytes, Ok(span(0x2008, 8)));
    assert_eq!(
        a.memory_operands(1).unwrap()[0].bytes,
        Err(Error::Unresolved)
    );
    let p = Policy {
        writable: &[span(0x2000, 16)],
        protected: &[span(0x200f, 1)],
        ..Policy::default()
    };
    assert!(matches!(
        a.verify_memory(&p),
        Err(Violation::Operand {
            input: 0,
            reason: Reason::Protected {
                address: 0x200f,
                ..
            },
            ..
        })
    ));
}

#[test]
fn an_eight_byte_access_is_never_a_rotated_word_or_a_four_byte_field() {
    // LDRD r0,[r4,r3] and STRD r0,[r4,r3].
    for (word, kind) in [(0xe184_00d3u32, Read), (0xe184_00f3, Write)] {
        let op = decode_arm_bytes(&word.to_le_bytes()).unwrap();
        for offset in 0..16 {
            let inputs = [(reg(4), 0x2000), (reg(3), offset)];
            let a = facts(&[word], &inputs);
            let placed = arm946::arm_operands(&op, AT, |r| {
                inputs
                    .iter()
                    .find_map(|(k, v)| (*k == Location::Register(r)).then_some(*v))
            })
            .unwrap();
            assert_eq!(a.arm946_memory_operands(0).unwrap(), placed);
            assert_eq!(
                (placed[0].source.kind, placed[0].source.occurrence),
                (kind, Always)
            );
            let address = 0x2000 + offset;
            let result = if address % 8 == 0 {
                assert_eq!(placed[0].transfer.unwrap().rotate_right_bits, 0);
                Ok(span(address, 8))
            } else {
                Err(Error::Misaligned {
                    address,
                    alignment: 8,
                })
            };
            assert_eq!(a.memory_operands(0).unwrap()[0].bytes, result);
            assert_eq!(placed[0].check_alignment(4).map(|r| r.bytes), result);
        }
        let overflow = facts(&[word], &[(reg(4), 0xffff_fff8), (reg(3), 8)]);
        assert_eq!(
            overflow.memory_operands(0).unwrap()[0].bytes,
            Err(Error::Overflow)
        );
    }
}

#[test]
fn pc_relative_pairs_and_ordinary_loads_keep_distinct_alignment_rules() {
    // LDRD [PC,#8] / LDR r2,[PC,#1] / LDC2 with device-defined width.
    let a = facts(&[0xe1cf_00d8, 0xe59f_2001, 0xfd91_0101], &[]);
    assert_eq!(a.memory_operands(0).unwrap()[0].bytes, Ok(span(0x4010, 8)));
    let load = a.arm946_memory_operands(1).unwrap()[0].transfer.unwrap();
    assert_eq!(
        (load.effective_address, load.bytes, load.rotate_right_bits),
        (0x400d, span(0x400c, 4), 8)
    );
    assert_eq!(
        a.memory_operands(2).unwrap()[0].bytes,
        Err(Error::Unsupported)
    );
    assert!(a.arm946_memory_operands(3).is_none());
    for (pc, word) in [(0xffff_fff8, 0xe1cf_00d0u32), (0, 0xe14f_01f0)] {
        let op = decode_arm_bytes(&word.to_le_bytes()).unwrap();
        let pair = arm946::arm_operands(&op, AnalysisPoint::arm(pc, Irq), |_| None).unwrap();
        assert_eq!(pair[0].transfer, Err(Error::Overflow));
    }
}

#[test]
fn mode_three_pairs_use_a_split_byte_offset_and_the_incoming_postindex_base() {
    // A5.3 has three index modes, a sign bit and two four-bit halves.
    let base = 0x2000u32;
    for (p_w, post) in [(0, true), (1 << 24, false), (1 << 24 | 1 << 21, false)] {
        for (u, add) in [(0, false), (1 << 23, true)] {
            for (form, kind) in [(0xd0, Read), (0xf0, Write)] {
                for displacement in 0..256 {
                    let raw = 0xe044_0000u32
                        | p_w
                        | u
                        | form
                        | (displacement & 0xf0) << 4
                        | (displacement & 15);
                    let address = if post {
                        base
                    } else if add {
                        base + displacement
                    } else {
                        base - displacement
                    };
                    let op = decode_arm_bytes(&raw.to_le_bytes()).unwrap();
                    let placed = arm946::arm_operands(&op, AT, |r| {
                        (Location::Register(r) == reg(4)).then_some(base)
                    })
                    .unwrap();
                    assert_eq!(placed.len(), 1);
                    assert_eq!(placed[0].source.kind, kind);
                    let expected = if address % 8 == 0 {
                        Ok(span(address, 8))
                    } else {
                        Err(Error::Misaligned {
                            address,
                            alignment: 8,
                        })
                    };
                    assert_eq!(placed[0].transfer.map(|t| t.bytes), expected, "{raw:08x}");
                }
            }
        }
    }
}

// DDI 0100I A2.4, A7 STR (3). The stack-relative form selects the
// current physical SP. A missing bank is different from a wrong ISA state.
#[test]
fn standalone_thumb_operands_require_the_selected_physical_stack_pointer() {
    let op = decode_thumb_bytes(&0x9001u16.to_le_bytes()).unwrap(); // STR r0,[sp,#4]
    let irq = AnalysisPoint::thumb(0x1000, Irq);
    let system = AnalysisPoint::thumb(0x1000, arm946e_s::ProcessorMode::System);
    let read = |r| (r == irq.register_location(Register::SP)).then_some(0x3000);
    let resolved = arm946::thumb_operands(&op, irq, read).unwrap();
    assert_eq!(resolved.len(), 1);
    assert_eq!(resolved[0].source.kind, Write);
    assert_eq!(resolved[0].source.occurrence, Always);
    assert_eq!(resolved[0].transfer.unwrap().bytes, span(0x3004, 4));
    let missing = arm946::thumb_operands(&op, system, read).unwrap();
    assert_eq!(missing.len(), 1);
    assert_eq!(missing[0].transfer, Err(Error::Unresolved));
    assert_eq!(
        arm946::thumb_operands(&op, AT, read),
        Err(Error::Instruction)
    );
}
