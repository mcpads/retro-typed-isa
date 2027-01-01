//! Intel 80386 Programmer's Reference Manual §§2.5, 5.1, 6.3.1.2,
//! 16.1 and 17. Opcode bytes and expected locations are fixed here
//! independently of the encoder and of the address resolver.
use i386::{
    AddressSize::{self, Bits16, Bits32},
    AnalysisPoint, CodeLocation, Flag, GeneralRegister as G, I386Code16 as C16, I386Code32 as C32,
    I386Profile, Instruction, InterruptState, Location as L, Register8 as B, Register16 as W,
    Register32 as D, decode_bytes,
};
use program_analysis::{
    AnalysisError, ByteSpan, RegisterAnalysis,
    alignment::Error as E,
    memory::{
        MemoryProfile, Policy, Reason, Violation,
        i386::{Segment, Segments},
    },
};
use typed_isa_core::{
    AccessKind::{self, Read, Write},
    AccessOccurrence,
};

const SELECTOR: u16 = 0x18;
const CS: u32 = 0x10_0000;
const DS: u32 = 0x20_0000;
const SS: u32 = 0x30_0000;
const ES: u32 = 0x40_0000;
const FS: u32 = 0x50_0000;
const GS: u32 = 0x60_0000;

fn map(stack: AddressSize) -> Segments {
    let seg = |base| Segment {
        base,
        limit: u32::MAX,
    };
    Segments {
        cs_selector: SELECTOR,
        stack_address_size: stack,
        cs: seg(CS),
        ds: seg(DS),
        ss: seg(SS),
        es: seg(ES),
        fs: seg(FS),
        gs: seg(GS),
    }
}

fn at(stack: AddressSize) -> AnalysisPoint {
    AnalysisPoint::new(
        CodeLocation::new(SELECTOR, 0x100),
        InterruptState::Disabled,
        stack,
    )
}

fn body<S: I386Profile>(rows: &[&[u8]]) -> Vec<(CodeLocation, Instruction)> {
    let mut offset = 0x100;
    rows.iter()
        .map(|bytes| {
            let location = CodeLocation::new(SELECTOR, offset);
            let item = decode_bytes(bytes, S::CODE_MODE).unwrap();
            assert_eq!(item.source_bytes(), *bytes);
            offset += bytes.len() as u32;
            (location, item.into_instruction())
        })
        .collect()
}

fn d(r: D) -> L {
    L::GeneralRegister(G::Doubleword(r))
}

fn analyze<S>(rows: &[&[u8]], stack: AddressSize, inputs: &[(D, u32)]) -> RegisterAnalysis<S>
where
    S: I386Profile + MemoryProfile<Location = L, AnalysisPoint = AnalysisPoint>,
{
    let mut track: Vec<_> = (0..8).map(|i| d(D::from_index(i).unwrap())).collect();
    track.push(L::Flag(Flag::Direction));
    let inputs: Vec<_> = inputs.iter().map(|&(r, n)| (d(r), n)).collect();
    RegisterAnalysis::analyze_with_inputs(&body::<S>(rows), at(stack), &track, &inputs).unwrap()
}

fn span(first: u32, width: u32) -> ByteSpan {
    ByteSpan::new(first, width).unwrap()
}

fn effects<S>(
    map: Segments,
    analysis: &RegisterAnalysis<S>,
    index: usize,
) -> Vec<(AccessKind, Result<ByteSpan, E>)>
where
    S: I386Profile + MemoryProfile<Location = L, AnalysisPoint = AnalysisPoint>,
{
    map.operands(analysis, index)
        .unwrap()
        .iter()
        .map(|op| (op.source.kind, op.bytes))
        .collect()
}

#[test]
fn address16_wraps_before_the_selected_segment_is_added() {
    // MOV AX,[BP+SI-16]. Low halves sum to 0x10014 before subtracting 16.
    for (prefix, base) in [
        (None, SS),
        (Some(0x26), ES),
        (Some(0x2e), CS),
        (Some(0x36), SS),
        (Some(0x3e), DS),
        (Some(0x64), FS),
        (Some(0x65), GS),
    ] {
        let mut bytes: Vec<_> = prefix.into_iter().collect();
        bytes.extend([0x8b, 0x42, 0xf0]);
        let inputs = [(D::Ebp, 0xabcd_fff8), (D::Esi, 0x1000_001c)];
        let graph = analyze::<C16>(&[&bytes], Bits32, &inputs);
        let generic = graph.memory_operands(0).unwrap();
        assert_eq!(generic.len(), 1);
        assert_eq!(generic[0].bytes, Err(E::Unresolved));
        assert_eq!(
            effects(map(Bits32), &graph, 0),
            [(Read, Ok(span(base + 4, 2)))]
        );
        let code32 = [vec![0x66, 0x67], bytes].concat();
        let other = analyze::<C32>(&[&code32], Bits16, &inputs);
        assert_eq!(
            effects(map(Bits16), &other, 0),
            [(Read, Ok(span(base + 4, 2)))]
        );
    }
}

#[test]
fn sib_base_not_index_chooses_default_segment_and_unaligned_writes_are_valid() {
    let g = analyze::<C32>(
        &[
            &[0x89, 0x54, 0x8d, 0xf9], // MOV [EBP+ECX*4-7],EDX
            &[0x64, 0x89, 0x54, 0x8d, 0xf9],
        ],
        Bits32,
        &[(D::Ebp, 0xffff_fffc), (D::Ecx, 5)],
    );
    assert_eq!(effects(map(Bits32), &g, 0), [(Write, Ok(span(SS + 9, 4)))]);
    assert_eq!(effects(map(Bits32), &g, 1), [(Write, Ok(span(FS + 9, 4)))]);
    // EBP is an index only. No-base SIB addressing defaults to DS.
    let indexed = analyze::<C16>(
        &[&[0x67, 0x8b, 0x04, 0xad, 0x14, 0, 0, 0]],
        Bits16,
        &[(D::Ebp, 5)],
    );
    assert_eq!(
        effects(map(Bits16), &indexed, 0),
        [(Read, Ok(span(DS + 40, 2)))]
    );
    let missing = analyze::<C32>(&[&[0x89, 0x54, 0x8d, 0xf9]], Bits32, &[(D::Ecx, 5)]);
    assert_eq!(
        effects(map(Bits32), &missing, 0),
        [(Write, Err(E::Unresolved))]
    );
}

#[test]
fn full_operand_and_full_fetch_must_fit_in_both_spaces() {
    let graph = analyze::<C16>(&[&[0xa1, 0xff, 0xff]], Bits16, &[]); // MOV AX,[ffffh]
    let mut m = map(Bits16);
    m.ds.limit = 0xffff;
    assert_eq!(effects(m, &graph, 0), [(Read, Err(E::Overflow))]);
    m.ds.limit = 0x10000;
    assert_eq!(effects(m, &graph, 0), [(Read, Ok(span(DS + 0xffff, 2)))]);
    let dword = analyze::<C32>(&[&[0xa1, 0xfc, 0xff, 0xff, 0xff]], Bits16, &[]);
    m.ds = Segment {
        base: 0,
        limit: u32::MAX,
    };
    assert_eq!(effects(m, &dword, 0), [(Read, Ok(span(u32::MAX - 3, 4)))]);
    m.ds.base = 1;
    assert_eq!(effects(m, &dword, 0), [(Read, Err(E::Overflow))]);
    let end = CodeLocation::new(SELECTOR, 0xffff);
    assert_eq!(m.instruction_bytes::<C16>(end, 1), Ok(span(CS + 0xffff, 1)));
    assert_eq!(m.instruction_bytes::<C16>(end, 2), Err(E::Overflow));
    assert_eq!(m.instruction_bytes::<C32>(end, 2), Ok(span(CS + 0xffff, 2)));
    assert_eq!(m.instruction_bytes::<C32>(end, 0), Err(E::InvalidLayout));
    m.cs.limit = 0x101;
    assert_eq!(m.validate(&graph), Err(E::Overflow));
    m.cs.limit = 0x102;
    m.validate(&graph).unwrap();
}

#[test]
fn ss_width_is_independent_of_the_operand_and_code_widths() {
    for size in [Bits16, Bits32] {
        let initial = 0x1234_0000;
        let stack = if size == Bits16 { 0 } else { 0x1233_0000 };
        for (push, pop, width) in [
            (&[0x50][..], &[0x59][..], 4),
            (&[0x66, 0x50], &[0x66, 0x59], 2),
        ] {
            let graph = analyze::<C32>(&[push, pop], size, &[(D::Esp, initial)]);
            let target = span(SS + stack + 0x10000 - width, width);
            assert_eq!(effects(map(size), &graph, 0), [(Write, Ok(target))]);
            assert_eq!(effects(map(size), &graph, 1), [(Read, Ok(target))]);
            let high = if size == Bits16 {
                0x1234_0000
            } else {
                0x1233_0000
            };
            assert_eq!(
                graph.after(0, &d(D::Esp)).unwrap().constant,
                Some(high + 0x10000 - width)
            );
            assert_eq!(graph.after(1, &d(D::Esp)).unwrap().constant, Some(initial));
        }
    }
    let pop = analyze::<C32>(&[&[0x5c], &[0x50]], Bits32, &[(D::Esp, 0x100)]);
    assert_eq!(
        effects(map(Bits32), &pop, 0),
        [(Read, Ok(span(SS + 0x100, 4)))]
    );
    assert_eq!(effects(map(Bits32), &pop, 1), [(Write, Err(E::Unresolved))]);
}

#[test]
fn nested_enter_and_leave_use_the_saved_frame_and_exclude_local_allocation() {
    // ENTER 8,35 pushes EBP, two parent dwords, then a copy of the
    // frame pointer. The eight bytes reserved for locals are not stores.
    let graph = analyze::<C32>(
        &[&[0xc8, 8, 0, 35], &[0xc9], &[0x50]],
        Bits32,
        &[(D::Ebp, 0x120), (D::Esp, 0x100)],
    );
    let m = map(Bits32);
    assert_eq!(
        effects(m, &graph, 0),
        [
            (Write, Ok(span(SS + 0xf0, 16))),
            (Read, Ok(span(SS + 0x118, 8)))
        ]
    );
    assert_eq!(graph.after(0, &d(D::Esp)).unwrap().constant, Some(0xe8));
    assert_eq!(graph.after(0, &d(D::Ebp)).unwrap().constant, Some(0xfc));
    assert_eq!(effects(m, &graph, 1), [(Read, Ok(span(SS + 0xfc, 4)))]);
    assert_eq!(graph.after(1, &d(D::Esp)).unwrap().constant, Some(0x100));
    assert_eq!(graph.after(1, &d(D::Ebp)).unwrap().constant, None);
    assert_eq!(effects(m, &graph, 2), [(Write, Ok(span(SS + 0xfc, 4)))]);
}

#[test]
fn multi_slot_wrap_and_post_increment_destinations_do_not_use_stale_sp() {
    // PUSHAD and POPAD use 32 bytes even when SS.B selects SP.
    let m = map(Bits16);
    for (initial, result) in [(0, Ok(span(SS + 0xffe0, 32))), (16, Err(E::Overflow))] {
        let g = analyze::<C32>(&[&[0x60], &[0x61]], Bits16, &[(D::Esp, initial)]);
        assert_eq!(effects(m, &g, 0), [(Write, result)]);
        assert_eq!(effects(m, &g, 1), [(Read, result)]);
        assert_eq!(g.after(1, &d(D::Esp)).unwrap().constant, Some(initial));
    }
    // POP [ESP] reads the stack before updating ESP. The destination
    // cannot be justified by simply reusing the stack read's address.
    let pop = analyze::<C32>(&[&[0x8f, 4, 0x24]], Bits32, &[(D::Esp, 0x80)]);
    assert_eq!(
        effects(map(Bits32), &pop, 0),
        [(Read, Ok(span(SS + 0x80, 4))), (Write, Err(E::Unsupported))]
    );
}

#[test]
fn xlat_uses_unsigned_al_and_the_selected_address_width() {
    let inputs = [(D::Ebx, 0xfffe), (D::Eax, 0xabcd_ff85)];
    let m = map(Bits16);
    let small = analyze::<C16>(&[&[0xd7], &[0xd7]], Bits16, &inputs);
    assert_eq!(effects(m, &small, 0), [(Read, Ok(span(DS + 0x83, 1)))]);
    assert_eq!(effects(m, &small, 1), [(Read, Err(E::Unresolved))]);
    let large = analyze::<C32>(&[&[0xd7]], Bits16, &inputs);
    assert_eq!(effects(m, &large, 0), [(Read, Ok(span(DS + 0x10083, 1)))]);
    let overrides = analyze::<C32>(&[&[0x65, 0x67, 0xd7]], Bits16, &inputs);
    assert_eq!(effects(m, &overrides, 0), [(Read, Ok(span(GS + 0x83, 1)))]);
}

#[test]
fn high_byte_and_word_updates_preserve_only_known_neighbor_bits() {
    let graph = analyze::<C32>(
        &[
            &[0x66, 0xbb, 0x40, 0x00], // MOV BX,40h
            &[0xb7, 0x12],             // MOV BH,12h
            &[0x43],                   // INC EBX
            &[0x83, 0xeb, 0xff],       // SUB EBX,-1
            &[0x83, 0xc3, 0xfe],       // ADD EBX,-2
            &[0x8d, 0x73, 4],          // LEA ESI,[EBX+4]
            &[0x8b, 0x06],             // MOV EAX,[ESI]
        ],
        Bits32,
        &[(D::Ebx, 0x0123_ffff)],
    );
    for (i, expected) in [
        0x0123_0040,
        0x0123_1240,
        0x0123_1241,
        0x0123_1242,
        0x0123_1240,
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(graph.after(i, &d(D::Ebx)).unwrap().constant, Some(expected));
    }
    assert!(effects(map(Bits32), &graph, 5).is_empty());
    assert_eq!(
        effects(map(Bits32), &graph, 6),
        [(Read, Ok(span(DS + 0x0123_1244, 4)))]
    );
    let unknown = analyze::<C32>(
        &[
            &[0x8a, 0x23], // MOV AH,[EBX]
            &[0x8b, 0x08], // MOV ECX,[EAX]
        ],
        Bits32,
        &[(D::Eax, 0x1234), (D::Ebx, 0x200)],
    );
    assert_eq!(
        effects(map(Bits32), &unknown, 1),
        [(Read, Err(E::Unresolved))]
    );

    let code = body::<C32>(&[&[0xb4, 0x56], &[0x90]]);
    let eax = d(D::Eax);
    let ax = L::GeneralRegister(G::Word(W::Ax));
    let ah = L::GeneralRegister(G::Byte(B::Ah));
    let locations = [eax, ax, ah];
    let run = |inputs: &[(L, u32)]| {
        RegisterAnalysis::<C32>::analyze_with_inputs(&code, at(Bits32), &locations, inputs)
    };
    for sub in [ax, ah] {
        assert!(matches!(
            run(&[(eax, 0), (sub, 1)]),
            Err(AnalysisError::Input(1))
        ));
    }
    let graph = run(&[(eax, 0x7654_3210)]).unwrap();
    assert_eq!(graph.after(0, &eax).unwrap().constant, Some(0x7654_5610));
    assert_eq!(graph.after(0, &ax).unwrap().constant, Some(0x5610));
    assert_eq!(graph.after(0, &ah).unwrap().constant, Some(0x56));
}

#[test]
fn bit_strings_select_the_signed_word_and_check_both_access_directions() {
    // BTS [EBX],ECX. A signed offset of -1 refers to bit 31 of the prior dword.
    let graph = analyze::<C32>(
        &[&[0x0f, 0xab, 0x0b]],
        Bits32,
        &[(D::Ebx, 0x100), (D::Ecx, u32::MAX)],
    );
    let target = span(DS + 0xfc, 4);
    let m = map(Bits32);
    assert_eq!(
        effects(m, &graph, 0),
        [(Read, Ok(target)), (Write, Ok(target))]
    );
    let allowed = [target];
    let mut policy = Policy {
        readable: &allowed,
        writable: &[],
        protected: &[],
    };
    assert_eq!(
        m.verify_memory(&graph, &policy),
        Err(Violation::Operand {
            input: 0,
            operand: 1,
            kind: Write,
            reason: Reason::Outside { bytes: target }
        })
    );
    policy.writable = &allowed;
    m.verify_memory(&graph, &policy).unwrap();
    let blocked = [span(DS + 0xff, 1)];
    policy.protected = &blocked;
    assert!(matches!(
        m.verify_memory(&graph, &policy),
        Err(Violation::Operand {
            input: 0,
            operand: 1,
            kind: Write,
            reason: Reason::Protected { address, .. }
        }) if address == target.last()
    ));
}

#[test]
fn strings_use_distinct_source_and_destination_and_repeat_is_not_one_byte() {
    let graph = analyze::<C32>(
        &[
            &[0xfc],       // CLD
            &[0x64, 0xa4], // MOVSB ES:[EDI],FS:[ESI]
            &[0xa4],       // MOVSB ES:[EDI],DS:[ESI]
            &[0xf3, 0xa4], // REP MOVSB
        ],
        Bits32,
        &[(D::Esi, 0x12), (D::Edi, 0x34)],
    );
    let m = map(Bits32);
    assert_eq!(
        effects(m, &graph, 1),
        [
            (Read, Ok(span(FS + 0x12, 1))),
            (Write, Ok(span(ES + 0x34, 1)))
        ]
    );
    assert_eq!(
        effects(m, &graph, 2),
        [
            (Read, Ok(span(DS + 0x13, 1))),
            (Write, Ok(span(ES + 0x35, 1)))
        ]
    );
    assert_eq!(
        effects(m, &graph, 3),
        [(Read, Err(E::Unsupported)), (Write, Err(E::Unsupported))]
    );
    let repeated = graph.memory_operands(3).unwrap();
    assert_eq!(repeated.len(), 2);
    assert!(
        repeated
            .iter()
            .all(|a| a.source.occurrence == AccessOccurrence::Conditional
                && a.bytes == Err(E::Unsupported))
    );
}

#[test]
fn ports_and_system_resources_remain_visible_outside_ordinary_memory() {
    for code in [
        &[0xe4, 0x80][..],   // IN AL,80h
        &[0xe6, 0x80],       // OUT 80h,AL
        &[0x0f, 0x20, 0xd8], // MOV EAX,CR3
        &[0x0f, 0x01, 0x00], // SGDT [EAX]
    ] {
        let g = analyze::<C32>(&[code], Bits32, &[(D::Eax, 0x60)]);
        let generic = g.memory_operands(0).unwrap();
        assert!(!generic.is_empty());
        assert!(generic.iter().all(|op| op.bytes == Err(E::Unsupported)));
        let all = Policy {
            readable: &[ByteSpan::ALL],
            writable: &[ByteSpan::ALL],
            protected: &[],
        };
        assert!(matches!(
            map(Bits32).verify_memory(&g, &all),
            Err(Violation::Operand {
                reason: Reason::Address(E::Unsupported),
                ..
            })
        ));
    }
}

#[test]
fn reachable_mapping_changes_invalidate_even_an_earlier_query() {
    for change in [
        &[0x8e, 0xd8][..],   // MOV DS,AX
        &[0x8e, 0xd0],       // MOV SS,AX
        &[0x0f, 0x22, 0xd8], // MOV CR3,EAX
        &[0x0f, 0x01, 0x10], // LGDT [EAX]
        &[0x62, 0x03],       // BOUND EAX,[EBX] may change CS through #BR
        &[0xf7, 0xf3],       // DIV EBX may enter #DE
        &[0xf7, 0xfb],       // IDIV EBX
        &[0xd4, 0x00],       // AAM with a zero divisor
    ] {
        let graph = analyze::<C32>(&[&[0x8b, 0x03], change], Bits32, &[(D::Ebx, 0x20)]);
        let m = map(Bits32);
        assert_eq!(m.validate(&graph), Err(E::Unsupported));
        assert_eq!(m.operands(&graph, 0), Err(E::Unsupported));
        assert_eq!(
            m.verify_memory(&graph, &Policy::default()),
            Err(Violation::Missing { input: 1 })
        );
    }
    let decimal = analyze::<C32>(&[&[0xd4, 10]], Bits32, &[]);
    map(Bits32).validate(&decimal).unwrap();
}

#[test]
fn selector_and_ss_descriptor_must_agree_even_without_any_data_access() {
    let graph = analyze::<C32>(&[&[0x90]], Bits16, &[]);
    let mut m = map(Bits16);
    assert!(m.operands(&graph, 0).unwrap().is_empty());
    assert_eq!(m.operands(&graph, 1), Err(E::Instruction));
    assert_eq!(map(Bits32).validate(&graph), Err(E::Instruction));
    m.cs_selector ^= 8;
    assert_eq!(m.validate(&graph), Err(E::Instruction));
    assert_eq!(
        m.instruction_bytes::<C32>(at(Bits16).location, 1),
        Err(E::Instruction)
    );
    assert_eq!(
        m.verify_memory(&graph, &Policy::default()),
        Err(Violation::Missing { input: 0 })
    );
}

#[path = "i386/guarded.rs"]
mod guarded;

#[test]
fn implicit_exchange_lock_and_conditional_arpl_store_are_not_dropped() {
    use AccessOccurrence::{Always, Conditional};
    let m = map(Bits32);
    let target = span(DS + 0x40, 2);
    let allowed = [span(DS, 0x100)];
    let protected = [span(target.last(), 1)];
    let policy = Policy {
        readable: &allowed,
        writable: &allowed,
        protected: &protected,
    };
    // ARPL word [EAX],CX. Unknown RPLs permit the write.
    let graph = analyze::<C32>(&[&[0x63, 8]], Bits32, &[(D::Eax, 0x40)]);
    let ops = m.operands(&graph, 0).unwrap();
    assert_eq!(ops.len(), 2);
    assert_eq!(
        (ops[0].bytes, ops[0].source.occurrence),
        (Ok(target), Always)
    );
    assert_eq!(
        (ops[1].bytes, ops[1].source.occurrence),
        (Ok(target), Conditional)
    );
    assert!(matches!(
        m.verify_memory(&graph, &policy),
        Err(Violation::Operand {
            input: 0,
            operand: 1,
            kind: Write,
            reason: Reason::Protected { address, .. }
        }) if address == target.last()
    ));
    // XCHG byte [EAX],CL has the same unsupported bus effect with or without F0.
    for ins in [&[0x86, 8][..], &[0xf0, 0x86, 8]] {
        let graph = analyze::<C32>(&[ins], Bits32, &[(D::Eax, 0x40)]);
        let byte = span(DS + 0x40, 1);
        assert_eq!(
            effects(m, &graph, 0),
            [
                (Write, Err(E::Unsupported)),
                (Read, Ok(byte)),
                (Write, Ok(byte))
            ]
        );
        assert!(m.verify_memory(&graph, &policy).is_err());
    }
}
