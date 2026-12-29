//! Insert one register operation around a PS1 unaligned copy. The owner
//! grants a new v0 result, an entry condition and exact image boundaries.
use program_analysis::{
    ByteSpan, RegisterAnalysis,
    guarded::ScratchError,
    memory::{AllowedExit::External, ExitSite, Image, ImageContract, ImageEntry, Policy},
};
use psx_r3000a::{Instruction, Location::Gpr, PsxR3000A, Register as R, decode_word, encode_word};

const PC: u32 = 0x8001_0000;

fn placed(words: &[u32]) -> Vec<(u32, Instruction)> {
    (PC..)
        .step_by(4)
        .zip(words)
        .map(|(pc, &w)| (pc, decode_word(w, pc).unwrap()))
        .collect()
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut words = vec![
        0x88a8_0003, // LWL t0,3(a1)
        0x98a8_0000, // LWR t0,0(a1)
        0,           // Leave time for the merged result.
        0x1080_0002, // BEQ a0,zero,done
        0,           // Mandatory branch slot.
        0xacc8_0000, // SW t0,0(a2)
        0,           // done
    ];
    let regs = [R::A0, R::A1, R::A2, R::T0].map(Gpr);
    let base = RegisterAnalysis::<PsxR3000A>::analyze(&placed(&words), PC, &regs)?;
    let set_result = Instruction::Ori {
        rt: R::V0,
        rs: R::ZERO,
        immediate: 3,
    };
    let check = |i| {
        base.verify_scratch_before(
            i,
            std::slice::from_ref(&set_result),
            &[Gpr(R::V0)],
            |_, _| true,
        )
    };
    assert!(matches!(
        check(1),
        Err(ScratchError::Pending { producer: 0, .. })
    ));
    assert!(matches!(
        check(2),
        Err(ScratchError::Pending { producer: 1, .. })
    ));
    check(3)?;
    // The branch and its target both move by four. Decode the finished
    // words at their final addresses and check the exact continuation.
    words.insert(3, encode_word(&set_result, PC + 12)?);
    let code = placed(&words);
    let image = Image::<PsxR3000A>::new(&code).prepare()?;
    let contract = ImageContract {
        exits: &[(
            ExitSite {
                entry: 0,
                input: 7,
                slot_owner: None,
            },
            External(PC + 32),
        )],
        old_reads: &[],
    };
    for copy in [0, 1] {
        let entry = ImageEntry {
            point: PC,
            locations: &regs,
            inputs: &[
                (Gpr(R::A0), copy),
                (Gpr(R::A1), 0x1001),
                (Gpr(R::A2), 0x2000),
            ],
        };
        let writes = [ByteSpan::new(0x2000, 4).unwrap()];
        let policy = Policy {
            readable: &[ByteSpan::new(0x1001, 4).unwrap()],
            writable: if copy == 1 { &writes } else { &[] },
            protected: &[],
        };
        let entries = [entry];
        let result = image.verify_guarded_complete(&entries, &policy, &contract)?;
        let analysis = result.analyses()[0].guarded();
        assert_eq!(analysis.branch_taken(4), Some(copy == 0));
        let certs = [analysis.certificate()];
        image.check_certified_complete(&entries, &certs, &policy, &contract)?;
        let deny = Policy {
            protected: &[ByteSpan::new(0x2003, 1).unwrap()],
            ..policy
        };
        assert_eq!(
            image
                .check_certified_complete(&entries, &certs, &deny, &contract)
                .is_ok(),
            copy == 0
        );
    }
    Ok(())
}
