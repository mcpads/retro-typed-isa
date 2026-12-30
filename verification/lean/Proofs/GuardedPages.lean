import Proofs.PageTransfers

/-! Correlated HuC6280 certificates. Hudson Hardware Manual §§2.1–2.2,
Software Manual instructions BCS, BEQ, BNE, LDA, LDX, TXS, TAM, STA
and the five block operations. Flags are encoded as NZCV. The logical
placements and the set of control edges are supplied by the caller.

The concrete machine uses a single register tuple at each step. A
block keeps S, MPRs and NZCV. Its A, X and Y outputs are unconstrained
because the temporary saves need not have survived the payload. -/
namespace GuardedPages
open PageMap PageImage PageTransfers

structure State (α : Type) where
  flags : Nat
  a : α
  x : α
  y : α
  sp : α
  pages : Vector α 8
  deriving DecidableEq

abbrev Row := State (Option Bank)
abbrev CPU := State Bank
def State.reg (r : State α) (j : Page) := r.pages[j]

def fits (x : Option Bank) (v : Bank) : Prop := ∀ b, x = some b → v = b

def Holds (r : Row) (s : CPU) :=
  r.flags = s.flags ∧ fits r.a s.a ∧ fits r.x s.x ∧ fits r.y s.y ∧ fits r.sp s.sp ∧
    ∀ j, fits (r.reg j) (s.reg j)

-- One target must cover the entire successor, including its flag key.
def covers (target source : Row) :=
  let cell (t u : Option Bank) := t.isNone || t == u
  target.flags == source.flags && cell target.a source.a && cell target.x source.x &&
  cell target.y source.y && cell target.sp source.sp &&
  (List.finRange 8).all fun j => cell (target.reg j) (source.reg j)

theorem widen {r t : Row} {s : CPU} (h : covers t r = true) (mem : Holds r s) :
    Holds t s := by
  have extend {a b : Option Bank} {v : Bank} (h : a = none ∨ a = b)
      (member : fits b v) : fits a v := by
    rcases h with rfl | rfl
    · simp [fits]
    · exact member
  simp [covers,List.all_eq_true] at h
  obtain ⟨⟨⟨⟨⟨f,a⟩,x⟩,y⟩,sp⟩,mpr⟩ := h
  obtain ⟨fl,ma,mx,my,ms,mm⟩ := mem
  exact ⟨f.trans fl,extend a ma,extend x mx,extend y my,extend sp ms,
    fun j => extend (mpr j) (mm j)⟩

inductive Op where
  | keep
  | lda (a : Bank)
  | ldx (x : Bank)
  | txs
  | mapA (mask : Nat)
  | transfer (c : Copy)
  | store (addr : Nat)
  | finalLoad (addr : Nat)

private def nz (f : Nat) (v : Bank) :=
  f % 4 + if v.val = 0 then 4 else if 128 ≤ v.val then 8 else 0

def post (op : Op) (r : Row) : Row :=
  match op with
  | .lda v => {r with a := some v, flags := nz r.flags v}
  | .ldx v => {r with x := some v, flags := nz r.flags v}
  | .txs => {r with sp := r.x}
  | .mapA mask => {r with pages := Vector.ofFn (tam r.reg mask r.a)}
  | .transfer _ => {r with a := none,x := none,y := none}
  | _ => r

-- The memory load in this profile is always terminal. Only its fetch
-- bytes and data address are observed. No postcondition is used.
private def written (s : CPU) (v : Bank) :=
  8 * (v.val / 128) + (if v.val = 0 then 4 else 0) + s.flags % 4

def run (op : Op) (s : CPU) (pulled : Bank × Bank × Bank) : CPU :=
  match op with
  | .lda v => {s with a := v, flags := written s v}
  | .ldx v => {s with x := v, flags := written s v}
  | .txs => {s with sp := s.x}
  | .mapA mask => {s with pages := Vector.ofFn (fun j =>
        if mask.testBit j.val then s.a else s.reg j)}
  | .transfer _ => {s with x := pulled.1,a := pulled.2.1,y := pulled.2.2}
  | _ => s

theorem effect {r : Row} {s : CPU} (h : Holds r s) (op : Op) (bytes : Bank × Bank × Bank) :
    Holds (post op r) (run op s bytes) := by
  have status (v : Bank) : nz r.flags v = written s v := by
    unfold nz written
    rw [h.1]
    repeat' first | split | omega
  obtain ⟨fl,a,x,y,sp,bank⟩ := h
  cases op <;> simp only [post,run,Holds,State.reg] <;>
    try exact ⟨fl,a,x,y,sp,bank⟩
  · exact ⟨status _,by simp [fits],x,y,sp,bank⟩
  · exact ⟨status _,a,by simp [fits],y,sp,bank⟩
  · exact ⟨fl,a,x,y,x,bank⟩
  · refine ⟨fl,a,x,y,sp,fun j => ?_⟩
    simp only [Fin.getElem_fin,Vector.getElem_ofFn,tam,State.reg]
    split
    · exact a
    · exact bank j
  · exact ⟨fl,by simp [fits],by simp [fits],by simp [fits],sp,bank⟩

structure Node (n : Nat) where
  fetch : List Nat
  op : Op
  next : Nat → Option (Fin n)

structure Program (n : Nat) where
  entry : Fin n
  seed : Row
  node : Fin n → Node n
  reserved : List Nat

variable {n : Nat}
abbrev Certificate (n : Nat) := Fin n → List Row

def Program.image (g : Program n) : Image :=
  ⟨g.seed.reg,(List.finRange n).flatMap fun i => (g.node i).fetch,g.reserved⟩

def Node.dest (k : Node n) (f : Nat) : Option (Fin n) :=
  match k.op with
  | .finalLoad _ => none
  | _ => k.next f

-- Every initial flag combination is possible. An abstract transfer
-- must be included in one successor row at its actual destination.
def closed (g : Program n) (d : Certificate n) : Bool :=
  ((List.range 16).all fun f => (d g.entry).any (covers · {g.seed with flags := f})) &&
  (List.finRange n).all fun i => decide (d i).Nodup &&
    (d i).all fun r => decide (r.flags < 16) &&
      match (g.node i).dest r.flags with
      | none => true
      | some j => (d j).any (covers · (post (g.node i).op r))

theorem shape {g : Program n} {d : Certificate n} (valid : closed g d = true) (i : Fin n) :
    (d i).Nodup ∧ ∀ r ∈ d i, r.flags < 16 := by
  simp only [closed,Bool.and_eq_true,List.all_eq_true,decide_eq_true_eq,
    List.mem_finRange,forall_const] at valid
  exact ⟨(valid.2 i).1,fun r hr => ((valid.2 i).2 r hr).1⟩

inductive Arrives (g : Program n) : Fin n → CPU → Prop where
  | entry {s : CPU} : s.flags < 16 → Holds {g.seed with flags := s.flags} s →
      Arrives g g.entry s
  | step {i j : Fin n} {s : CPU} : Arrives g i s →
      (g.node i).dest s.flags = some j → (pulled : Bank × Bank × Bank) →
      Arrives g j (run (g.node i).op s pulled)

theorem represented {g : Program n} {d : Certificate n} {i : Fin n} {s : CPU}
    (valid : closed g d = true) (path : Arrives g i s) : ∃ r ∈ d i, Holds r s := by
  simp only [closed,Bool.and_eq_true,List.all_eq_true,List.mem_range,List.any_eq_true,
    List.mem_finRange,forall_const] at valid
  induction path with
  | entry bound state =>
    obtain ⟨r,hr,h⟩ := valid.1 _ bound
    exact ⟨r,hr,widen h state⟩
  | @step i j s _ edge vals ih =>
    obtain ⟨r,hr,h⟩ := ih
    have out := ((valid.2 i).2 _ hr).2
    rw [h.1,edge] at out
    obtain ⟨t,ht,cover⟩ := List.any_eq_true.mp out
    exact ⟨t,ht,widen cover (effect h _ vals)⟩

def operands (op : Op) (r : Row) : Option (List (Nat × Access)) :=
  match op with
  | .transfer c => r.sp.map fun sp => events c [sp.val]
  | .store x => some [(0,⟨x,true⟩)]
  | .finalLoad x => some [(0,⟨x,false⟩)]
  | _ => some []

def traffic (op : Op) (s : CPU) (t x : Nat) (w : Bool) : Prop :=
  match op with
  | .transfer c => During c s.sp.val t x w
  | .store a => t = 0 ∧ x = a ∧ w = true
  | .finalLoad a => t = 0 ∧ x = a ∧ w = false
  | _ => False

theorem occurs {r : Row} {s : CPU} {op : Op} {es : List (Nat × Access)}
    (h : Holds r s) (known : operands op r = some es) (t x : Nat) (w : Bool) :
    (t,⟨x,w⟩) ∈ es ↔ traffic op s t x w := by
  cases op <;> simp only [operands,Option.some.injEq,Option.map_eq_some_iff] at known
  case transfer c =>
    obtain ⟨sp,eq,rfl⟩ := known
    rw [event_iff _ _ (by simp)]
    simp [traffic,h.2.2.2.2.1 sp eq]
  all_goals subst es; simp [traffic]

def permitted (g : Program n) (p : Policy) (i : Fin n) (r : Row) :=
  (operands (g.node i).op r).any fun es =>
    decide (check g.image p [⟨(g.node i).fetch,[r.reg],es.map Prod.snd⟩] = .ok)

def verify (g : Program n) (p : Policy) (d : Certificate n) :=
  closed g d && decide ((g.image.code.map (bus g.image.initial)).Nodup) &&
    (List.finRange n).all fun i => (d i).all (permitted g p i)

-- A concrete step must use the *same* stack and bank tuple for all
-- its bus events. No cross product of unrelated alternatives is used.
theorem path_safe {g : Program n} {p : Policy} {d : Certificate n} {i : Fin n} {s : CPU}
    (accepted : verify g p d = true) (path : Arrives g i s) :
    (∀ x ∈ (g.node i).fetch, x ∈ g.image.code ∧
      bus g.image.initial x = some (wire s.reg x)) ∧
    (∀ t x w, traffic (g.node i).op s t x w →
      p.logical w x = true ∧ p.physical w (wire s.reg x) = true ∧
      (w = true → ∀ z, z ∈ g.image.code ∨ z ∈ g.image.reserved →
        z ≠ x ∧ bus g.image.initial z ≠ some (wire s.reg x))) := by
  simp only [verify,Bool.and_eq_true,List.all_eq_true,List.mem_finRange,forall_const] at accepted
  obtain ⟨r,hr,holds⟩ := represented accepted.1.1 path
  have permit := accepted.2 i r hr
  simp only [permitted,Option.any_eq_true] at permit
  obtain ⟨es,known,ok⟩ := permit
  have site := ((sound_and_complete ..).mp (of_decide_eq_true ok)).2 _ (List.mem_singleton_self _)
  obtain ⟨fetch,data⟩ := site r.reg (List.mem_singleton_self _)
  have driven (x y : Nat) (active : bus r.reg x = some y) : wire s.reg x = y := by
    obtain ⟨b,hb,rfl⟩ := Option.map_eq_some_iff.mp active
    simp only [wire,holds.2.2.2.2.2 (page x) b hb,Nat.mul_comm]
  constructor
  · intro x hx
    obtain ⟨declared,y,active,fixed⟩ := fetch x hx
    rw [driven x y active]
    exact ⟨declared,fixed⟩
  · intro t x w event
    have seen := (occurs holds known t x w).mpr event
    obtain ⟨y,active,legal⟩ := data ⟨x,w⟩ (List.mem_map.mpr ⟨_,seen,rfl⟩)
    rw [driven x y active]
    exact legal

-- Separate finite prefix. BEQ follows LDA #imm. Only the fallthrough
-- executes SET (or NOP) followed by ORA #1. Hudson Software Manual,
-- SET and ORA. Neither the result byte nor its flags are observed.
def oraPair (x imm : Bank) (setT : Bool) : List Access :=
  if (nz 0 imm).testBit 2 || !setT then []
  else [⟨8192+x.val,false⟩,⟨8192+x.val,true⟩]

theorem redirected (x imm : Bank) (setT : Bool) (q : Nat) (w : Bool) :
    ⟨q,w⟩ ∈ oraPair x imm setT ↔ imm.val ≠ 0 ∧ setT = true ∧ q = 0x2000+x.val := by
  by_cases zero : imm.val = 0
  · simp [oraPair,nz,zero,show Nat.testBit 4 2 = true by decide]
  by_cases neg : 128 ≤ imm.val <;> cases setT <;> cases w <;>
    simp [oraPair,nz,neg,zero,show Nat.testBit 8 2 = false by decide]

-- Both columns still have the expected projections after exchanging
-- only the stack pointers. Neither whole row can be covered.
private def pair (s bank : Bank) : Row :=
  ⟨0,none,none,none,some s,#v[none,some bank,some 3,some 4,some 5,some bank,none,some 7]⟩

example :
    let actual := [pair 0 6,pair 255 8]
    let crossed := [pair 255 6,pair 0 8]
    (actual.map State.sp).reverse = crossed.map State.sp ∧
    actual.map State.pages = crossed.map State.pages ∧
    (actual.all fun r => crossed.all fun t => !(covers t r)) = true := by
  decide

end GuardedPages
