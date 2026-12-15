//! Check a little-endian Allegrex call site for a table of 12-byte rows.
//! A0 holds the start offset, A1 the row count. The callee expects an
//! exclusive end offset in A1. The caller supplies the table layout.
use allegrex::{
    Allegrex, AnalysisPoint, GeneralRegister as R, Instruction,
    Location::{GeneralRegister as G, SpecialRegister as S},
    SpecialRegister::{Hi, Lo},
    VfpuPrefixState, decode_word,
};
use program_analysis::{ByteSpan, Definition, RegisterAnalysis};

fn check(words: [u32; 5], start: u32, rows: u32) -> Result<u32, &'static str> {
    let table = ByteSpan::indexed(start, 0..=rows.checked_sub(1).ok_or("empty table")?, 12, 12)
        .ok_or("table wraps")?;
    let end = table.last().checked_add(1).ok_or("end offset wraps")?;
    let mut code = Vec::new();
    for (index, word) in words.into_iter().enumerate() {
        let pc = 0x1200 + index as u32 * 4;
        code.push((pc, decode_word(word, pc).map_err(|_| "bad instruction")?));
    }
    if !matches!(
        code[3].1,
        Instruction::Jump {
            link: true,
            target: 0x4000
        }
    ) {
        return Err("wrong call");
    }
    let entry = AnalysisPoint::new(code[0].0, VfpuPrefixState::unknown());
    let arg = G(R::A1);
    let regs = [G(R::A0), arg, G(R::T0), G(R::T1), S(Lo), S(Hi)];
    let inputs = [(G(R::A0), start), (arg, rows)];
    let facts = RegisterAnalysis::<Allegrex>::analyze_with_inputs(&code, entry, &regs, &inputs)
        .map_err(|_| "invalid transfer")?;
    // Query graph positions only after checking the correspondence with
    // our five instructions, including the slot owned by this call.
    let graph = facts.graph();
    let linear = (0..4).all(|i| {
        graph.input_index(i) == Some(i)
            && graph.successors(i) == Some(&[i + 1][..])
            && graph.external_successors(i) == Some(&[][..])
    });
    if !linear || graph.input_index(4) != Some(4) || graph.slot_owner(4) != Some(3) {
        return Err("unexpected call path");
    }
    if facts.after(1, &S(Hi)).and_then(|v| v.constant) != Some(0)
        || facts.uses(Definition::Write(1), &S(Lo)) != Some(vec![2])
    {
        return Err("missing or oversized product");
    }
    if facts.after(4, &arg).and_then(|v| v.constant) != Some(end) {
        return Err("wrong end offset after the slot");
    }
    Ok(end)
}

fn main() {
    // ORI t0,zero,12 / MULTU a1,t0 / MFLO t1 / JAL 0x4000 / ADDU a1,a0,t1
    let words = [
        0x3408_000c,
        0x00a8_0019,
        0x0000_4812,
        0x0c00_1000,
        0x0089_2821,
    ];
    for rows in [1, 3, 20] {
        let end = check(words, 32, rows).unwrap();
        println!("{rows} rows from offset 32 end at {end} (exclusive).");
    }
    for (i, change) in [(0, 4), (2, 2), (3, 1), (4, 2)] {
        let mut altered = words;
        altered[i] ^= change;
        let error = check(altered, 32, 3).expect_err("accepted a broken call");
        println!("Word {i} XOR {change:#x} rejected because {error}.");
    }
    assert!(check(words, 32, 0).is_err());
    assert!(check(words, u32::MAX - 11, 1).is_err());
}
