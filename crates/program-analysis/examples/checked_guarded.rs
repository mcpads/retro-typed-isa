//! Match conditional effects against independent RAM permissions.
//! The consumer owns the memory layout and the IRQ entry assumptions.
use arm7tdmi::{AnalysisPoint, Arm7TdmiArm, Location, ProcessorMode, Register, decode_arm_bytes};
use program_analysis::{ByteSpan, RegisterAnalysis, memory::Policy};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let entry = AnalysisPoint::arm(0x0300_0000, ProcessorMode::Irq);
    let base = 0x0200_0000;
    let reg = |n| Location::Register(entry.register_location(Register::new(n).unwrap()));
    // CMP r0,#0 / STRNE r2,[r1],#4 / LDR r3,[r1]
    let code = [0xe350_0000_u32, 0x1481_2004, 0xe591_3000]
        .into_iter()
        .enumerate()
        .map(|(i, word)| {
            (
                entry.location + i as u32 * 4,
                decode_arm_bytes(&word.to_le_bytes()).unwrap(),
            )
        })
        .collect::<Vec<_>>();
    let first = [ByteSpan::new(base, 4).unwrap()];
    let only_first = Policy {
        readable: &first,
        writable: &first,
        protected: &[],
    };

    for zero in [true, false] {
        let mut inputs = vec![(reg(1), base)];
        if zero {
            inputs.push((reg(0), 0));
        }
        let facts = RegisterAnalysis::<Arm7TdmiArm>::analyze_with_inputs(
            &code,
            entry,
            &[reg(0), reg(1)],
            &inputs,
        )?;
        let paths = facts.guarded();
        if zero {
            assert_eq!(paths.executes(1), Some(false));
            assert_eq!(paths.values_before(2, &reg(1)), Some(vec![base]));
            paths.verify_memory(&only_first)?;
            paths.certificate().check(&facts, &only_first)?;
        } else {
            // Unknown R0 makes the second load address possible. Even
            // with both loads permitted, the conditional store needs a grant.
            assert_eq!(paths.values_before(2, &reg(1)), Some(vec![base, base + 4]));
            assert!(paths.verify_memory(&only_first).is_err());
            let both = [ByteSpan::new(base, 8).unwrap()];
            let allowed = Policy {
                readable: &both,
                ..only_first
            };
            let certificate = paths.certificate();
            certificate.check(&facts, &allowed)?;
            assert!(certificate.check(&facts, &only_first).is_err());
            assert!(
                paths
                    .verify_memory(&Policy {
                        protected: &first,
                        ..allowed
                    })
                    .is_err()
            );
        }
    }
    Ok(())
}
