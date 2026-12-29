//! A nested Z80 call. Check both listings before comparing the peak with
//! a caller-supplied stack allocation.
use program_analysis::frames::{Call, Contract, verify_calls, z80::certify};
use z80::{
    Instruction as I,
    StackRegister::{Bc, De},
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let spec = Contract {
        alignment: 1,
        preserves: &[],
        returns: (),
        calls: &[],
    };
    let sub = certify(
        &[
            (0x2000, I::Push(De)),
            (0x2001, I::Pop(De)),
            (0x2002, I::Ret),
        ],
        0x2000,
        &spec,
    )?;
    let main = certify(
        &[
            (0x1000, I::Push(Bc)),
            (0x1001, I::Call(0x2000)),
            (0x1004, I::Pop(Bc)),
            (0x1005, I::Ret),
        ],
        0x1000,
        &Contract {
            calls: &[Call {
                input: 1,
                target: 0x2000,
                preserves: &[],
                returns: (),
            }],
            ..spec
        },
    )?;
    assert_eq!(main.local().peak, 4);
    let routines = [main, sub];
    let certificate = verify_calls(&routines)?.certificate();
    // Reconstruct a trusted bound from the original bodies and proposed peaks.
    let bounds = certificate.check(&routines)?;
    // The caller's BC, the callee's two-byte return PC, then DE.
    assert_eq!(bounds.peak(0), Some(6));
    let chain = bounds.chain(0).unwrap();
    assert_eq!((chain[0].input, chain[0].record), (1, 2));
    Ok(())
}
