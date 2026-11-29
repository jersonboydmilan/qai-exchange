------------------------------ MODULE lifecycle ------------------------------
(***************************************************************************)
(* QAI execution lifecycle, executor side. Draft v0.1 (Phase 1).           *)
(*                                                                         *)
(* Models one executor handling a set of agreements (VEAs), with crashes,  *)
(* restarts and an abstract clock. Checks threat-model invariants INV-1    *)
(* and INV-2 (split into a safety part INV2 and a liveness part            *)
(* EvidenceLiveness). See README.md for the abstraction and its limits.    *)
(*                                                                         *)
(* Status: written before TLC was available. NOT YET MODEL-CHECKED.        *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    Agreements,   \* agreement-ids handled by this executor
    MaxTime,      \* clock bound for the finite model
    MaxCrashes    \* crash bound (needed for liveness)

States   == {"Offered", "Accepted", "Reserved", "Running",
             "Completed", "Failed", "Cancelled", "TimedOut",
             "Rejected", "Expired"}
Terminal == {"Completed", "Failed", "Cancelled", "TimedOut",
             "Rejected", "Expired"}
\* Outcomes reachable only from Running; each one comes with a statement.
RunOutcomes == {"Completed", "Failed", "Cancelled", "TimedOut"}

\* What the executor can learn about an incoming offer. Validity checks
\* are abstracted to booleans; the window is [nbf, exp] on the model clock.
Offer == [reqSig : BOOLEAN,     \* requester signature verifies
          grant  : BOOLEAN,     \* grant chain valid and covering (B3)
          policy : BOOLEAN,     \* local deny-by-default policy permits
          nbf    : 0..MaxTime,
          exp    : 0..MaxTime]

VARIABLES
    offer,          \* agreement -> Offer (fixed when the offer arrives)
    countersigned,  \* agreement -> BOOLEAN (executor signed acceptance)
    state,          \* agreement -> lifecycle state (persisted)
    consumed,       \* set of consumed agreement-ids (persisted, B5)
    running,        \* agreements whose adapter is executing (volatile)
    up,             \* executor process alive
    now,            \* model clock
    crashes,        \* crashes so far
    startCount,     \* agreement -> number of adapter starts (history)
    startTime,      \* agreement -> clock value at start (history)
    stmtCount       \* agreement -> Execution Statements emitted (persisted)

vars == <<offer, countersigned, state, consumed, running, up, now,
          crashes, startCount, startTime, stmtCount>>

TypeOK ==
    /\ offer \in [Agreements -> Offer]
    /\ countersigned \in [Agreements -> BOOLEAN]
    /\ state \in [Agreements -> States]
    /\ consumed \subseteq Agreements
    /\ running \subseteq Agreements
    /\ up \in BOOLEAN
    /\ now \in 0..MaxTime
    /\ crashes \in 0..MaxCrashes
    /\ startCount \in [Agreements -> Nat]
    /\ startTime \in [Agreements -> 0..MaxTime]
    /\ stmtCount \in [Agreements -> Nat]

Init ==
    /\ offer \in [Agreements -> {o \in Offer : o.nbf <= o.exp}]
    /\ countersigned = [a \in Agreements |-> FALSE]
    /\ state = [a \in Agreements |-> "Offered"]
    /\ consumed = {}
    /\ running = {}
    /\ up = TRUE
    /\ now = 0
    /\ crashes = 0
    /\ startCount = [a \in Agreements |-> 0]
    /\ startTime = [a \in Agreements |-> 0]
    /\ stmtCount = [a \in Agreements |-> 0]

Acceptable(a) == offer[a].reqSig /\ offer[a].grant /\ offer[a].policy

SetState(a, s) == state' = [state EXCEPT ![a] = s]

-----------------------------------------------------------------------------
(* Pre-execution transitions. None of them emits a statement.              *)

Accept(a) ==
    /\ up /\ state[a] = "Offered"
    /\ Acceptable(a) /\ now <= offer[a].exp
    /\ SetState(a, "Accepted")
    /\ countersigned' = [countersigned EXCEPT ![a] = TRUE]
    /\ UNCHANGED <<offer, consumed, running, up, now, crashes,
                   startCount, startTime, stmtCount>>

Reject(a) ==
    /\ up /\ state[a] = "Offered" /\ ~Acceptable(a)
    /\ SetState(a, "Rejected")
    /\ UNCHANGED <<offer, countersigned, consumed, running, up, now, crashes,
                   startCount, startTime, stmtCount>>

Expire(a) ==
    /\ up /\ state[a] \in {"Offered", "Accepted", "Reserved"}
    /\ now > offer[a].exp
    /\ SetState(a, "Expired")
    /\ UNCHANGED <<offer, countersigned, consumed, running, up, now, crashes,
                   startCount, startTime, stmtCount>>

Reserve(a) ==
    /\ up /\ state[a] = "Accepted"
    /\ SetState(a, "Reserved")
    /\ UNCHANGED <<offer, countersigned, consumed, running, up, now, crashes,
                   startCount, startTime, stmtCount>>

CancelBeforeStart(a) ==
    /\ up /\ state[a] \in {"Accepted", "Reserved"}
    /\ SetState(a, "Cancelled")
    /\ UNCHANGED <<offer, countersigned, consumed, running, up, now, crashes,
                   startCount, startTime, stmtCount>>

-----------------------------------------------------------------------------
(* START. Persisting the consumed id and the Running state is one atomic   *)
(* step, as required by ADR-0011. All INV-1 conditions are re-checked here.*)

Start(a) ==
    /\ up /\ state[a] = "Reserved"
    /\ offer[a].nbf <= now /\ now <= offer[a].exp
    /\ a \notin consumed
    /\ offer[a].reqSig /\ countersigned[a]
    /\ offer[a].grant /\ offer[a].policy
    /\ consumed' = consumed \cup {a}
    /\ SetState(a, "Running")
    /\ running' = running \cup {a}
    /\ startCount' = [startCount EXCEPT ![a] = @ + 1]
    /\ startTime' = [startTime EXCEPT ![a] = now]
    /\ UNCHANGED <<offer, countersigned, up, now, crashes, stmtCount>>

-----------------------------------------------------------------------------
(* Terminal outcomes from Running. Emitting the statement and persisting  *)
(* the terminal state is one atomic step.                                  *)

Finish(a, o) ==
    /\ up /\ a \in running /\ o \in RunOutcomes
    /\ SetState(a, o)
    /\ running' = running \ {a}
    /\ stmtCount' = [stmtCount EXCEPT ![a] = @ + 1]
    /\ UNCHANGED <<offer, countersigned, consumed, up, now, crashes,
                   startCount, startTime>>

-----------------------------------------------------------------------------
(* Crash and recovery. A crash loses volatile execution but not the store.*)

Crash ==
    /\ up /\ crashes < MaxCrashes
    /\ up' = FALSE
    /\ running' = {}
    /\ crashes' = crashes + 1
    /\ UNCHANGED <<offer, countersigned, state, consumed, now,
                   startCount, startTime, stmtCount>>

Restart ==
    /\ ~up
    /\ up' = TRUE
    /\ UNCHANGED <<offer, countersigned, state, consumed, running, now,
                   crashes, startCount, startTime, stmtCount>>

\* After restart: a persisted Running agreement with no live execution MUST
\* end as Failed(interrupted). It MUST NOT be re-run (architecture §7.7).
Recover(a) ==
    /\ up /\ state[a] = "Running" /\ a \notin running
    /\ SetState(a, "Failed")
    /\ stmtCount' = [stmtCount EXCEPT ![a] = @ + 1]
    /\ UNCHANGED <<offer, countersigned, consumed, running, up, now, crashes,
                   startCount, startTime>>

Tick ==
    /\ now < MaxTime
    /\ now' = now + 1
    /\ UNCHANGED <<offer, countersigned, state, consumed, running, up,
                   crashes, startCount, startTime, stmtCount>>

-----------------------------------------------------------------------------
Next ==
    \/ \E a \in Agreements :
          \/ Accept(a) \/ Reject(a) \/ Expire(a) \/ Reserve(a)
          \/ CancelBeforeStart(a) \/ Start(a) \/ Recover(a)
          \/ \E o \in RunOutcomes : Finish(a, o)
    \/ Crash \/ Restart \/ Tick

Fairness ==
    /\ WF_vars(Restart)
    /\ \A a \in Agreements :
          /\ WF_vars(\E o \in RunOutcomes : Finish(a, o))
          /\ WF_vars(Recover(a))

Spec == Init /\ [][Next]_vars /\ Fairness

-----------------------------------------------------------------------------
(* INV-1: no adapter starts execution without a VEA that is dual-signed,  *)
(* valid at start time, unconsumed, grant-covered and policy-permitted.    *)
(* "Unconsumed" is expressed as: started at most once.                     *)
INV1 ==
    \A a \in Agreements :
        startCount[a] > 0 =>
            /\ startCount[a] = 1
            /\ offer[a].reqSig /\ countersigned[a]
            /\ offer[a].grant /\ offer[a].policy
            /\ offer[a].nbf <= startTime[a] /\ startTime[a] <= offer[a].exp

(* INV-2 (safety part): an agreement has exactly one Execution Statement   *)
(* if it was started and has reached a terminal state, and none otherwise. *)
INV2 ==
    \A a \in Agreements :
        stmtCount[a] =
            IF startCount[a] = 1 /\ state[a] \in Terminal THEN 1 ELSE 0

(* Terminal states are absorbing.                                          *)
TerminalAbsorbing ==
    [][\A a \in Agreements : state[a] \in Terminal => state'[a] = state[a]]_vars

(* INV-2 (liveness part): every started agreement eventually has its       *)
(* statement, given weak fairness and a bounded number of crashes.         *)
EvidenceLiveness ==
    \A a \in Agreements : (startCount[a] = 1) ~> (stmtCount[a] = 1)

-----------------------------------------------------------------------------
(* Reachability checks. Each of these is EXPECTED TO BE VIOLATED; a       *)
(* violation shows the corresponding behaviour is reachable, so the        *)
(* invariants above are not vacuously true. Used by lifecycle_reach.cfg.   *)
NeverStarted     == \A a \in Agreements : startCount[a] = 0
NeverCompleted   == \A a \in Agreements : state[a] /= "Completed"
NeverInterrupted == \A a \in Agreements :
                        ~(state[a] = "Failed" /\ crashes > 0 /\ startCount[a] = 1)
=============================================================================
