import EffectInputs

open EffectInputs

def main : IO Unit := do
  tlcs
  prepare
  wdc
  conversions
  superhEffects
  sh2Slots
  Movem.cases
  multiple
  interrupts
  vfpu
  registerWords
