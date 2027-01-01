//! Fixed expectations for whole instructions from Zilog UM008011-0816,
//! W65C816S §§3.5.9, 7.8.3.2, 7.18 and Hudson's block transfer tables.
#![cfg(any(feature = "z80-core", feature = "w65c816", feature = "huc6280"))]

use program_analysis::{
    ByteSpan,
    alignment::Error,
    memory::{
        Policy,
        block::{Block, Exit, Phase},
    },
};

fn span(address: u32, len: u32) -> ByteSpan {
    ByteSpan::new(address, len).unwrap()
}

fn all() -> Policy<'static> {
    Policy {
        readable: &[ByteSpan::ALL],
        writable: &[ByteSpan::ALL],
        protected: &[],
    }
}

#[cfg(feature = "z80-core")]
mod zilog {
    use super::*;
    use program_analysis::memory::{Reason, block::Z80Entry};
    use typed_isa_core::AccessOccurrence::{Always, Conditional};
    use z80::Instruction::*;

    const ENTRY: Z80Entry = Z80Entry {
        hl: 0,
        de: Some(1),
        bc: 0,
    };

    #[test]
    fn zero_means_a_full_ring_and_the_last_write_can_be_denied() {
        let block = Block::z80(&Ldir, ENTRY).unwrap();
        assert_eq!(block.lengths(), 65536..=65536);
        assert_eq!(block.events().count(), 131072);
        assert_eq!(block.source_ranges().collect::<Vec<_>>(), [span(0, 65536)]);
        assert_eq!(block.step(65535).unwrap().write, Some(0));
        assert_eq!(block.step(65536), None);
        assert_eq!(block.exit(0), None);
        assert_eq!(block.exit(1), None);
        assert_eq!(
            block.exit(65536),
            Some(Exit::Z80 {
                hl: 0,
                de: Some(1),
                bc: 0
            })
        );
        let failure = block
            .verify_memory(&Policy {
                protected: &[span(0, 1)],
                ..all()
            })
            .unwrap_err();
        assert_eq!(failure.event.phase, Phase::Payload(65535));
        assert_eq!(
            failure.reason,
            Reason::Protected {
                region: 0,
                address: 0
            }
        );
        assert!(block.verify_memory(&all()).is_ok());
    }

    #[test]
    fn overlap_depends_on_order_and_an_operand_can_wrap() {
        let entry = Z80Entry { bc: 3, ..ENTRY };
        let forward = Block::z80(&Ldir, entry).unwrap();
        let dep = forward.first_dependency().unwrap();
        assert_eq!(
            (dep.writer.phase, dep.reader.phase),
            (Phase::Payload(0), Phase::Payload(1))
        );
        assert_eq!(dep.reader.access.bytes, span(1, 1));
        let backward = Block::z80(&Lddr, entry).unwrap();
        assert!(backward.overlaps());
        assert!(backward.first_dependency().is_none());
        assert_eq!(
            backward.source_ranges().collect::<Vec<_>>(),
            [span(0, 1), span(65534, 2)]
        );
        assert_eq!(
            backward.exit(3),
            Some(Exit::Z80 {
                hl: 65533,
                de: Some(65534),
                bc: 0
            })
        );
        let same = Block::z80(
            &Ldir,
            Z80Entry {
                de: Some(0),
                ..entry
            },
        )
        .unwrap();
        assert!(same.overlaps());
        assert!(same.first_dependency().is_none());
    }

    #[test]
    fn only_the_last_read_depends_on_the_first_write() {
        for (op, de) in [(Ldir, 0xffff), (Lddr, 1)] {
            let entry = Z80Entry {
                de: Some(de),
                ..ENTRY
            };
            let short = Block::z80(&op, Z80Entry { bc: 65535, ..entry }).unwrap();
            assert!(short.overlaps());
            assert_eq!(short.first_dependency(), None);
            let full = Block::z80(&op, entry).unwrap();
            let dep = full.first_dependency().unwrap();
            assert_eq!(dep.writer.phase, Phase::Payload(0));
            assert_eq!(dep.reader.phase, Phase::Payload(65535));
            assert_eq!(dep.writer.access.bytes, span(de.into(), 1));
            assert_eq!(dep.reader.access.bytes, dep.writer.access.bytes);
        }
    }

    #[test]
    fn a_search_can_stop_on_the_first_match_but_all_reads_require_permission() {
        let entry = Z80Entry { de: None, ..ENTRY };
        let scan = Block::z80(&Cpdr, entry).unwrap();
        assert_eq!(scan.lengths(), 1..=65536);
        assert_eq!(scan.step(0).unwrap().occurrence, Always);
        assert_eq!(scan.step(1).unwrap().occurrence, Conditional);
        assert!(scan.destination_ranges().next().is_none());
        assert!(!scan.overlaps());
        assert_eq!(
            scan.exit(1),
            Some(Exit::Z80 {
                hl: 65535,
                de: None,
                bc: 65535
            })
        );
        assert_eq!(scan.exit(65537), None);
        let failure = scan
            .verify_memory(&Policy {
                readable: &[span(0, 1)],
                ..Policy::default()
            })
            .unwrap_err();
        assert_eq!(failure.event.phase, Phase::Payload(1));
        assert_eq!(failure.event.occurrence, Conditional);
        assert_eq!(
            failure.reason,
            Reason::Outside {
                bytes: span(65535, 1)
            }
        );
        assert!(
            scan.verify_memory(&Policy {
                readable: &[span(0, 65536)],
                ..Policy::default()
            })
            .is_ok()
        );
        assert_eq!(Block::z80(&Ldir, entry), Err(Error::Unresolved));
        assert_eq!(Block::z80(&Inir, ENTRY), Err(Error::Unsupported));
        assert_eq!(Block::z80(&Ldi, ENTRY), Err(Error::Unsupported));
    }
}

#[cfg(feature = "w65c816")]
mod wdc {
    use super::*;
    use program_analysis::memory::block::W65Entry;
    use w65c816::{AddressingMode, CpuMode, decode_bytes};

    #[test]
    fn narrow_indices_revisit_the_same_page_before_full_c_expires() {
        let mode = CpuMode::NATIVE_M8_X8;
        let op = decode_bytes(&[0x54, 0x81, 0xff], mode.widths())
            .unwrap()
            .instruction;
        let entry = W65Entry {
            mode,
            c: 256,
            x: 255,
            y: 254,
        };
        let block = Block::w65c816(&op, entry).unwrap();
        assert_eq!(block.lengths(), 257..=257);
        assert_eq!(block.step(1).unwrap().read, 0xff0000);
        assert_eq!(block.step(2).unwrap().write, Some(0x810000));
        assert_eq!(block.step(0), block.step(256));
        assert_eq!(
            block.source_ranges().collect::<Vec<_>>(),
            [span(0xff0000, 256)]
        );
        assert_eq!(
            block.exit(257),
            Some(Exit::W65c816 {
                c: 65535,
                x: 0,
                y: 255,
                dbr: 0x81
            })
        );
        assert!(!block.overlaps());
        block
            .verify_memory(&Policy {
                readable: &[span(0xff0000, 255), span(0xff00ff, 1)],
                writable: &[span(0x810000, 256)],
                protected: &[span(0x810100, 1)],
            })
            .unwrap();
        assert_eq!(
            Block::w65c816(&op, W65Entry { x: 256, ..entry }),
            Err(Error::InvalidLayout)
        );
        let mut invalid = op;
        invalid.mode = AddressingMode::Absolute;
        assert_eq!(Block::w65c816(&invalid, entry), Err(Error::InvalidLayout));
    }

    #[test]
    fn backwards_move_never_borrows_from_the_bank() {
        let mode = CpuMode::NATIVE_M8_X16;
        let op = decode_bytes(&[0x44, 0, 0xff], mode.widths())
            .unwrap()
            .instruction;
        let entry = W65Entry {
            mode,
            c: 65535,
            x: 0,
            y: 1,
        };
        let block = Block::w65c816(&op, entry).unwrap();
        assert_eq!(block.step(1).unwrap().read, 0xffffff);
        assert_eq!(block.step(2).unwrap().write, Some(0xffff));
        assert_eq!(
            block.exit(65536),
            Some(Exit::W65c816 {
                c: 65535,
                x: 0,
                y: 1,
                dbr: 0
            })
        );
        let failure = block
            .verify_memory(&Policy {
                protected: &[span(2, 1)],
                ..all()
            })
            .unwrap_err();
        assert_eq!(failure.event.phase, Phase::Payload(65535));
    }
}

#[cfg(feature = "huc6280")]
mod hudson {
    use super::*;
    use program_analysis::memory::block::Saved::{A, X, Y};
    use typed_isa_core::AccessKind::{Read, Write};

    fn transfer(op: u8) -> Block {
        let ins = huc6280::decode_bytes(&[op, 0xff, 0xff, 1, 0, 3, 0]).unwrap();
        Block::huc6280(&ins, 0).unwrap()
    }

    #[test]
    fn third_byte_distinguishes_tii_from_tia_and_both_orders_of_alternation() {
        for (op, from, to) in [
            (0x73, [65535, 0, 1], [1, 2, 3]),
            (0xc3, [65535, 65534, 65533], [1, 0, 65535]),
            (0xd3, [65535, 0, 1], [1, 1, 1]),
            (0xe3, [65535, 0, 1], [1, 2, 1]),
            (0xf3, [65535, 0, 65535], [1, 2, 3]),
        ] {
            let b = transfer(op);
            let steps = [0, 1, 2].map(|i| b.step(i).unwrap());
            assert_eq!(steps.map(|x| x.read), from);
            assert_eq!(steps.map(|x| x.write.unwrap()), to);
            assert_eq!(b.exit(3), Some(Exit::HuC6280 { sp: 0 }));
        }
    }

    #[test]
    fn temporary_stack_wraps_and_is_checked_before_and_after_the_payload() {
        let b = transfer(0xd3);
        let visits: Vec<_> = b
            .events()
            .filter(|e| !matches!(e.phase, Phase::Payload(_)))
            .map(|e| (e.phase, e.access.kind, e.access.bytes.first()))
            .collect();
        assert_eq!(
            visits,
            [
                (Phase::Save(Y), Write, 0x2100),
                (Phase::Save(A), Write, 0x21ff),
                (Phase::Save(X), Write, 0x21fe),
                (Phase::Restore(X), Read, 0x21fe),
                (Phase::Restore(A), Read, 0x21ff),
                (Phase::Restore(Y), Read, 0x2100)
            ]
        );
        let failure = b
            .verify_memory(&Policy {
                protected: &[span(1, 1), span(0x21ff, 1)],
                ..all()
            })
            .unwrap_err();
        assert_eq!(failure.event.phase, Phase::Save(A));
        let failure = b
            .verify_memory(&Policy {
                readable: &[span(0, 2), span(65535, 1)],
                ..all()
            })
            .unwrap_err();
        assert_eq!(failure.event.phase, Phase::Restore(X));
        assert_eq!(
            Block::huc6280(&huc6280::decode_bytes(&[0xea]).unwrap(), 0),
            Err(Error::Unsupported)
        );
    }

    #[test]
    fn zero_length_repeats_and_an_overwritten_save_is_observable() {
        let ins = huc6280::decode_bytes(&[0xd3, 0, 0, 0xfe, 0x21, 0, 0]).unwrap();
        let b = Block::huc6280(&ins, 0).unwrap();
        assert_eq!(b.lengths(), 65536..=65536);
        assert_eq!(
            b.destination_ranges().collect::<Vec<_>>(),
            [span(0x21fe, 1)]
        );
        let ins = huc6280::decode_bytes(&[0xd3, 8, 0, 0xfe, 0x21, 1, 0]).unwrap();
        let b = Block::huc6280(&ins, 0).unwrap();
        let d = b.first_dependency().unwrap();
        assert_eq!(
            (d.writer.phase, d.reader.phase),
            (Phase::Payload(0), Phase::Restore(X))
        );
        let ins = huc6280::decode_bytes(&[0x73, 0xff, 0x21, 4, 0, 1, 0]).unwrap();
        let d = Block::huc6280(&ins, 0).unwrap().first_dependency().unwrap();
        assert_eq!(
            (d.writer.phase, d.reader.phase),
            (Phase::Save(A), Phase::Payload(0))
        );
    }
}

#[cfg(feature = "huc6280")]
#[path = "block_transfers/trace.rs"]
mod trace;
