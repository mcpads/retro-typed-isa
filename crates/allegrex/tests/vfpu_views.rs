// PSPDEV VFPU instruction pseudocode: https://pspdev.github.io/vfpu-docs/
// The encoded size and register view are distinct. Registers 0, 4, 8
// lie in three different matrices. Compare the storage read or written,
// including the view used to interpret each seven-bit register number.
use allegrex::{
    Allegrex, AnalysisPoint, DestinationPrefixLane, DestinationPrefixState, DestinationSaturation,
    Location,
    VectorSize::{self, *},
    VfpuPrefixState, decode_word,
};
use typed_isa_core::{
    AccessKind::{Read, Write},
    AccessOccurrence::Always,
    StaticSemantics,
};

fn masks(word: u32, prefixes: VfpuPrefixState) -> [Option<(VectorSize, u8)>; 3] {
    let at = AnalysisPoint::new(0x0880_0000, prefixes);
    let i = decode_word(word, at.location).unwrap();
    let facts = Allegrex::semantics(&i, &at).unwrap();
    let mut out = [None; 3];
    for a in facts.location_accesses {
        let Location::VfpuVectorLane {
            register,
            size,
            component,
        } = a.location
        else {
            continue;
        };
        let slot = match (a.kind, register.index()) {
            (Read, 0) => 0,
            (Read, 4) => 1,
            (Write, 8) => 2,
            _ => panic!("unexpected access {a:?}"),
        };
        assert_eq!(a.occurrence, Always);
        let (view, mask) = out[slot].get_or_insert((size, 0));
        assert_eq!(*view, size);
        *mask |= 1 << component as u8;
    }
    out
}

#[test]
fn reductions_write_one_scalar_and_homogeneous_dot_uses_an_implicit_one() {
    for (word, src, target) in [
        (0x6484_8088, (Quad, 15), Some((Quad, 15))), // VDOT.Q
        (0x6704_0088, (Pair, 3), Some((Pair, 3))),   // VDET.P
        (0x6604_8088, (Quad, 7), Some((Quad, 15))),  // VHDP.Q
        (0xd046_8008, (Triple, 7), None),            // VFAD.T
        (0xd047_0088, (Pair, 3), None),              // VAVG.P
    ] {
        assert_eq!(
            masks(word, VfpuPrefixState::inactive()),
            [Some(src), target, Some((Single, 1))],
            "{word:08X}"
        );
    }
}

#[test]
fn scalar_sources_are_not_rows_or_columns() {
    let p = VfpuPrefixState::inactive();
    assert_eq!(
        masks(0x6504_8088, p),
        [Some((Quad, 15)), Some((Single, 1)), Some((Quad, 15))]
    ); // VSCL.Q
    assert_eq!(
        masks(0xf3a0_8008, p),
        [Some((Single, 1)), None, Some((Triple, 7))]
    ); // VROT.T
}

#[test]
fn conversions_and_saturated_complements_change_the_output_view() {
    for (word, src, dst) in [
        (0xd032_0088, (Pair, 3), (Single, 1)),  // VF2H.P
        (0xd033_0008, (Single, 1), (Pair, 3)),  // VH2F.S
        (0xd038_0008, (Single, 1), (Quad, 15)), // VUC2IFS.S
        (0xd039_0008, (Single, 1), (Quad, 15)), // VC2I.S
        (0xd03a_0088, (Pair, 3), (Quad, 15)),   // VUS2I.P
        (0xd03b_0008, (Single, 1), (Pair, 3)),  // VS2I.S
        (0xd03c_8088, (Quad, 15), (Single, 1)), // VI2UC.Q
        (0xd03d_8088, (Quad, 15), (Single, 1)), // VI2C.Q
        (0xd03e_8088, (Quad, 15), (Pair, 3)),   // VI2US.Q
        (0xd03f_0088, (Pair, 3), (Single, 1)),  // VI2S.P
        (0xd045_0088, (Pair, 3), (Quad, 15)),   // VSOCP.P
        (0xd059_8088, (Quad, 15), (Pair, 3)),   // VT4444.Q
        (0xd05a_8088, (Quad, 15), (Pair, 3)),   // VT5551.Q
        (0xd05b_8088, (Quad, 15), (Pair, 3)),   // VT5650.Q
    ] {
        assert_eq!(
            masks(word, VfpuPrefixState::inactive()),
            [Some(src), None, Some(dst)],
            "{word:08X}"
        );
    }
}

#[test]
fn destination_masks_apply_to_the_result_view() {
    let mut p = VfpuPrefixState::inactive();
    p.destination = DestinationPrefixState::Known([true, false, true, false].map(|mask| {
        DestinationPrefixLane {
            mask,
            saturation: DestinationSaturation::None,
        }
    }));
    assert_eq!(masks(0x6484_8088, p)[2], None); // masked VDOT.Q scalar
    assert_eq!(masks(0xd033_0088, p)[2], Some((Quad, 0b1010))); // VH2F.P
    assert_eq!(masks(0xd032_8088, p)[2], Some((Pair, 0b10))); // VF2H.Q
}
