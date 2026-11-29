-------------------------------- MODULE vcx --------------------------------
(***************************************************************************)
(* QAI Verifiable Computational Exchange: system model with an adversary. *)
(* Draft v0.1 (Phase 0 review).                                            *)
(*                                                                         *)
(* Two executors (e1, e2), one requester/coordinator, two agreements:      *)
(*   a1, assigned to e1;                                                   *)
(*   a2, assigned to e2, which supersedes a1 and may be offered only after *)
(*       the requester abandons a1.                                        *)
(*                                                                         *)
(* Adversary: injects unauthenticated offers; replays every offer ever     *)
(* sent (messages are never removed); revokes grants; substitutes the      *)
(* artifact the store serves; partitions executors from the requester;     *)
(* crashes executors and the coordinator; and controls every executor in   *)
(* Malicious, which may sign any statement with its own key.               *)
(*                                                                         *)
(* Cryptography is modelled symbolically: only e can produce a statement   *)
(* "by e", and only the requester can produce an authenticated offer.      *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS Malicious, MaxTime, MaxCrashes, MaxPartitions

Executors  == {"e1", "e2"}
Agreements == {"a1", "a2"}
Exec(a)    == IF a = "a1" THEN "e1" ELSE "e2"
Honest     == Executors \ Malicious
NBF == 0
EXP == 1        \* validity window [0, 1]; MaxTime >= 2 makes expiry reachable

Terminal    == {"Completed", "Failed", "Cancelled", "TimedOut", "Rejected", "Expired"}
RunOutcomes == {"Completed", "Failed", "Cancelled", "TimedOut"}
EStates     == {"None", "Accepted", "Reserved", "Running"} \cup Terminal

OfferMsg == [ag : Agreements, auth : BOOLEAN]   \* auth: requester-signed
Stmt     == [ag : Agreements, by : Executors, outcome : RunOutcomes,
             art : {"good", "evil"}]           \* art: digest of what was loaded
NoLog    == [via |-> "none", grant |-> FALSE, t |-> 0, art |-> "none"]

VARIABLES
    now,         \* model clock
    msgs,        \* every offer ever sent or injected (enables replay)
    grantOK,     \* a -> grant still valid (may be revoked, never restored)
    served,      \* a -> artifact the content store serves for a's digest
    est,         \* e -> a -> executor-side state (persisted; GC may reset to "None")
    via,         \* e -> a -> kind of offer that created the record
    consumed,    \* e -> consumed agreement-ids (persisted, never GC'd; B5)
    running,     \* e -> agreements whose adapter is executing (volatile)
    up,          \* e -> executor process alive
    part,        \* e -> partitioned from the requester
    crashes, partitions,
    starts,      \* e -> a -> adapter starts (history)
    startLog,    \* e -> a -> conditions observed at start (history)
    hstmt,       \* e -> a -> statements emitted by an honest executor
    stmts,       \* all statements in existence (honest and forged)
    delivered,   \* statements the requester has received
    req,         \* a -> requester view
    coordUp,     \* requester/coordinator process alive
    selected     \* agreements whose result the requester chose

vars == <<now, msgs, grantOK, served, est, via, consumed, running, up, part,
          crashes, partitions, starts, startLog, hstmt, stmts, delivered,
          req, coordUp, selected>>

ExecVars  == <<est, via, consumed, running, starts, startLog, hstmt>>
WorldVars == <<msgs, grantOK, served, part, partitions>>
ReqVars   == <<delivered, req, coordUp, selected>>

TypeOK ==
    /\ now \in 0..MaxTime
    /\ msgs \subseteq OfferMsg
    /\ grantOK \in [Agreements -> BOOLEAN]
    /\ served \in [Agreements -> {"good", "evil"}]
    /\ est \in [Executors -> [Agreements -> EStates]]
    /\ via \in [Executors -> [Agreements -> {"none", "auth", "forged"}]]
    /\ consumed \in [Executors -> SUBSET Agreements]
    /\ running \in [Executors -> SUBSET Agreements]
    /\ up \in [Executors -> BOOLEAN]
    /\ part \in [Executors -> BOOLEAN]
    /\ stmts \subseteq Stmt
    /\ delivered \subseteq stmts
    /\ req \in [Agreements -> {"idle", "offered", "abandoned", "expired", "done"}]
    /\ coordUp \in BOOLEAN
    /\ selected \subseteq Agreements

Init ==
    /\ now = 0
    /\ msgs = {}
    /\ grantOK \in [Agreements -> BOOLEAN]
    /\ served = [a \in Agreements |-> "good"]
    /\ est = [e \in Executors |-> [a \in Agreements |-> "None"]]
    /\ via = [e \in Executors |-> [a \in Agreements |-> "none"]]
    /\ consumed = [e \in Executors |-> {}]
    /\ running = [e \in Executors |-> {}]
    /\ up = [e \in Executors |-> TRUE]
    /\ part = [e \in Executors |-> FALSE]
    /\ crashes = 0
    /\ partitions = 0
    /\ starts = [e \in Executors |-> [a \in Agreements |-> 0]]
    /\ startLog = [e \in Executors |-> [a \in Agreements |-> NoLog]]
    /\ hstmt = [e \in Executors |-> [a \in Agreements |-> 0]]
    /\ stmts = {}
    /\ delivered = {}
    /\ req = [a \in Agreements |-> "idle"]
    /\ coordUp = TRUE
    /\ selected = {}

(* The verifier's CLAIMED-EXECUTION rule (B1, B2): the statement names the *)
(* agreement, is signed by the agreed executor, and reports the agreed     *)
(* workload digest as loaded.                                              *)
Accepts(a, s) == s.ag = a /\ s.by = Exec(a) /\ s.art = "good"

SetEst(e, a, v) == est' = [est EXCEPT ![e][a] = v]
Emit(e, a, o, art) ==
    /\ hstmt' = [hstmt EXCEPT ![e][a] = @ + 1]
    /\ stmts' = stmts \cup {[ag |-> a, by |-> e, outcome |-> o, art |-> art]}

-----------------------------------------------------------------------------
(* Requester / coordinator                                                 *)

SendOffer(a) ==
    /\ coordUp /\ req[a] = "idle" /\ now <= EXP
    /\ a = "a1" \/ req["a1"] = "abandoned"
    /\ msgs' = msgs \cup {[ag |-> a, auth |-> TRUE]}
    /\ req' = [req EXCEPT ![a] = "offered"]
    /\ UNCHANGED <<now, grantOK, served, part, partitions, ExecVars, up, crashes,
                   stmts, delivered, coordUp, selected>>

\* The requester sees only silence; it cannot tell a crash from a partition.
Abandon(a) ==
    /\ coordUp /\ req[a] = "offered"
    /\ part[Exec(a)] \/ ~up[Exec(a)]
    /\ req' = [req EXCEPT ![a] = "abandoned"]
    /\ UNCHANGED <<now, WorldVars, ExecVars, up, crashes, stmts, delivered, coordUp, selected>>

ReqExpire(a) ==
    /\ coordUp /\ req[a] = "offered" /\ now > EXP
    /\ req' = [req EXCEPT ![a] = "expired"]
    /\ UNCHANGED <<now, WorldVars, ExecVars, up, crashes, stmts, delivered, coordUp, selected>>

Deliver(s) ==
    /\ coordUp /\ s \in stmts \ delivered /\ ~part[s.by]
    /\ delivered' = delivered \cup {s}
    /\ UNCHANGED <<now, WorldVars, ExecVars, up, crashes, stmts, req, coordUp, selected>>

\* Requester policy: the first acceptable completed result wins. A late
\* result for an abandoned or expired agreement is still valid evidence.
Select(a) ==
    /\ coordUp /\ req[a] \in {"offered", "abandoned", "expired"}
    /\ selected = {}
    /\ \E s \in delivered : Accepts(a, s) /\ s.outcome = "Completed"
    /\ selected' = selected \cup {a}
    /\ req' = [req EXCEPT ![a] = "done"]
    /\ UNCHANGED <<now, WorldVars, ExecVars, up, crashes, stmts, delivered, coordUp>>

CoordCrash ==
    /\ coordUp /\ crashes < MaxCrashes
    /\ coordUp' = FALSE /\ crashes' = crashes + 1
    /\ UNCHANGED <<now, WorldVars, ExecVars, up, stmts, delivered, req, selected>>

CoordRestart ==
    /\ ~coordUp /\ coordUp' = TRUE
    /\ UNCHANGED <<now, WorldVars, ExecVars, up, crashes, stmts, delivered, req, selected>>

-----------------------------------------------------------------------------
(* Adversary                                                               *)

InjectForged(a) ==
    /\ msgs' = msgs \cup {[ag |-> a, auth |-> FALSE]}
    /\ UNCHANGED <<now, grantOK, served, part, partitions, ExecVars, up, crashes,
                   stmts, ReqVars>>

Revoke(a) ==
    /\ grantOK[a]
    /\ grantOK' = [grantOK EXCEPT ![a] = FALSE]
    /\ UNCHANGED <<now, msgs, served, part, partitions, ExecVars, up, crashes,
                   stmts, ReqVars>>

Substitute(a) ==
    /\ served[a] = "good"
    /\ served' = [served EXCEPT ![a] = "evil"]
    /\ UNCHANGED <<now, msgs, grantOK, part, partitions, ExecVars, up, crashes,
                   stmts, ReqVars>>

Partition(e) ==
    /\ ~part[e] /\ partitions < MaxPartitions
    /\ part' = [part EXCEPT ![e] = TRUE] /\ partitions' = partitions + 1
    /\ UNCHANGED <<now, msgs, grantOK, served, ExecVars, up, crashes, stmts, ReqVars>>

Heal(e) ==
    /\ part[e]
    /\ part' = [part EXCEPT ![e] = FALSE]
    /\ UNCHANGED <<now, msgs, grantOK, served, partitions, ExecVars, up, crashes,
                   stmts, ReqVars>>

\* A malicious executor signs a "completed" statement for any agreement,
\* without executing anything.
Forge(e, a) ==
    /\ e \in Malicious
    /\ stmts' = stmts \cup {[ag |-> a, by |-> e, outcome |-> "Completed", art |-> "good"]}
    /\ UNCHANGED <<now, WorldVars, ExecVars, up, crashes, ReqVars>>

-----------------------------------------------------------------------------
(* Honest executor                                                         *)

\* Only requester-signed offers addressed to e are processed. Offers that
\* fail authentication are dropped WITHOUT creating state (ADR-0018).
RecvOffer(e, a) ==
    /\ e \in Honest /\ up[e] /\ ~part[e]
    /\ Exec(a) = e
    /\ est[e][a] = "None"
    /\ [ag |-> a, auth |-> TRUE] \in msgs
    /\ SetEst(e, a, IF grantOK[a] /\ now <= EXP /\ a \notin consumed[e]
                    THEN "Accepted" ELSE "Rejected")
    /\ via' = [via EXCEPT ![e][a] = "auth"]
    /\ UNCHANGED <<now, WorldVars, consumed, running, starts, startLog, hstmt,
                   up, crashes, stmts, ReqVars>>

Reserve(e, a) ==
    /\ e \in Honest /\ up[e] /\ est[e][a] = "Accepted"
    /\ SetEst(e, a, "Reserved")
    /\ UNCHANGED <<now, WorldVars, via, consumed, running, starts, startLog, hstmt,
                   up, crashes, stmts, ReqVars>>

ExecExpire(e, a) ==
    /\ e \in Honest /\ up[e] /\ est[e][a] \in {"Accepted", "Reserved"} /\ now > EXP
    /\ SetEst(e, a, "Expired")
    /\ UNCHANGED <<now, WorldVars, via, consumed, running, starts, startLog, hstmt,
                   up, crashes, stmts, ReqVars>>

\* Start re-checks validity, consumption and the grant, then hashes the
\* artifact as loaded (B2). Consuming the id and entering Running commit
\* atomically (ADR-0011).
StartGood(e, a) ==
    /\ e \in Honest /\ up[e] /\ est[e][a] = "Reserved"
    /\ NBF <= now /\ now <= EXP
    /\ a \notin consumed[e]
    /\ grantOK[a]
    /\ served[a] = "good"
    /\ SetEst(e, a, "Running")
    /\ consumed' = [consumed EXCEPT ![e] = @ \cup {a}]
    /\ running' = [running EXCEPT ![e] = @ \cup {a}]
    /\ starts' = [starts EXCEPT ![e][a] = @ + 1]
    /\ startLog' = [startLog EXCEPT ![e][a] =
                      [via |-> via[e][a], grant |-> grantOK[a], t |-> now, art |-> served[a]]]
    /\ UNCHANGED <<now, WorldVars, via, hstmt, up, crashes, stmts, ReqVars>>

\* Loaded digest differs from the agreed one: refuse, consume the id, and
\* emit a Failed statement reporting the digest actually loaded.
RefuseSubstituted(e, a) ==
    /\ e \in Honest /\ up[e] /\ est[e][a] = "Reserved"
    /\ NBF <= now /\ now <= EXP
    /\ a \notin consumed[e]
    /\ grantOK[a]
    /\ served[a] = "evil"
    /\ SetEst(e, a, "Failed")
    /\ consumed' = [consumed EXCEPT ![e] = @ \cup {a}]
    /\ Emit(e, a, "Failed", "evil")
    /\ UNCHANGED <<now, WorldVars, via, running, starts, startLog, up, crashes, ReqVars>>

Finish(e, a, o) ==
    /\ e \in Honest /\ up[e] /\ a \in running[e] /\ o \in RunOutcomes
    /\ SetEst(e, a, o)
    /\ running' = [running EXCEPT ![e] = @ \ {a}]
    /\ Emit(e, a, o, "good")
    /\ UNCHANGED <<now, WorldVars, via, consumed, starts, startLog, up, crashes, ReqVars>>

Crash(e) ==
    /\ up[e] /\ crashes < MaxCrashes
    /\ up' = [up EXCEPT ![e] = FALSE]
    /\ running' = [running EXCEPT ![e] = {}]
    /\ crashes' = crashes + 1
    /\ UNCHANGED <<now, WorldVars, est, via, consumed, starts, startLog, hstmt,
                   stmts, ReqVars>>

Restart(e) ==
    /\ ~up[e] /\ up' = [up EXCEPT ![e] = TRUE]
    /\ UNCHANGED <<now, WorldVars, ExecVars, crashes, stmts, ReqVars>>

Recover(e, a) ==
    /\ e \in Honest /\ up[e] /\ est[e][a] = "Running" /\ a \notin running[e]
    /\ SetEst(e, a, "Failed")
    /\ Emit(e, a, "Failed", "good")
    /\ UNCHANGED <<now, WorldVars, via, consumed, running, starts, startLog, up,
                   crashes, ReqVars>>

\* Finished records may be deleted at any time. Consumed ids are kept.
GC(e, a) ==
    /\ e \in Honest /\ est[e][a] \in Terminal
    /\ SetEst(e, a, "None")
    /\ via' = [via EXCEPT ![e][a] = "none"]
    /\ UNCHANGED <<now, WorldVars, consumed, running, starts, startLog, hstmt,
                   up, crashes, stmts, ReqVars>>

Tick ==
    /\ now < MaxTime /\ now' = now + 1
    /\ UNCHANGED <<WorldVars, ExecVars, up, crashes, stmts, ReqVars>>

-----------------------------------------------------------------------------
Next ==
    \/ \E a \in Agreements :
          \/ SendOffer(a) \/ Abandon(a) \/ ReqExpire(a) \/ Select(a)
          \/ InjectForged(a) \/ Revoke(a) \/ Substitute(a)
    \/ \E s \in stmts : Deliver(s)
    \/ CoordCrash \/ CoordRestart \/ Tick
    \/ \E e \in Executors :
          \/ Partition(e) \/ Heal(e) \/ Crash(e) \/ Restart(e)
          \/ \E a \in Agreements :
                \/ Forge(e, a) \/ RecvOffer(e, a) \/ Reserve(e, a) \/ ExecExpire(e, a)
                \/ StartGood(e, a) \/ RefuseSubstituted(e, a) \/ Recover(e, a) \/ GC(e, a)
                \/ \E o \in RunOutcomes : Finish(e, a, o)

\* Fairness for honest processes and the clock only. No fairness for the
\* adversary: partitions need not heal.
Fairness ==
    /\ WF_vars(Tick) /\ WF_vars(CoordRestart)
    /\ \A a \in Agreements : WF_vars(ReqExpire(a))
    /\ \A e \in Executors :
          /\ WF_vars(Restart(e))
          /\ \A a \in Agreements :
                /\ WF_vars(\E o \in RunOutcomes : Finish(e, a, o))
                /\ WF_vars(Recover(e, a))

Spec == Init /\ [][Next]_vars /\ Fairness

-----------------------------------------------------------------------------
(* SAFETY                                                                  *)

\* S1 Unauthorized execution: an honest executor starts only agreements
\* addressed to it, created from an authenticated offer, with a valid grant
\* at start time, inside the validity window.
NoUnauthorizedExec ==
    \A e \in Honest, a \in Agreements :
        starts[e][a] > 0 =>
            /\ Exec(a) = e
            /\ startLog[e][a].via = "auth"
            /\ startLog[e][a].grant
            /\ NBF <= startLog[e][a].t /\ startLog[e][a].t <= EXP

\* S2 Duplicate execution (B5), despite replay, crashes and GC.
NoDuplicateExec == \A e \in Honest, a \in Agreements : starts[e][a] <= 1

\* S3 Workload substitution (B2).
NoSubstitutedExec ==
    \A e \in Honest, a \in Agreements : starts[e][a] > 0 => startLog[e][a].art = "good"

\* S4 At most one statement per agreement per honest executor (INV-2 safety).
HonestStatementOnce == \A e \in Honest, a \in Agreements : hstmt[e][a] <= 1

\* S5 Evidence soundness for honest executors: a statement the verifier
\* accepts as a completed execution of an agreement assigned to an honest
\* executor really reflects a start by that executor. Forged statements by
\* malicious nodes, or by a compromised coordinator (which holds no executor
\* key), cannot satisfy Accepts for someone else's agreement.
HonestEvidenceSound ==
    \A a \in Agreements :
        Exec(a) \in Honest =>
            \A s \in stmts :
                (Accepts(a, s) /\ s.outcome = "Completed") => starts[Exec(a)][a] = 1

\* S6 Partition and supersession: the requester selects at most one result.
AtMostOneSelected == Cardinality(selected) <= 1

\* S7 A selected result is backed by an accepted, delivered statement.
SelectedIsBacked ==
    \A a \in selected : \E s \in delivered : Accepts(a, s) /\ s.outcome = "Completed"

(* LIVENESS                                                                *)

\* L1 Every start by an honest executor eventually yields its statement,
\* even if the partition never heals (statement emission is local).
HonestEvidenceLiveness ==
    \A e \in Honest, a \in Agreements : (starts[e][a] = 1) ~> (hstmt[e][a] = 1)

\* L2 The requester never waits forever on an offer.
RequesterDecides ==
    \A a \in Agreements :
        (req[a] = "offered") ~> (req[a] \in {"abandoned", "expired", "done"})

-----------------------------------------------------------------------------
(* EXPECTED VIOLATION: a signed statement is not proof of execution.       *)
(* With a malicious executor, the verifier accepts a "completed" statement *)
(* for the executor's own agreement although nothing ran (architecture     *)
(* §7.6: CLAIMED-EXECUTION does not establish that execution occurred).    *)
ClaimIsProof ==
    \A s \in stmts :
        (Accepts(s.ag, s) /\ s.outcome = "Completed") => starts[s.by][s.ag] = 1

(* REACHABILITY: each is EXPECTED TO BE VIOLATED, showing the scenario is  *)
(* actually exercised by the model.                                        *)
NeverReplayRejected   == \A e \in Executors, a \in Agreements :
                            ~(a \in consumed[e] /\ est[e][a] = "Rejected")
NeverSubstitutionSeen == \A s \in stmts : s.art /= "evil"
NeverRevokedRefused   == \A a \in Agreements : ~(~grantOK[a] /\ est[Exec(a)][a] = "Expired")
NeverExpiredOffer     == \A e \in Executors, a \in Agreements : est[e][a] /= "Expired"
NeverForgedRejected   == \A s \in stmts : ~(s.by \in Malicious /\ ~Accepts(s.ag, s))
NeverLateEvidence     == ~(req["a1"] = "abandoned" /\ \E s \in delivered : s.ag = "a1")
NeverCoordDownRunning == ~(~coordUp /\ \E e \in Executors : running[e] /= {})
NeverAbandoned        == \A a \in Agreements : req[a] /= "abandoned"
NeverSuccessorChosen  == "a2" \notin selected
=============================================================================
