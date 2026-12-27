//! Use the public checker with real instruction inventories. Bit 15
//! identifies a mirror for this fixture, not a property of the Z80.
use super::Rows;
use checked_replacement::{CheckError as Error, InlineReplacement, Inventory};
use typed_isa_core::StaticSemantics;
use z80::{
    AssembledProgram, Assembler, ByteOperand, ByteRegister, Instruction as I, Location, Reference,
    Z80,
};

const START: u16 = 0x4000;
fn program(ops: impl IntoIterator<Item = I>) -> AssembledProgram {
    Assembler::new().emit_all(ops).assemble(START).unwrap()
}

fn site<'a>(before: &'a [u8], after: &'a AssembledProgram) -> InlineReplacement<'a, 'a, Z80> {
    InlineReplacement {
        original: before,
        replacement: after.bytes(),
        spans: after.instruction_spans(),
        protected: &[],
        entries: &[],
        retained: &[],
    }
}
fn point(offset: usize) -> Option<u16> {
    START.checked_add(offset.try_into().ok()?)
}
fn key(a: &u16) -> u16 {
    a & 0x7fff
}
fn memory(r: &Reference) -> Option<Vec<u16>> {
    let Reference::Memory { address, byte_len } = *r else {
        return None;
    };
    Some((0..byte_len).map(|i| address + u16::from(i)).collect())
}

fn incoming(rows: &mut Rows) {
    let after = program([I::LdRImm(ByteOperand::A, 7), I::LdRImm(ByteOperand::B, 9)]);
    for mirror in [0, 0x8000] {
        for target in START - 1 + mirror..=START + 4 + mirror {
            let expected = rows.expected("inline-entry", &[target.into()]);
            let entries = [0x2000, target];
            let result = InlineReplacement {
                entries: &entries,
                ..site(&[0; 4], &after)
            }
            .check(point, key, memory);
            if let Err(e) = &result {
                assert!(
                    matches!(e,Error::Entry{index:1,offset} if *offset==usize::from(key(&target)-START)),
                    "{e:?}"
                );
            }
            assert_eq!(
                expected,
                [u32::from(result.is_ok())],
                "explicit {target:#x}"
            );
            for branch in [I::Jp(target), I::Call(target)] {
                let seq = Z80::analyze_sequence([(0x2000, &branch)]).unwrap();
                let retained = [&seq];
                let result = InlineReplacement {
                    retained: &retained,
                    ..site(&[0; 4], &after)
                }
                .check(point, key, memory);
                if let Err(e) = &result {
                    assert!(
                        matches!(e,Error::Incoming{index:0,instruction:0,offset,..}
                        if *offset==usize::from(key(&target)-START)),
                        "{e:?}"
                    );
                }
                assert_eq!(expected, [u32::from(result.is_ok())], "incoming {branch:?}");
            }
        }
        for a in START - 2 + mirror..=START + 6 + mirror {
            let expected = rows.expected("inline-word", &[a.into()]);
            let read = I::LdHLAddr(a);
            let code = program([read, I::Nop]);
            let seq = Z80::analyze_sequence([(0x2000, &read)]).unwrap();
            let retained = [&seq];
            for which in [Inventory::Replacement, Inventory::Retained(0)] {
                let request = if which == Inventory::Replacement {
                    site(code.bytes(), &code)
                } else {
                    InlineReplacement {
                        retained: &retained,
                        ..site(&[0; 4], &after)
                    }
                };
                let result = request.check(point, key, memory);
                if let Err(e) = &result {
                    assert!(
                        matches!(e,Error::ReferenceOverlap{inventory,instruction:0,offset}
                      if *inventory==which && *offset==usize::from(key(&a).saturating_sub(START))),
                        "{e:?}"
                    );
                }
                assert_eq!(
                    expected,
                    [u32::from(result.is_ok())],
                    "inline-word {a:#x} {which:?}"
                );
            }
        }
    }
}

fn contexts(rows: &mut Rows) {
    use v30::{AnalysisPoint, CodeLocation, InterruptState as State, V30};
    let loc = |i| CodeLocation {
        seg: 0x1000,
        off: START + i,
    };
    let mut asm = v30::Assembler::new();
    for _ in 0..4 {
        asm.emit(v30::Instruction::Nop);
    }
    let code = asm.assemble(loc(0)).unwrap();
    for offset in 0..=4 {
        for (i, state) in [State::Enabled, State::Disabled].into_iter().enumerate() {
            let entries = [AnalysisPoint::new(loc(offset), state)];
            let result = InlineReplacement::<V30> {
                original: &[0x90; 4],
                replacement: code.bytes(),
                spans: code.instruction_spans(),
                entries: &entries,
                protected: &[],
                retained: &[],
            }
            .check(
                |n| Some(AnalysisPoint::new(loc(n as u16), State::Enabled)),
                |a| a.linear(),
                |_| None,
            );
            if let Err(e) = &result {
                assert!(matches!(e, Error::Entry { index: 0, .. }), "{e:?}");
            }
            rows.check(
                "inline-context",
                &[offset.into(), i as u32],
                [result.is_ok().into()],
            );
        }
    }

    use sh2::{Instruction as H, Sh2};
    let code = sh2::Assembler::new()
        .emit_all([H::Nop; 2])
        .assemble(0x4000)
        .unwrap();
    for target in [0x3ffe, 0x4000, 0x4002, 0x4004] {
        let op = H::Bra {
            disp: ((target - 0x3e04) / 2) as i16,
        };
        let seq = Sh2::analyze_sequence([(0x3e00, &op), (0x3e02, &H::Nop)]).unwrap();
        let retained = [&seq];
        let result = InlineReplacement::<Sh2> {
            original: &[0, 9, 0, 9],
            replacement: code.bytes(),
            spans: code.instruction_spans(),
            entries: &[],
            protected: &[],
            retained: &retained,
        }
        .check(|n| Some(0x4000 + n as u32), |a| *a, |_| None);
        if let Err(e) = &result {
            assert!(
                matches!(
                    e,
                    Error::Incoming {
                        index: 0,
                        instruction: 0,
                        ..
                    }
                ),
                "{e:?}"
            );
        }
        rows.check("inline-slot", &[target], [result.is_ok().into()]);
    }
}

fn cells(n: u32) -> AssembledProgram {
    program([n / 5, n % 5].into_iter().flat_map(|k| match k {
        0 => vec![I::Nop; 3],
        1 => vec![I::LdAAddr(0x6000)],
        2 => vec![I::LdAddrA(0x6000)],
        3 => vec![I::LdHLAddr(0x6000)],
        _ => vec![I::LdAAddr(0x6001)],
    }))
}

pub(super) fn compare(rows: &mut Rows) {
    incoming(rows);
    contexts(rows);
    for old in 0..25 {
        let before = cells(old);
        for new in 0..25 {
            let after = cells(new);
            let result = site(before.bytes(), &after).check(point, key, memory);
            match &result {
                Ok(p) => {
                    assert_eq!(p.original(), before.bytes());
                    assert_eq!(p.replacement(), after.bytes());
                }
                Err(Error::ChangedReferences) => {}
                Err(e) => panic!("{e:?}"),
            }
            rows.check("inline-order", &[old, new], [result.is_ok().into()]);
        }
    }
    for (i, r) in [ByteOperand::A, ByteOperand::B, ByteOperand::C]
        .into_iter()
        .enumerate()
    {
        let after = program([I::LdRImm(r, 0x42)]);
        for mask in 0..8 {
            let protected: Vec<_> = [ByteRegister::A, ByteRegister::B, ByteRegister::C]
                .into_iter()
                .enumerate()
                .filter(|(j, _)| mask & (1 << j) != 0)
                .map(|(_, r)| Location::ByteRegister(r))
                .collect();
            let result = InlineReplacement {
                protected: &protected,
                ..site(&[0; 2], &after)
            }
            .check(point, key, memory);
            if let Err(e) = &result {
                assert!(matches!(e, Error::Clobber { instruction: 0, .. }), "{e:?}");
            }
            rows.check("inline-write", &[i as u32, mask], [result.is_ok().into()]);
        }
    }
}
