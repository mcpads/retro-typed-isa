/-! MC68000 Bcc, BRA and BSR, Motorola M68000PRM pp. 4-25–26, 4-55,
4-59–60. Addresses are logical, unwrapped and relative to one origin.
Only an explicit Auto site can change width. -/
namespace BranchLayout

def byte (d : Int) : Prop := -128 ≤ d ∧ d < 128 ∧ d ≠ 0
def word (d : Int) : Prop := -32768 ≤ d ∧ d < 32768

instance (d : Int) : Decidable (byte d) := by unfold byte; infer_instance
instance (d : Int) : Decidable (word d) := by unfold word; infer_instance

-- The displacement is determined by the label, even when the saved
-- continuation of BSR is two bytes beyond the relative base.
theorem byte_iff (pc label : Int) :
    byte (label - (pc + 2)) ↔
      ∃ b : BitVec 8, b ≠ 0 ∧ pc + 2 + b.toInt = label := by
  constructor
  · rintro ⟨lo,hi,nz⟩
    have signed : (BitVec.ofInt 8 (label - (pc + 2))).toInt = label - (pc + 2) :=
      BitVec.toInt_ofInt_eq_self (by decide) lo hi
    refine ⟨_, ?_, by rw [signed]; omega⟩
    intro zero
    rw [zero] at signed
    exact nz signed.symm
  · rintro ⟨b,nz,dst⟩
    have lo : -128 ≤ b.toInt := b.le_toInt
    have hi : b.toInt < 128 := BitVec.toInt_lt
    have h : b.toInt ≠ 0 := fun h => nz (BitVec.toInt_inj.mp h)
    unfold byte
    omega

theorem word_iff (pc label : Int) :
    word (label - (pc + 2)) ↔
      ∃ w : BitVec 16, pc + 2 + w.toInt = label := by
  constructor
  · rintro ⟨lo,hi⟩
    refine ⟨BitVec.ofInt 16 (label - (pc + 2)), ?_⟩
    rw [BitVec.toInt_ofInt_eq_self (by decide) lo hi]
    omega
  · rintro ⟨w,dst⟩
    have lo : -32768 ≤ w.toInt := w.le_toInt
    have hi : w.toInt < 32768 := BitVec.toInt_lt
    unfold word
    omega

inductive Size where
  | short | long | auto
  deriving DecidableEq

-- Indices count instructions. Labels alias boundaries without occupying
-- any space. Nonbranch instructions have one opcode plus fixed words.
structure Program where
  sites : List Nat
  size : Nat → Size
  target : Nat → Nat
  extensions : Nat → Nat
  count : Nat
  capacity : Nat

abbrev Plan := Nat → Bool
def Below (x y : Plan) := ∀ i, x i = true → y i = true

variable (p : Program)

def wide (x : Plan) (i : Nat) : Bool :=
  match p.size i with
  | .short => false
  | .long => true
  | .auto => x i

def width (x : Plan) (i : Nat) : Nat :=
  if i ∈ p.sites then if wide p x i then 4 else 2 else 2 + 2 * p.extensions i

def offset (x : Plan) : Nat → Nat
  | 0 => 0
  | i+1 => offset x i + width p x i

def delta (x : Plan) (i : Nat) : Int :=
  (offset p x (p.target i) : Int) - (offset p x i + 2)

def Legal (x : Plan) : Prop :=
  offset p x p.count ≤ p.capacity ∧
  ∀ i ∈ p.sites, i < p.count ∧ p.target i < p.count ∧
    if wide p x i then word (delta p x i) else byte (delta p x i)

instance (x : Plan) : Decidable (Legal p x) := by unfold Legal; infer_instance

-- Select each permitted form from its declaration and require a
-- matching extent and a signed field that reaches the label.
def Encodable (x : Plan) : Prop :=
  offset p x p.count ≤ p.capacity ∧
  ∀ i ∈ p.sites,
    let base := (offset p x i : Int) + 2
    let dest := (offset p x (p.target i) : Int)
    i < p.count ∧ p.target i < p.count ∧
    (((p.size i = .short ∨ (p.size i = .auto ∧ x i = false)) ∧
      offset p x (i+1) = offset p x i + 2 ∧ ∃ b : BitVec 8, b ≠ 0 ∧ base + b.toInt = dest) ∨
     ((p.size i = .long ∨ (p.size i = .auto ∧ x i = true)) ∧
      offset p x (i+1) = offset p x i + 4 ∧ ∃ w : BitVec 16, base + w.toInt = dest))

theorem legal_iff (x : Plan) : Legal p x ↔ Encodable p x := by
  unfold Legal Encodable
  apply and_congr Iff.rfl
  apply forall_congr'
  intro i
  apply forall_congr'
  intro site
  cases tag : p.size i <;> cases flag : x i <;>
    simp [offset,width,wide,site,tag,flag,delta,word_iff,byte_iff]

variable {x y : Plan} {i j : Nat}

theorem wide_mono (h : Below x y) (i : Nat) :
    wide p x i = true → wide p y i = true := by
  cases e : p.size i <;> simp [wide,e]
  exact h i

theorem width_mono (h : Below x y) (i : Nat) : width p x i ≤ width p y i := by
  have := wide_mono p h i
  unfold width
  split
  · split <;> split <;> grind
  · exact Nat.le_refl _

private theorem span (x : Plan) (ij : i ≤ j) :
    offset p x i + 2 * (j-i) ≤ offset p x j := by
  induction ij with
  | refl => simp
  | @step k _ ih =>
    have lo : 2 ≤ width p x k := by unfold width; split <;> (try split) <;> omega
    rw [offset]
    omega

theorem label (ok : Encodable p x) (site : i ∈ p.sites) :
    offset p x (p.target i) < offset p x p.count ∧
    ∀ j, offset p x j = offset p x (p.target i) ↔ j = p.target i := by
  have inside := (ok.2 i site).2.1
  have := span p x (Nat.le_of_lt inside)
  refine ⟨by omega, ?_⟩
  intro j
  refine ⟨?_,fun eq => by rw [eq]⟩
  intro same
  rcases Nat.le_total j (p.target i) with le | le <;> have := span p x le <;> omega

-- Only the instructions in an interval can change its length.
theorem span_mono (h : Below x y) (ij : i ≤ j) :
    offset p x j + offset p y i ≤ offset p y j + offset p x i := by
  induction ij with
  | refl => omega
  | @step k _ ih =>
    have := width_mono p h k
    rw [offset,offset]
    omega

theorem offset_mono (h : Below x y) (i : Nat) : offset p x i ≤ offset p y i := by
  simpa [offset] using span_mono p h (Nat.zero_le i)

-- No larger layout can repair a rejected word displacement.
theorem word_down (h : Below x y) (ok : word (delta p y i)) : word (delta p x i) := by
  unfold word delta at *
  rcases Nat.le_total (p.target i) i with le | le
  · have := span p x le
    have := span_mono p h le
    omega
  · have := span p x le
    have := span_mono p h le
    omega

-- A zero byte displacement is special. For an unchanged short branch,
-- it occurs exactly at the next instruction, regardless of other widths.
theorem byte_down (h : Below x y) (site : i ∈ p.sites) (small : wide p y i = false)
    (ok : byte (delta p y i)) : byte (delta p x i) := by
  unfold byte delta at *
  by_cases back : p.target i ≤ i
  · have := span p x back
    have := span_mono p h back
    omega
  · have next : p.target i ≠ i+1 := by
      intro eq
      rw [eq,offset] at ok
      simp [width,site,small] at ok
    have := span p x (show i ≤ p.target i by omega)
    have := span_mono p h (show i ≤ p.target i by omega)
    omega

def autos := p.sites.filter (fun i => decide (p.size i = .auto))

def grow (x : Plan) (i : Nat) : Bool :=
  x i || (decide (i ∈ autos p) && !decide (byte (delta p x i)))

theorem closed_iff (x : Plan) : grow p x = x ↔
    ∀ i ∈ p.sites, p.size i = .auto → x i = false → byte (delta p x i) := by
  constructor
  · intro fixed i site auto small
    simpa [grow,autos,site,auto,small] using congrFun fixed i
  · intro good
    funext i
    by_cases hi : i ∈ autos p
    · obtain ⟨site,auto⟩ := show i ∈ p.sites ∧ p.size i = .auto by simpa [autos] using hi
      cases small : x i with
      | false => simp [grow,small,good i site auto small]
      | true => simp [grow,small]
    · simp [grow,hi]

theorem forced (h : Below x y) (closed : grow p y = y) : Below (grow p x) y := by
  intro i change
  simp [grow,autos] at change
  rcases change with old | ⟨⟨site,auto⟩,bad⟩
  · exact h i old
  · cases flag : y i with
    | true => rfl
    | false =>
      have small : wide p y i = false := by simp [wide,auto,flag]
      have good := (closed_iff p _).mp closed i site auto flag
      exact absurd (byte_down p h site small good) bad

private def room (x : Plan) : List Nat → Nat
  | [] => 0
  | i::is => (if x i then 0 else 1) + room x is

private theorem less (h : Below x y) (is : List Nat) :
    room y is ≤ room x is ∧ (∀ i ∈ is, x i ≠ y i → room y is < room x is) := by
  induction is with
  | nil => simp [room]
  | cons a tail ih =>
    have single : (if y a then 0 else 1) ≤ (if x a then 0 else 1) ∧
        (x a ≠ y a → (if y a then 0 else 1) < (if x a then 0 else 1)) := by
      have := h a
      cases hx : x a <;> cases hy : y a <;> simp_all
    rw [room,room]
    refine ⟨Nat.add_le_add single.1 ih.1, ?_⟩
    intro i mem ne
    rcases List.mem_cons.mp mem with rfl | rest
    · exact Nat.add_lt_add_of_lt_of_le (single.2 ne) ih.1
    · exact Nat.add_lt_add_of_le_of_lt single.1 (ih.2 i rest ne)

private theorem progress (h : Below x y) (limit : Below y (grow p x)) (change : y ≠ x) :
    room y (autos p) < room x (autos p) := by
  apply Classical.byContradiction
  intro no
  apply change
  funext i
  by_cases site : i ∈ autos p
  · exact (Classical.byContradiction (fun ne => no ((less h (autos p)).2 i site ne))).symm
  · have f := h i
    have b := limit i
    simp [grow,site] at b
    exact Bool.eq_iff_iff.mpr ⟨b,f⟩

private theorem increase (x : Plan) : Below x (grow p x) := by
  intro i hi
  simp [grow,hi]

def rounds : Nat → Plan → Plan
  | 0,x => x
  | k+1,x => rounds k (grow p x)

private theorem stable (k : Nat) (x : Plan) (budget : room x (autos p) ≤ k) :
    grow p (rounds p k x) = rounds p k x := by
  induction k generalizing x with
  | zero =>
    by_cases fixed : grow p x = x
    · exact fixed
    · have := progress p (increase p x) (fun _ h => h) fixed
      omega
  | succ k ih =>
    rw [rounds]
    by_cases fixed : grow p x = x
    · rw [fixed]
      clear budget ih
      induction k with
      | zero => exact fixed
      | succ _ prev => rw [rounds,fixed]; exact prev
    · have := progress p (increase p x) (fun _ h => h) fixed
      exact ih _ (by omega)

def solve : Plan := rounds p (autos p).length (fun _ => false)

theorem fixed : grow p (solve p) = solve p := by
  apply stable
  generalize autos p = is
  induction is <;> simp [room] <;> omega

theorem least_fixed (closed : grow p y = y) : Below (solve p) y := by
  have invariant (k : Nat) (x : Plan) (h : Below x y) : Below (rounds p k x) y := by
    induction k generalizing x with
    | zero => exact h
    | succ _ ih => exact ih _ (forced p h closed)
  exact invariant _ _ (by intro i; simp)

-- A schedule may promote any nonempty subset of currently forced sites.
-- This does not assume synchronous passes, a particular queue or ordering.
inductive Schedule : Nat → Plan → Prop
  | start : Schedule 0 (fun _ => false)
  | promote {n x y} (before : Schedule n x) (keep : Below x y)
      (justified : Below y (grow p x)) (changed : y ≠ x) : Schedule (n+1) y

theorem schedule {n : Nat} (steps : Schedule p n x) :
    n ≤ (autos p).length ∧ (grow p x = x → x = solve p) := by
  have inv : n + room x (autos p) ≤ (autos p).length ∧ Below x (solve p) := by
    induction steps with
    | start =>
      refine ⟨?_, by intro i; simp⟩
      generalize autos p = sites
      induction sites <;> simp [room] <;> omega
    | promote _ keep justified changed ih =>
      have := progress p keep justified changed
      exact ⟨by omega,fun i hi => forced p ih.2 (fixed p) i (justified i hi)⟩
  refine ⟨by omega, ?_⟩
  intro closed
  funext i
  exact Bool.eq_iff_iff.mpr ⟨inv.2 i, least_fixed p closed i⟩

theorem least (ok : Legal p y) : Below (solve p) y := by
  apply least_fixed
  apply (closed_iff p y).mpr
  intro i site auto flag
  simpa [wide,auto,flag] using (ok.2 i site).2.2

-- The final size check is essential. A forced Byte, a Word or the
-- placement capacity can fail even after all promotions have settled.
theorem feasible_iff : (∃ y, Legal p y) ↔ Legal p (solve p) := by
  refine ⟨?_, fun final => ⟨_,final⟩⟩
  rintro ⟨y,ok⟩
  have h := least p ok
  refine ⟨Nat.le_trans (offset_mono p h _) ok.1, ?_⟩
  intro i site
  obtain ⟨src,dst,good⟩ := ok.2 i site
  refine ⟨src,dst,?_⟩
  split
  next large =>
    rw [if_pos (wide_mono p h i large)] at good
    exact word_down p h good
  next small =>
    by_cases auto : p.size i = .auto
    · exact (closed_iff p _).mp (fixed p) i site auto (by simpa [wide,auto] using small)
    · have short : wide p y i = false := by
        cases tag : p.size i <;> simp_all [wide]
      rw [if_neg (by simp [short])] at good
      exact byte_down p h site short good

theorem shortest (ok : Encodable p y) :
    Encodable p (solve p) ∧ ∀ i, width p (solve p) i ≤ width p y i := by
  have valid := (legal_iff p y).mpr ok
  exact ⟨(legal_iff p _).mp ((feasible_iff p).mp ⟨_,valid⟩),width_mono p (least p valid)⟩

end BranchLayout
