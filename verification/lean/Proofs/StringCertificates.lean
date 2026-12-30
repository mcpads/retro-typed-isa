import Proofs.StringFlags
import Proofs.StringPaths

/-!
NEC U11301E, BCWZ p. 26, BNC/BNE pp. 34–35, CMPBK p. 61, MOVBK p. 100,
REP pp. 124–128 and Appendix A. The byte forms here also apply to the
V30MZ (A13761EJ1V0UM00, block instruction differences p. 15).

At instruction boundaries, independently choose the initial flags and
an unsigned comparison stream per visit. Directions and segment bindings
remain fixed. Hardware entries provide 16-bit words. The observations
cover byte permissions and abstract away the order of the two reads,
interrupts, I/O, modified code and memory value correlations.

The certificate is a proposed invariant for one of three real control
flows. Its representation and widening threshold are analysis contracts.
The operational semantics below knows neither of them.
-/
namespace StringCertificates
open StringPaths (Registers Policy advance walk_out)
open StringFlags (Pair after arrivals arrivals_exact no_equal_borrow)
open SegmentStrings (iterations terminates)

inductive Graph where
  | copy     -- REP MOVSB, JMP back
  | counter  -- REPE CMPSB, JCXZ out, MOV [DI],AL
  | flags    -- REPE CMPSB, JNE out, JNC out, MOV [DI],AL
  deriving DecidableEq

inductive Point where
  | header | post | carry | store

structure Entry where
  df : Option Bool
  ds : Nat
  es : Nat
  cx : Nat
  si : Nat
  di : Nat

structure State where
  reg : Registers
  ds : Nat
  es : Nat
  flags : Pair

def allows {α : Type} (x : Option α) (v : α) := x = none ∨ x = some v

def Entry.start (e : Entry) (d : Bool) (flags : Pair) : State :=
  ⟨⟨e.cx, e.si, e.di, d⟩, e.ds, e.es, flags⟩

def count (g : Graph) (s : State) (out : Nat → Ordering) : Nat :=
  if g = .copy then s.reg.cx else iterations .equal s.reg.cx out

def finish (g : Graph) (s : State) (out : Nat → Ordering) : State :=
  if s.reg.cx = 0 then s else
    let n := count g s out
    {s with reg := s.reg.walk n, flags := if g = .copy then s.flags else after s.flags n out}

-- Taken branches other than JMP leave the graph. Arbitrarily many
-- ordinary re-entries are allowed, with no assumption of termination.
inductive Reached (g : Graph) (e : Entry) : Point → State → Prop where
  | entry {d} (dir : allows e.df d) (flags) : Reached g e .header (e.start d flags)
  | resume {s} (start : Reached g e .header s) (out) : Reached g e .post (finish g s out)
  | jump {s} (post : Reached g e .post s) (back : g = .copy) : Reached g e .header s
  | jcxz {s} (post : Reached g e .post s) (gate : g = .counter) (left : s.reg.cx ≠ 0) :
      Reached g e .store s
  | jne {s} (post : Reached g e .post s) (test : g = .flags) (z : s.flags.1 = true) :
      Reached g e .carry s
  | jnc {s} (next : Reached g e .carry s) (c : s.flags.2 = true) : Reached g e .store s

/-! ## Operational consequences independent of the certificate checker -/

-- The unconditional back-edge must return the exhausted state even
-- though no subsequent trip through the header can move another byte.
theorem reentry {e s} (seen : Reached .copy e .header s) (out : Nat → Ordering) :
    let next := finish .copy s out
    Reached .copy e .header next ∧ next.reg.cx = 0 ∧
      ∀ other, finish .copy next other = next := by
  have zero : (finish .copy s out).reg.cx = 0 := by
    by_cases active : s.reg.cx = 0 <;>
      simp [finish, active, count, walk_out, Registers.out]
  exact ⟨.jump (.resume seen out) rfl, zero, fun _ => if_pos zero⟩

-- Neither comparison graph has any edge back to its header.
private theorem compared_post {g e s} (cmp : g ≠ .copy) (seen : Reached g e .post s) :
    ∃ d f out, allows e.df d ∧ s = finish g (e.start d f) out := by
  cases seen with
  | resume start out =>
    cases start with
    | entry dir flags => exact ⟨_, flags, out, dir, rfl⟩
    | jump _ copy => contradiction

private theorem nonempty {cx : Nat} (pos : cx ≠ 0) (out : Nat → Ordering) :
    0 < iterations .equal cx out := by
  by_cases short : iterations .equal cx out < cx
  · exact ((terminates .equal cx out).2.2 short).1
  · omega

-- JNE followed by JNC can fall through twice only on the unchanged
-- incoming pair. This also identifies the exact destination of the write.
theorem flags_store (e : Entry) (s : State) :
    Reached .flags e .store s ↔
      e.cx = 0 ∧ ∃ d, allows e.df d ∧ s = e.start d (true, true) := by
  constructor
  · intro hit
    cases hit with
    | jcxz _ gate _ => contradiction
    | jnc next c =>
      cases next with
      | jne post _ z =>
        obtain ⟨d, f, out, dir, rfl⟩ := compared_post (by decide) post
        have both : (finish .flags (e.start d f) out).flags = (true, true) := Prod.ext z c
        by_cases zero : e.cx = 0
        · simp [finish, Entry.start, zero] at both
          exact ⟨zero, d, dir, by simp [finish, Entry.start, zero, both]⟩
        · simp [finish, Entry.start, count, zero] at both
          exact False.elim (no_equal_borrow (nonempty zero out) f out both)
  · rintro ⟨zero, d, dir, rfl⟩
    have post : Reached .flags e .post (e.start d (true, true)) := by
      simpa [finish, Entry.start, zero] using
        (Reached.resume (g := .flags) (Reached.entry (e := e) dir (true, true)) (fun _ => .eq))
    exact .jnc (.jne post rfl rfl) rfl

-- At least two bytes are necessary and sufficient to reach the store
-- after JCXZ. A mismatch on the very first comparison is a witness.
theorem counter_store (e : Entry) : (∃ s, Reached .counter e .store s) ↔ 1 < e.cx := by
  constructor
  · rintro ⟨s, hit⟩
    cases hit with
    | jcxz post _ left =>
      obtain ⟨d, f, out, _, rfl⟩ := compared_post (by decide) post
      have active : e.cx ≠ 0 := by
        intro zero
        simp [finish, Entry.start, zero] at left
      have pos := nonempty active out
      simp [finish, Entry.start, count, active, walk_out, Registers.out] at left
      omega
    | jnc next _ => cases next with | jne _ test _ => contradiction
  · intro two
    have dir : allows e.df (e.df.getD false) := by
      cases hd : e.df <;> simp [allows]
    have one : iterations .equal e.cx (fun _ => .gt) = 1 := by
      cases hc : e.cx with
      | zero => omega
      | succ => simp [iterations, SegmentStrings.again, SegmentStrings.bit]
    refine ⟨_, .jcxz (.resume (.entry dir (false, false)) (fun _ => .gt)) rfl ?_⟩
    have active : e.cx ≠ 0 := by omega
    simp [finish, Entry.start, count, active, walk_out, Registers.out, one]
    omega

def bus (segment offset : Nat) := (segment * 16 + offset) % 1048576

def Permitted (g : Graph) (p : Policy) (s : State) (i : Nat) : Prop :=
  p.read (bus s.ds (s.reg.walk i).si) = true ∧
    (if g = .copy then p.write else p.read) (bus s.es (s.reg.walk i).di) = true

/-! ## Independently supplied rows -/

structure Claim where
  df : Bool
  ds : Nat
  es : Nat
  cx : Option Nat
  si : Option Nat
  di : Option Nat
  zf : Option Bool
  cf : Option Bool
  deriving DecidableEq

abbrev Certificate := Point → List Claim

structure Holds (q : Claim) (s : State) : Prop where
  df : q.df = s.reg.df
  ds : q.ds = s.ds
  es : q.es = s.es
  cx : allows q.cx s.reg.cx
  si : allows q.si s.reg.si
  di : allows q.di s.reg.di
  zf : allows q.zf s.flags.1
  cf : allows q.cf s.flags.2

def Represents (xs : List Claim) (s : State) : Prop := ∃ q ∈ xs, Holds q s

def contains {α : Type} [DecidableEq α] (offered need : Option α) :=
  decide (offered = none ∨ offered = need)

-- A single offered row must contain the whole required tuple. Taking
-- the union separately for each register or each flag loses correlations.
def includes (xs : List Claim) (r : Claim) : Bool :=
  xs.any fun q => q.df == r.df && q.ds == r.ds && q.es == r.es &&
    contains q.cx r.cx && contains q.si r.si && contains q.di r.di &&
    contains q.zf r.zf && contains q.cf r.cf

private theorem contains_sound {α : Type} [DecidableEq α] {x y : Option α} {v : α}
    (h : contains x y = true) (hv : allows y v) : allows x v := by
  rcases of_decide_eq_true h with empty | rfl
  · exact .inl empty
  · exact hv

theorem includes_sound {xs q s} (ok : includes xs q = true) (h : Holds q s) :
    Represents xs s := by
  obtain ⟨w, hw, tested⟩ := List.any_eq_true.mp ok
  simp only [Bool.and_eq_true, beq_iff_eq, and_assoc] at tested
  obtain ⟨df, ds, es, cx, si, di, z, c⟩ := tested
  exact ⟨w, hw, df.trans h.df, ds.trans h.ds, es.trans h.es, contains_sound cx h.cx,
    contains_sound si h.si, contains_sound di h.di, contains_sound z h.zf, contains_sound c h.cf⟩

def starts (e : Entry) : List Claim :=
  let dirs := match e.df with | some d => [d] | none => [false, true]
  dirs.map fun d => ⟨d, e.ds, e.es, some e.cx, some e.si, some e.di, none, none⟩

def moved (q : Claim) (cx si di n : Nat) : Claim :=
  {q with cx := some (cx - n), si := some (advance q.df si n), di := some (advance q.df di n)}

def compared (q : Claim) (f : Pair) := {q with zf := some f.1, cf := some f.2}

-- A long compare forgets the three modified words together. The possible
-- ZF/CF pairs still come from one subtraction. This rule is a deliberate
-- loss of precision even for the equal case where CX must really be zero.
def outcomes (g : Graph) (q : Claim) (cx si di : Nat) : List Claim :=
  if g = .copy then [moved q cx si di cx]
  else if cx ≤ 256 then
    (arrivals cx false).map fun a => compared (moved q cx si di a.1) a.2
  else [(true, false), (false, true), (false, false)].map
    (compared {q with cx := none, si := none, di := none})

def header (g : Graph) (p : Policy) (post : List Claim) (q : Claim) : Bool :=
  match q.cx with
  | none => false
  | some cx =>
    if cx = 0 then includes post q else
    match q.si, q.di with
    | some si, some di =>
      (List.range cx).all (fun i => p.read (bus q.ds (advance q.df si i)) &&
        (if g = .copy then p.write else p.read) (bus q.es (advance q.df di i))) &&
      (outcomes g q cx si di).all (includes post)
    | _, _ => false

-- An unknown guard can fall through, carrying the same unrefined row.
def branch (g : Graph) (t : Certificate) (q : Claim) : Bool :=
  match g with
  | .copy => includes (t .header) q
  | .counter => q.cx == some 0 || includes (t .store) q
  | .flags => q.zf == some false || includes (t .carry) q

def store (p : Policy) (q : Claim) : Bool :=
  match q.di with
  | none => false
  | some di => p.write (bus q.ds di)

def check (g : Graph) (e : Entry) (p : Policy) (t : Certificate) : Bool :=
  (starts e).all (includes (t .header)) &&
  (t .header).all (header g p (t .post)) &&
  (t .post).all (branch g t) &&
  (t .carry).all (fun q => q.cf == some false || includes (t .store) q) &&
  (t .store).all (store p)

/-! ## Local machine actions and the global invariant -/

private theorem moved_holds {q s} (h : Holds q s) (n : Nat) :
    Holds (moved q s.reg.cx s.reg.si s.reg.di n) {s with reg := s.reg.walk n} := by
  rw [walk_out]
  exact ⟨h.df, h.ds, h.es, .inr rfl, .inr (by simp [moved, h.df, Registers.out]),
    .inr (by simp [moved, h.df, Registers.out]), h.zf, h.cf⟩

private theorem compared_holds {q s} (h : Holds q s) (f) :
    Holds (compared q f) {s with flags := f} :=
  ⟨h.df, h.ds, h.es, h.cx, h.si, h.di, .inr rfl, .inr rfl⟩

private theorem outcomes_sound (g : Graph) {q s} (h : Holds q s) (active : s.reg.cx ≠ 0)
    (out : Nat → Ordering) :
    Represents (outcomes g q s.reg.cx s.reg.si s.reg.di) (finish g s out) := by
  simp only [finish, active, ↓reduceIte, count, outcomes]
  by_cases copy : g = .copy
  · simp only [copy, ↓reduceIte]
    exact ⟨_, by simp, moved_holds h s.reg.cx⟩
  simp only [copy, ↓reduceIte]
  let n := iterations .equal s.reg.cx out
  let f := after s.flags n out
  have stop := terminates .equal s.reg.cx out
  split
  · have hit : (n, f) ∈ arrivals s.reg.cx false :=
      (arrivals_exact _ _ _ _).mpr ⟨s.flags, out, stop, by simp [StringFlags.update, f]⟩
    exact ⟨_, List.mem_map.mpr ⟨(n, f), hit, rfl⟩, compared_holds (moved_holds h n) f⟩
  · have valid : f ≠ (true, true) := no_equal_borrow (nonempty active out) s.flags out
    have member : f ∈ [(true, false), (false, true), (false, false)] := by
      revert valid
      generalize f = pair
      rcases pair with ⟨z, c⟩
      cases z <;> cases c <;> decide
    refine ⟨_, List.mem_map.mpr ⟨f, member, rfl⟩, ?_⟩
    exact ⟨h.df, h.ds, h.es, .inl rfl, .inl rfl, .inl rfl, .inr rfl, .inr rfl⟩

theorem header_sound {g p xs q s} (ok : header g p xs q = true) (h : Holds q s) :
    (∀ i, i < s.reg.cx → Permitted g p s i) ∧
    (∀ out, Represents xs (finish g s out)) := by
  rcases h.cx with empty | cx
  · simp [header, empty] at ok
  by_cases zero : s.reg.cx = 0
  · simp [header, cx, zero] at ok
    exact ⟨by simp [zero], fun out => by simpa [finish, zero] using includes_sound ok h⟩
  rcases h.si with empty | si
  · simp [header, cx, zero, empty] at ok
  rcases h.di with empty | di
  · simp [header, cx, zero, si, empty] at ok
  simp only [header, cx, zero, si, di, ↓reduceIte, Bool.and_eq_true,
    List.all_eq_true, List.mem_range] at ok
  constructor
  · intro i lt
    simpa only [Permitted, walk_out, Registers.out, h.df, h.ds, h.es] using ok.1 i lt
  · intro out
    obtain ⟨r, member, result⟩ := outcomes_sound g h zero out
    exact includes_sound (ok.2 r member) result

private theorem entry_sound {e : Entry} {d : Bool} (dir : allows e.df d) (flags) :
    Represents (starts e) (e.start d flags) := by
  refine ⟨⟨d, e.ds, e.es, some e.cx, some e.si, some e.di, none, none⟩, ?_,
    rfl, rfl, rfl, .inr rfl, .inr rfl, .inr rfl, .inl rfl, .inl rfl⟩
  rcases dir with h | h <;> cases d <;> simp [starts, h]

private theorem follows {α : Type} [BEq α] [LawfulBEq α]
    {x : Option α} {v taken : α} {next : Bool} (h : allows x v) (fall : v ≠ taken)
    (ok : (x == some taken || next) = true) : next = true := by
  rcases h with h | h <;> simpa [h, fall] using ok

-- Induction over arbitrary finite prefixes, including every trip through
-- an ordinary JMP. The hypothesis is just the executable local check.
theorem covered {g e p t pc s} (ok : check g e p t = true) (seen : Reached g e pc s) :
    Represents (t pc) s := by
  simp only [check, Bool.and_eq_true, List.all_eq_true, and_assoc] at ok
  obtain ⟨initial, rep, post, carry, _⟩ := ok
  induction seen with
  | entry dir flags =>
    obtain ⟨q, member, h⟩ := entry_sound dir flags
    exact includes_sound (initial q member) h
  | resume _ out ih =>
    obtain ⟨q, member, h⟩ := ih
    exact (header_sound (rep q member) h).2 out
  | jump _ back ih =>
    obtain ⟨q, member, h⟩ := ih
    subst g
    exact includes_sound (post q member) h
  | jcxz _ gate left ih =>
    obtain ⟨q, member, h⟩ := ih
    subst g
    exact includes_sound (follows h.cx left (post q member)) h
  | jne _ test z ih =>
    obtain ⟨q, member, h⟩ := ih
    subst g
    exact includes_sound (follows h.zf (by simp [z]) (post q member)) h
  | jnc _ c ih =>
    obtain ⟨q, member, h⟩ := ih
    exact includes_sound (follows h.cf (by simp [c]) (carry q member)) h

theorem permissions {g e p t} (ok : check g e p t = true) :
    (∀ s, Reached g e .header s → ∀ out i, i < count g s out → Permitted g p s i) ∧
    (∀ s, Reached g e .store s → p.write (bus s.ds s.reg.di) = true) := by
  have invariant := fun {pc s} (seen : Reached g e pc s) => covered ok seen
  simp only [check, Bool.and_eq_true, List.all_eq_true, and_assoc] at ok
  obtain ⟨_, rep, _, _, write⟩ := ok
  constructor
  · intro s seen out i lt
    obtain ⟨q, member, h⟩ := invariant seen
    have bound : count g s out ≤ s.reg.cx := by
      unfold count
      split
      · exact Nat.le_refl _
      · exact (terminates _ _ _).1
    exact (header_sound (rep q member) h).1 i (Nat.lt_of_lt_of_le lt bound)
  · intro s seen
    obtain ⟨q, member, h⟩ := invariant seen
    have permit := write q member
    rcases h.di with di | di
    · simp [store, di] at permit
    · simpa [store, di, h.ds] using permit

-- A fixed map may give two logical byte addresses the same backing.
-- Original permission checks still use the logical address. Reserving
-- a backing byte blocks writes through *every* alias, including REP.
def protect (p : Policy) (backing : Nat → Nat) (reserved : Nat → Bool) : Policy :=
  {p with write := fun a => p.write a && !reserved (backing a)}

theorem protected_writes {g e p t backing reserved}
    (ok : check g e (protect p backing reserved) t = true) :
    (g = .copy → ∀ s, Reached g e .header s → ∀ i, i < s.reg.cx →
      reserved (backing (bus s.es (s.reg.walk i).di)) = false) ∧
    (∀ s, Reached g e .store s → reserved (backing (bus s.ds s.reg.di)) = false) := by
  obtain ⟨rep, write⟩ := permissions ok
  constructor
  · intro copy s seen i lt
    subst g
    have safe := (rep s seen (fun _ => .eq) i lt).2
    simp [protect] at safe
    exact safe.2
  · intro s seen
    have safe := write s seen
    simp [protect] at safe
    exact safe.2

end StringCertificates
