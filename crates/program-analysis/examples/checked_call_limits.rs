// Two calls to one external routine suspend different numbers of bytes.
// A single assumption must cover both calls, including their descendants.

use program_analysis::calls::{
    Contract, Function,
    limits::{Boundary::External, LimitError},
    storage::{PlacementError, StackPlacement, StackTarget},
    verify_psx,
};
use program_analysis::{ByteSpan, memory::StorageWindow};
use psx_r3000a::decode_word;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let words = [
        0x27bd_fff8,
        0xafbf_0004, // reserve 8 bytes and save ra
        0x0c00_0100,
        0, // JAL 400h / NOP
        0x0c00_0100,
        0x27bd_fff8, // JAL 400h / reserve 8 more in the slot
        0x27bd_0008,
        0x8fbf_0004, // release 8 and restore ra
        0x27bd_0008,
        0x03e0_0008,
        0, // release 8 / JR ra / NOP
    ];
    let body = words
        .into_iter()
        .enumerate()
        .map(|(i, word)| {
            let pc = 4 * i as u32;
            Ok((pc, decode_word(word, pc)?))
        })
        .collect::<Result<Vec<_>, psx_r3000a::DecodeError>>()?;
    let proof = verify_psx(
        &[
            Function::new(0, &body, Contract::default()),
            Function::external(0x400, Contract::default()),
        ],
        8,
        |_| false,
    )?;
    let budget = [(External(0x400), 24)];
    let bound = proof.verify_stack_limit(0, 40, &budget)?;
    assert_eq!(proof.stack(0).unwrap().bound(), None);
    assert_eq!(bound.peak(), 40);
    assert_eq!(bound.chain()[0].site, 16);
    let proposed = bound.certificate();
    proposed.check(&proof, 0, 40, &budget)?;
    assert_eq!(
        proposed.check(&proof, 0, 39, &budget),
        Err(LimitError::Exceeded {
            peak: 40,
            limit: 39
        })
    );
    let frame = ByteSpan::new(0x1fd8, 40).unwrap();
    let place = |stack_base| {
        let placement = StackPlacement {
            sp: 0x2000,
            allocation: frame,
            windows: &[
                StorageWindow {
                    logical: ByteSpan::new(0, 44).unwrap(),
                    space: 0,
                    offset: 0,
                },
                StorageWindow {
                    logical: frame,
                    space: 0,
                    offset: stack_base,
                },
            ],
            protected: &[],
        };
        proof.verify_stack_storage(0, 40, &budget, placement)
    };
    assert_eq!(place(0x1fd8)?.private, Some(frame));
    // An otherwise valid window mirrors the final byte of the NOP.
    assert!(matches!(
        place(43),
        Err(PlacementError::Alias {
            address: 0x1fd8,
            other: 43,
            target: StackTarget::Instruction(40),
        })
    ));
    println!(
        "The second call holds 16 bytes. Allow 40 in total if the external call uses at most 24."
    );
    Ok(())
}
