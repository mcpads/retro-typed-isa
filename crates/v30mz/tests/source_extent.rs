//! NEC 16-Bit V Series BR, CALL and BRK, pp. 41–44 and 49–51.
//! The next PC follows the entire source instruction. NEC V30MZ hardware
//! manual p. 15 allows up to seven prefixes, including duplicates.
use typed_isa_core::{
    ControlAction, ControlBoundary, ControlTarget, InlineEncode, StaticSemantics, TypedIsa,
};
use v30::{AnalysisPoint, CodeLocation, InterruptState, V30};
use v30mz::V30Mz;

fn point(off: u16) -> AnalysisPoint {
    AnalysisPoint::new(CodeLocation { seg: 0x2000, off }, InterruptState::Enabled)
}

#[test]
fn a_displacement_byte_belongs_to_the_source_even_when_zero() {
    // FF /2, mod=01 uses the signed byte at offset two. A fourth byte
    // starts the next instruction. Only the first three bytes are consumed.
    macro_rules! check {
        ($cpu:ty) => {{
            let bytes = [0xff, 0x57, 0x00, 0x90];
            let at = point(0x100);
            let (decoded, f) = <$cpu>::decode_with_semantics(&bytes, &at).unwrap();
            assert_eq!(decoded.source().as_slice(), &bytes[..3]);
            let ControlAction::LinkedTransfer { return_site, .. } = f.control_flow.action else {
                panic!("near call through [BX+disp8]")
            };
            assert_eq!(return_site, point(0x103));
            // The generated program must still be canonical.
            let encoded = <$cpu>::encode_one(decoded.instruction(), &at.location).unwrap();
            assert_eq!(encoded.as_slice(), [0xff, 0x17]);
            let mut exact = [0; 2];
            <$cpu>::encode_into(decoded.instruction(), &at.location, &mut exact).unwrap();
            assert_eq!(exact, [0xff, 0x17]);
        }};
    }
    check!(V30);
    check!(V30Mz);
}

#[test]
fn all_displacement_widths_locate_the_following_instruction() {
    // Register-indirect mod=01 and mod=10 encode an explicit displacement.
    // Check MOV r16,mem16 for every base. The signed byte endpoint values
    // also have shorter canonical encodings in the mod=10 cases.
    for base in 0..8 {
        for d in [0, 127, -128, 128, -129, i16::MAX] {
            let [lo, hi] = d.to_le_bytes();
            let bytes = [0x8b, 0x80 + base, lo, hi, 0x90];
            let (_, v) = V30::decode_with_semantics(&bytes, &point(0x1234)).unwrap();
            let (_, m) = V30Mz::decode_with_semantics(&bytes, &point(0x1234)).unwrap();
            for f in [v, m] {
                assert_eq!(f.control_flow.fallthrough, Some(point(0x1238)));
            }
        }
        let bytes = [0x8b, 0x40 + base, 0, 0x90];
        let (_, v) = V30::decode_with_semantics(&bytes, &point(0xfffd)).unwrap();
        let (_, m) = V30Mz::decode_with_semantics(&bytes, &point(0xfffd)).unwrap();
        for f in [v, m] {
            assert_eq!(f.control_flow.fallthrough, Some(point(0)));
        }
    }
}

#[test]
fn redundant_prefixes_count_toward_the_mz_pc_even_for_a_disabled_coprocessor() {
    for n in 1..=7 {
        let mut bytes = vec![0x36; n];
        bytes.extend([0xd8, 0x47, 0, 0x90]);
        let (d, f) = V30Mz::decode_with_semantics(&bytes, &point(0x100)).unwrap();
        assert_eq!(d.source().as_slice(), &bytes[..n + 3]);
        assert_eq!(f.control_flow.fallthrough, Some(point(0x103 + n as u16)));
        assert!(f.location_accesses.is_empty());
    }
}

#[test]
fn relative_targets_return_addresses_and_trap_resumption_use_the_source_end() {
    // Two BUSLOCK prefixes consume two bytes even when they have no effect.
    let at = point(0x200);
    let (_, f) = V30Mz::decode_with_semantics(&[0xf0, 0xf0, 0xe8, 0xfe, 0xff], &at).unwrap();
    let ControlAction::LinkedTransfer {
        target,
        return_site,
    } = f.control_flow.action
    else {
        panic!("relative call")
    };
    assert_eq!(target, ControlTarget::Direct(point(0x203)));
    assert_eq!(return_site, point(0x205));
    let (_, f) = V30Mz::decode_with_semantics(&[0xf0, 0xf0, 0xcd, 0x10], &at).unwrap();
    let ControlAction::Boundary(ControlBoundary::Trap { resume, .. }) = f.control_flow.action
    else {
        panic!("software interrupt")
    };
    assert_eq!(resume, Some(point(0x204)));
}

#[test]
fn source_analysis_retains_the_mz_decoder_boundary() {
    use typed_isa_core::SourceSemanticsError::Decode;
    let at = point(0x400);
    for b in [
        &[][..],
        &[0x8b, 0x80],
        &[0x0f, 0xff, 2],
        &[0x64, 0xa6],
        &[0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0x90],
    ] {
        let expected = V30Mz::decode_one(b, &at.location).unwrap_err();
        assert_eq!(V30Mz::decode_with_semantics(b, &at), Err(Decode(expected)));
    }
    let b = [0x8b, 0x47, 0];
    assert!(matches!(
        v30::verify_placed_program(&b, at.location),
        Err(v30::ProgramVerificationError::NonCanonicalEncoding { .. })
    ));
    assert!(matches!(
        v30mz::verify_placed_program(&b, at.location),
        Err(v30mz::ProgramVerificationError::NonCanonicalEncoding { .. })
    ));
}

#[test]
fn masked_prepare_uses_the_source_pc_and_the_mz_frame() {
    use typed_isa_core::AccessKind::Write;
    use v30::Location::Memory;
    let at = point(0x100);
    let (_, f) = V30Mz::decode_with_semantics(&[0xf0, 0xf0, 0xc8, 0, 0, 0x21], &at).unwrap();
    assert_eq!(f.control_flow.fallthrough, Some(point(0x106)));
    let saved = f
        .location_accesses
        .iter()
        .filter_map(|a| match a.location {
            Memory(m) if a.kind == Write => Some(m.byte_len),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(saved, [4]);
}

#[test]
fn decoded_fallthrough_reaches_the_next_source_instruction() {
    use typed_isa_core::{Destination, EdgeKind, SequenceAnalysis};
    let code = [0x8b, 0x47, 0, 0x90];
    let seq = SequenceAnalysis::try_analyze(
        [(point(0x100), &code[..]), (point(0x103), &code[3..])],
        |bytes, at| V30::decode_with_semantics(bytes, at).map(|(_, facts)| facts),
        |_| false,
        V30::invalidates_fallthrough_profile,
    )
    .unwrap();
    assert!(seq.edges().iter().any(|e| e.source == 0
        && e.kind == EdgeKind::Fallthrough
        && e.destination == Destination::Internal(1)));
}
