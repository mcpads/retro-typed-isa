import AnalysisInputs

open AnalysisInputs

def main : IO Unit := do
  alternatives Choices.limit
  transfers
  lanes
  flow
  calls
  installation
  conditions
  armGuard
  compareFlags
  paths
  repeats
  SlotPaths.cases
  ArmCarry.cases
  GuardedPaths.cases
  nestedFrames
  repeatGraph
  mappedTransfers
  guardedImage
  stackStorage
  countedBranches
  entryChecks
  callCertificates
  graphCertificates
  guardCertificates
  armProducts
  Thumb.cases
  thumbClaims
  scratchSites
  AllegrexPaths.cases
  PsxDelay.cases
  GuardedRepeat.cases
  Segmented.cases
  PageMap.cases
  PageImage.cases
  PageTransfers.cases
  PageCertificates.cases
  SegmentStrings.cases
  StringPaths.cases
  StringFlags.cases
  DispatchPaths.cases
  StringCertificates.cases
  GuardedPages.cases
  V810Operands.cases
  TlcsOperands.cases
  MipsOperands.cases
  PowerOperands.cases
  I386Operands.cases
  SegmentImage.cases
  PowerGuards.cases
  WideBranches.cases
  I386Guards.cases
  NecGuards.cases
  V810Guards.cases
  TlcsGuards.cases
  GuardDomains.cases
