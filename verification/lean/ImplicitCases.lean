import EffectInputs.Implicit

open EffectInputs.Implicit

private def groups : List (String × IO Unit) := [
  ("w65c816", wdc), ("rp2a03", ricoh), ("huc6280", hudson), ("sm83", sharp),
  ("arm", arm), ("v810", v810), ("sh4", sh4),
  ("mips", mips *> pspSyscall *> pspFpu),
  ("powerpc", power *> powerCache),
  ("m68000", motorola), ("tlcs900h", toshiba),
  ("x86", intel *> repeats *> vshifts *> vstatus),
  ("z80", zilog), ("sh2", hitachi), ("psx", playstation)]

def main (args : List String) : IO Unit := do
  match args with
  | [] => groups.forM fun (_, run) => run
  | [name] =>
    let some run := groups.lookup name
      | throw <| IO.userError s!"Unknown group '{name}'. Choose from {groups.map Prod.fst}."
    run
  | _ => throw <| IO.userError "Expected at most one group."
