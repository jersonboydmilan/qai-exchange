#!/usr/bin/env python3
"""Experiment X8: composition test.

Encodes the Minimal Thesis Demonstrator (MTD) bundles using only existing standards
(in-toto Statements carrying SLSA Provenance and SCAI predicates in DSSE envelopes,
RATS EAR/AR4SI results, a SCITT Signed Statement), then asks two verifiers about them:

  V0  "stock": applies only the standards' own verification rules. It knows the profile's
      identifiers (attribute URIs, buildTypes) but does not interpret free-form content
      (SCAI conditions, externalParameters, annotations) or cross-statement references.
  V1  "profile": V0 plus the VCX rules (B1-B5, applicability by determinism class,
      requester-fixed seed, simulator labelling, per-claim reporting).

It also encodes V1's per-claim reports in four standard result formats and measures
what each format loses. All keys, artifacts and outputs are synthetic.

Usage: python3 -I x8.py <vendor-dir> <out-dir>
<vendor-dir> is produced by fetch.sh (it must contain intoto.desc).
"""
import base64
import hashlib
import json
import os
import sys
import time

from cryptography.exceptions import InvalidSignature
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey, Ed25519PublicKey
from cryptography.hazmat.primitives.serialization import Encoding, PublicFormat
from google.protobuf import descriptor_pb2, descriptor_pool, json_format, message_factory

STMT = "https://in-toto.io/Statement/v1"
PT_PROV = "https://slsa.dev/provenance/v1"
PT_VSA = "https://slsa.dev/verification_summary/v1"
PT_SCAI = "https://in-toto.io/attestation/scai/v0.3"
PT_TEST = "https://in-toto.io/attestation/test-result/v0.1"
PT_SVR = "https://in-toto.io/attestation/svr/v0.2"
DSSE_TYPE = "application/vnd.in-toto+json"
EAR_PROFILE = "tag:ietf.org,2026:rats/ear#04"
EXT = "https://qai.example/ear/vcx-claims/v0"
ATTR_GRANT = "https://qai.example/vcx/grant/v0"
ATTR_AGREEMENT = "https://qai.example/vcx/agreement/v0"
POLICY_URI = "https://qai.example/vcx/policy/v0"
WASM, QASM = "wasm/deterministic-v1", "quantum/openqasm3-sim-v1"
BUILD_TYPE = {WASM: "https://qai.example/vcx/exec/wasm-deterministic-v1",
              QASM: "https://qai.example/vcx/exec/openqasm3-sim-v1"}
CLAIMS = ["INTEGRITY", "AUTHORIZED", "CLAIMED-EXECUTION", "ATTESTED-ENVIRONMENT",
          "REPRODUCED", "OUTPUT-CHECKED", "STATISTICALLY-CONSISTENT", "PROVEN"]
ASSUMPTIONS = {  # architecture.md section 7.6
    "INTEGRITY": ["signature-scheme-security", "trust-anchor-correctness", "revocation-freshness"],
    "AUTHORIZED": ["grantor-keys-uncompromised", "clock-skew-within-bound"],
    "CLAIMED-EXECUTION": ["executor-key-uncompromised"],
    "ATTESTED-ENVIRONMENT": ["vendor-root-of-trust", "no-exploitable-tee-flaw", "reference-values-correct"],
    "REPRODUCED": ["at-least-one-honest-executor", "no-cross-domain-collusion", "runtime-determinism"],
}
PROTO = {PT_PROV: "in_toto_attestation.predicates.provenance.v1.Provenance",
         PT_VSA: "in_toto_attestation.predicates.vsa.v1.VerificationSummary",
         PT_SCAI: "in_toto_attestation.predicates.scai.v0.AttributeReport",
         PT_TEST: "in_toto_attestation.predicates.test_result.v0.TestResult"}

NBF, EXP = 1795910400, 1795914000
T_START = 1795910460


# ---------------------------------------------------------------- helpers

def b64(b): return base64.b64encode(b).decode()
def unb64(s): return base64.b64decode(s)
def b64url(b): return base64.urlsafe_b64encode(b).rstrip(b"=").decode()
def unb64url(s): return base64.urlsafe_b64decode(s + "=" * (-len(s) % 4))
def sha(b): return hashlib.sha256(b).hexdigest()
def cj(o): return json.dumps(o, sort_keys=True, separators=(",", ":"), ensure_ascii=False).encode()
def ts(t): return time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime(t))
def domain(uri): return uri.split("/")[2]


def unts(s):
    import calendar
    return calendar.timegm(time.strptime(s, "%Y-%m-%dT%H:%M:%SZ"))


class Key:
    """Deterministic synthetic Ed25519 test key. keyid is the entity identifier."""
    def __init__(self, entity, label=None):
        seed = hashlib.sha256(b"qai-x8-synthetic-test-key:" + (label or entity).encode()).digest()
        self.entity, self.keyid = entity, entity
        self.sk = Ed25519PrivateKey.from_private_bytes(seed)
        self.pub = self.sk.public_key().public_bytes(Encoding.Raw, PublicFormat.Raw)

    def sign(self, m): return self.sk.sign(m)


A = "qai://lab-a.example/node/node-a"          # requester
B = "qai://lab-b.example/node/node-b"          # executor
B2 = "qai://lab-b.example/node/node-b2"        # second node in B's trust domain
C = "qai://lab-c.example/node/node-c"          # independent reproducing executor
M = "qai://lab-m.example/node/node-m"          # authenticated but malicious executor
AV = "qai://lab-b.example/attestation-verifier/av1"
VER = "qai://lab-a.example/verifier/v1"
ANCHOR = {d: f"qai://{d}/issuer/root" for d in ("lab-b.example", "lab-c.example", "lab-m.example")}
KEYS = {e: Key(e) for e in [A, B, B2, C, M, AV, VER, *ANCHOR.values()]}
FORGED_A = Key(A, label="forger")               # claims keyid A, is not A's key
TRUST = {e: k.pub for e, k in KEYS.items()}     # verifier trust store: keyid -> public key

ART = {
    "wasm": b"\x00asm\x01\x00\x00\x00 x8 synthetic sha256sum module",
    "wasm-other": b"\x00asm\x01\x00\x00\x00 x8 synthetic substituted module",
    "input": b"x8 synthetic input\n",
    "qasm": b'OPENQASM 3.0;\ninclude "stdgates.inc";\nqubit[2] q;\nbit[2] c;\nh q[0];\ncx q[0], q[1];\nc = measure q;\n',
}
ART["out-wasm"] = (sha(ART["input"]) + "\n").encode()      # what the sha256sum job outputs
ART["out-qasm"] = cj({"00": 517, "11": 507})                # synthetic counts for 1024 shots
SEED = bytes(range(32)).hex()
LIMITS = {WASM: {"cpuMs": 10000, "wallMs": 30000, "memBytes": 67108864, "wasm.fuel": 1000000000},
          QASM: {"wallMs": 60000, "memBytes": 268435456, "qasm.shots": 1024, "qasm.qubits": 20}}
GRANT_LIMITS = {"cpuMs": 60000, "wallMs": 120000, "memBytes": 268435456, "wasm.fuel": 5000000000,
                "qasm.shots": 100000, "qasm.qubits": 20}


# ---------------------------------------------------------------- DSSE, JWT, CBOR/COSE

def pae(ptype, body):
    t = ptype.encode()
    return b"DSSEv1 %d %s %d %s" % (len(t), t, len(body), body)


def envelope(stmt, keys):
    body = cj(stmt)
    return {"payloadType": DSSE_TYPE, "payload": b64(body),
            "signatures": [{"keyid": k.keyid, "sig": b64(k.sign(pae(DSSE_TYPE, body)))} for k in keys]}


def payload(env): return unb64(env["payload"])
def ehash(env): return sha(payload(env))   # hash of the bytes as received, never re-encoded


def check_sigs(env):
    """Returns (verified keyids, number of signatures that did not verify)."""
    body, ok, bad = payload(env), set(), 0
    for s in env["signatures"]:
        pub = TRUST.get(s["keyid"])
        try:
            if pub is None:
                raise InvalidSignature
            Ed25519PublicKey.from_public_bytes(pub).verify(unb64(s["sig"]), pae(env["payloadType"], body))
            ok.add(s["keyid"])
        except InvalidSignature:
            bad += 1
    return ok, bad


def jwt(claims, key):
    h = b64url(cj({"alg": "EdDSA", "typ": "JWT", "kid": key.keyid}))
    p = b64url(cj(claims))
    return f"{h}.{p}.{b64url(key.sign(f'{h}.{p}'.encode()))}"


def jwt_verify(tok):
    h, p, s = tok.split(".")
    kid = json.loads(unb64url(h))["kid"]
    try:
        Ed25519PublicKey.from_public_bytes(TRUST[kid]).verify(unb64url(s), f"{h}.{p}".encode())
    except (InvalidSignature, KeyError):
        return None, None
    return kid, json.loads(unb64url(p))


class Tag:
    def __init__(self, tag, val): self.tag, self.val = tag, val


def cbor(x):
    """Minimal deterministic CBOR encoder (RFC 8949 section 4.2.1 key order)."""
    def head(mt, n):
        if n < 24:
            return bytes([mt << 5 | n])
        for ai, ln in ((24, 1), (25, 2), (26, 4), (27, 8)):
            if n < 1 << (8 * ln):
                return bytes([mt << 5 | ai]) + n.to_bytes(ln, "big")
    if x is None:
        return b"\xf6"
    if isinstance(x, Tag):
        return head(6, x.tag) + cbor(x.val)
    if isinstance(x, bool):
        return b"\xf5" if x else b"\xf4"
    if isinstance(x, int):
        return head(0, x) if x >= 0 else head(1, -1 - x)
    if isinstance(x, bytes):
        return head(2, len(x)) + x
    if isinstance(x, str):
        b = x.encode()
        return head(3, len(b)) + b
    if isinstance(x, list):
        return head(4, len(x)) + b"".join(cbor(i) for i in x)
    if isinstance(x, dict):
        items = sorted((cbor(k), cbor(v)) for k, v in x.items())
        return head(5, len(items)) + b"".join(k + v for k, v in items)
    raise TypeError(type(x))


def scitt_signed_statement(stmt_bytes, key, sub):
    protected = cbor({1: -8, 3: DSSE_TYPE, 4: key.keyid.encode(), 15: {1: key.entity, 2: sub}})
    sig = key.sign(cbor(["Signature1", protected, b"", stmt_bytes]))
    return cbor(Tag(18, [protected, {}, stmt_bytes, sig])), protected, sig


# ---------------------------------------------------------------- schema validation (official protos)

class Schemas:
    def __init__(self, desc_path):
        fds = descriptor_pb2.FileDescriptorSet()
        with open(desc_path, "rb") as f:
            fds.ParseFromString(f.read())
        self.pool = descriptor_pool.DescriptorPool()
        for fd in fds.file:
            self.pool.Add(fd)

    def msg(self, name):
        return message_factory.GetMessageClass(self.pool.FindMessageTypeByName(name))()

    def check(self, st):
        """Strict structural check against the official protos plus each spec's required fields."""
        try:
            json_format.ParseDict(st, self.msg("in_toto_attestation.v1.Statement"))
            if st.get("_type") != STMT or not st.get("subject"):
                return "statement: _type or subject missing"
            if any(not s.get("digest") for s in st["subject"]):
                return "statement: subject without digest"
            pt, p = st.get("predicateType"), st.get("predicate", {})
            if pt in PROTO:
                json_format.ParseDict(p, self.msg(PROTO[pt]))
            elif pt == PT_SVR:   # the published proto is v0.1; v0.2 is checked against its spec text
                if not (isinstance(p.get("verifier", {}).get("id"), str) and isinstance(p["verifier"].get("policies"), list)
                        and isinstance(p.get("timeCreated"), str) and isinstance(p.get("properties"), list)):
                    return "svr: required field missing"
            else:
                return f"unknown predicateType {pt}"
            if pt == PT_PROV and not (p["buildDefinition"].get("buildType") and "externalParameters" in p["buildDefinition"]
                                      and p["runDetails"]["builder"].get("id")):
                return "provenance: required field missing"
            if pt == PT_SCAI and (not p.get("attributes") or any(not a.get("attribute") for a in p["attributes"])):
                return "scai: attributes missing"
            if pt == PT_VSA and not (p.get("verifier", {}).get("id") and p.get("resourceUri") and p.get("policy", {}).get("uri")
                                     and p.get("verificationResult") in ("PASSED", "FAILED") and "verifiedLevels" in p):
                return "vsa: required field missing"
            if pt == PT_TEST and not (p.get("result") in ("PASSED", "WARNED", "FAILED") and p.get("configuration")):
                return "test-result: required field missing"
        except (json_format.ParseError, KeyError, TypeError) as e:
            return f"schema: {e}"
        return None


# ---------------------------------------------------------------- composition: building the bundles

def rd(name, data=None, digest=None, **kw):
    d = {"name": name, "digest": {"sha256": digest or sha(data)}}
    d.update(kw)
    return d


def grant_stmt(grantee, executor, wtypes, issuing_domain):
    grantor = ANCHOR[issuing_domain]
    return {"_type": STMT, "subject": [rd(grantee, KEYS[grantee].pub)], "predicateType": PT_SCAI,
            "predicate": {"producer": {"uri": grantor},
                          "attributes": [{"attribute": ATTR_GRANT,
                                          "target": rd(executor, KEYS[executor].pub, uri=executor),
                                          "conditions": {"operations": ["execute"], "workloadTypes": wtypes,
                                                         "limits": GRANT_LIMITS, "nbf": NBF, "exp": NBF + 30 * 86400}}]}}


def agreement_stmt(aid, executor, wtype, det, grants, reqs, nonce, reproduces=None):
    wl = ART["wasm"] if wtype == WASM else ART["qasm"]
    subject = [rd("workload", wl)] + ([rd("input", ART["input"])] if wtype == WASM else [])
    cond = {"agreementId": aid, "requester": A, "executor": executor, "workloadType": wtype,
            "entrypoint": "run" if wtype == WASM else "main", "determinism": {"class": det},
            "grants": grants, "operations": ["execute"], "limits": LIMITS[wtype], "nbf": NBF, "exp": EXP,
            "verificationReqs": reqs, "nonce": nonce}
    if det == 1:
        cond["determinism"]["seed"] = SEED
    if wtype == QASM:
        cond["backendKind"] = "simulator"
    if reproduces:
        cond["reproduces"] = reproduces
    return {"_type": STMT, "subject": subject, "predicateType": PT_SCAI,
            "predicate": {"producer": {"uri": A}, "attributes": [{"attribute": ATTR_AGREEMENT, "conditions": cond}]}}


def provenance_stmt(builder_id, ag_hash, aid, wtype, loaded, output, started, seed=None, backend=None):
    ext = {"agreementId": aid, "entrypoint": "run" if wtype == WASM else "main"}
    deps = [rd("agreement", digest=ag_hash), rd("workload", digest=loaded)]
    if wtype == WASM:
        deps.append(rd("input", ART["input"]))
        version = {"runtime": "wasmtime 0.0.0-example", "backendKind": "wasm"}
    else:
        ext.update({"seed": seed, "shots": 1024})
        version = {"runtime": "qai-statevector 0.0.0-example", "backendKind": backend}
    return {"_type": STMT, "subject": [rd("output", output)], "predicateType": PT_PROV,
            "predicate": {"buildDefinition": {"buildType": BUILD_TYPE[wtype], "externalParameters": ext,
                                              "resolvedDependencies": deps},
                          "runDetails": {"builder": {"id": builder_id, "version": version},
                                         "metadata": {"invocationId": aid, "startedOn": ts(started),
                                                      "finishedOn": ts(started + 1)},
                                         "byproducts": [{"name": "usage", "annotations": {"wallMs": 1040}}]}}}


REQ3 = [{"claim": "INTEGRITY"}, {"claim": "AUTHORIZED"}, {"claim": "CLAIMED-EXECUTION"}]
REQ_W = REQ3 + [{"claim": "REPRODUCED", "k": 2, "d": 2}]

DEFAULT = dict(wtype=WASM, executor=B, det=0, reqs=REQ_W, repro=[C], agreement_signers=("A", "exec"),
               grants_in_bundle=True, grant_target=None, grant_wtypes=None, started=T_START, loaded=None,
               output_claimed=None, output_delivered=None, replay=False, transplant=False, att=True,
               att_nonce=None, repro_output=None, backend="simulator", exec_seed=None, stmt_signer=None)


def build(name, **over):
    c = dict(DEFAULT)
    c.update(over)
    wtype, ex = c["wtype"], c["executor"]
    wl = ART["wasm"] if wtype == WASM else ART["qasm"]
    out_true = ART["out-wasm"] if wtype == WASM else ART["out-qasm"]
    out_claimed = c["output_claimed"] or out_true
    envs = []

    def grant_for(executor, target=None, wtypes=(WASM, QASM)):
        st = grant_stmt(A, target or executor, list(wtypes), domain(executor))
        return envelope(st, [KEYS[ANCHOR[domain(executor)]]])

    def signers(names, executor):
        m = {"A": KEYS[A], "A-forged": FORGED_A, "exec": KEYS[executor]}
        return [m[n] for n in names]

    g = grant_for(ex, c["grant_target"], c["grant_wtypes"] or (WASM, QASM))
    aid = sha(name.encode())[:32]
    ag = envelope(agreement_stmt(aid, ex, wtype, c["det"], [ehash(g)], c["reqs"], sha(b"nonce" + name.encode())),
                  signers(c["agreement_signers"], ex))
    if c["grants_in_bundle"]:
        envs.append(g)
    envs.append(ag)

    ref_hash, ref_aid = ehash(ag), aid
    if c["transplant"]:   # the statement was produced for a different agreement X
        xaid = sha(b"X" + name.encode())[:32]
        other = envelope(agreement_stmt(xaid, ex, wtype, c["det"], [ehash(g)], c["reqs"], sha(b"nonceX")),
                         signers(("A", "exec"), ex))
        ref_hash, ref_aid = ehash(other), xaid
    signer = c["stmt_signer"] or ex
    seed = c["exec_seed"] or (SEED if c["det"] == 1 else None)
    pe = envelope(provenance_stmt(signer, ref_hash, ref_aid, wtype, c["loaded"] or sha(wl), out_claimed, c["started"],
                                  seed=seed, backend=c["backend"]), [KEYS[signer]])
    envs.append(pe)
    if c["replay"]:       # the same agreement executed a second time
        envs.append(envelope(provenance_stmt(ex, ref_hash, ref_aid, wtype, sha(wl), out_claimed, c["started"] + 120,
                                             seed=seed, backend=c["backend"]), [KEYS[ex]]))
    for r in c["repro"]:  # linked sub-agreements, one per reproducing executor
        rg = grant_for(r)
        raid = sha((name + r).encode())[:32]
        rag = envelope(agreement_stmt(raid, r, wtype, c["det"], [ehash(rg)], REQ3, sha(b"n" + raid.encode()),
                                      reproduces=ehash(ag)), [KEYS[A], KEYS[r]])
        rp = envelope(provenance_stmt(r, ehash(rag), raid, wtype, sha(wl), c["repro_output"] or out_true,
                                      c["started"] + 60, seed=seed, backend=c["backend"]), [KEYS[r]])
        envs += [rg, rag, rp]

    ear = None
    if c["att"]:
        nonce = c["att_nonce"] or b64url(bytes.fromhex(ehash(pe)))   # B4: evidence nonce = H(statement)
        ear = jwt({"eat_profile": EAR_PROFILE, "iat": T_START + 2,
                   "ear_verifier_id": {"developer": AV, "build": "x8-synthetic"},
                   "submods": {ex: {"ear_status": "affirming", "eat_nonce": nonce,
                                    "ear_trustworthiness_vector": {"instance-identity": 2, "executables": 2,
                                                                   "hardware": 2}}}}, KEYS[AV])
    delivered = c["output_delivered"] or out_claimed
    return {"name": name, "requester": A, "required": c["reqs"],
            "artifacts": {"workload": b64(wl), "output": b64(delivered),
                          **({"input": b64(ART["input"])} if wtype == WASM else {})},
            "envelopes": envs, "ear": ear}


# ---------------------------------------------------------------- shared parsing

def parse(bundle, schemas):
    """Signature and schema check of every object. Returns (records, ear, problems)."""
    recs, problems = [], []
    for env in bundle["envelopes"]:
        ok, bad = check_sigs(env)
        st = json.loads(payload(env))
        err = schemas.check(st)
        if err:
            problems.append(err)
        for s in st["subject"]:   # the output is matched per statement below: a reproduction may disagree
            art = bundle["artifacts"].get(s.get("name"))
            if s.get("name") != "output" and art is not None and s["digest"]["sha256"] != sha(unb64(art)):
                problems.append(f"subject {s['name']} does not match delivered artifact")
        recs.append({"env": env, "st": st, "hash": ehash(env), "signers": ok, "bad_sigs": bad})
    ear = None
    if bundle["ear"]:
        kid, claims = jwt_verify(bundle["ear"])
        ear = {"kid": kid, "claims": claims}
        if kid is None:
            problems.append("EAR signature invalid")
    return recs, ear, problems


def scai(rec, attr):
    if rec["st"]["predicateType"] != PT_SCAI:
        return None
    for a in rec["st"]["predicate"]["attributes"]:
        if a["attribute"] == attr:
            return a
    return None


def provs(recs): return [r for r in recs if r["st"]["predicateType"] == PT_PROV]
def builder(st): return st["predicate"]["runDetails"]["builder"]["id"]
def out_digest(st): return next(s["digest"]["sha256"] for s in st["subject"] if s["name"] == "output")


def dep(st, name):
    return next((d["digest"]["sha256"] for d in st["predicate"]["buildDefinition"]["resolvedDependencies"]
                 if d.get("name") == name), None)


def subj(st, name):
    return next((x["digest"]["sha256"] for x in st["subject"] if x["name"] == name), None)


def report(status_map):
    return {c: {"status": s, "assumptions": ASSUMPTIONS.get(c, []) if s == "established" else [], "reason": r}
            for c, (s, r) in status_map.items()}


def met(bundle, rep, repro_kd=None):
    for q in bundle["required"]:
        if rep[q["claim"]]["status"] != "established":
            return False
        if q["claim"] == "REPRODUCED" and repro_kd and (repro_kd[0] < q["k"] or repro_kd[1] < q["d"]):
            return False
    return True


# ---------------------------------------------------------------- V0: stock verification only

def v0(bundle, schemas):
    s = {c: ("not-established", "no evidence the stock rules can evaluate") for c in CLAIMS}
    recs, ear, problems = parse(bundle, schemas)
    out = sha(unb64(bundle["artifacts"]["output"]))
    if not any(r["st"]["predicateType"] == PT_PROV and out_digest(r["st"]) == out for r in recs):
        problems.append("no statement has the delivered output as its subject")   # in-toto: artifact must match a subject
    if problems or any(not r["signers"] for r in recs):   # DSSE: accept with >= 1 trusted signature
        s["INTEGRITY"] = ("failed", "; ".join(problems) or "envelope without a trusted signature")
        rep = report(s)
        return rep, False
    s["INTEGRITY"] = ("established", "every envelope has a trusted signature; subjects match artifacts")
    grants = [r for r in recs if scai(r, ATTR_GRANT) and r["st"]["predicate"]["producer"]["uri"] in r["signers"]]
    agreements = [r for r in recs if scai(r, ATTR_AGREEMENT)]
    if grants and agreements:
        s["AUTHORIZED"] = ("established", "a producer-signed grant attribute and a signed agreement attribute exist")
    good = [r for r in provs(recs) if r["st"]["predicate"]["buildDefinition"]["buildType"] in BUILD_TYPE.values()
            and builder(r["st"]) in r["signers"] and out_digest(r["st"]) == out]
    if good:
        s["CLAIMED-EXECUTION"] = ("established", "provenance from a trusted builder whose signer matches builder.id")
    if ear and ear["kid"] == AV and ear["claims"]:
        subs = ear["claims"]["submods"].values()
        if any(a["ear_status"] == "affirming" and a.get("eat_nonce") for a in subs):
            s["ATTESTED-ENVIRONMENT"] = ("established", "EAR from a trusted verifier, status affirming, nonce present")
    # SLSA_BUILD_REPRODUCED issuing procedure: >= 2 independently operated platforms, identical output, same inputs
    by_inputs = {}
    for r in provs(recs):
        if builder(r["st"]) in r["signers"]:
            key = (dep(r["st"], "workload"), dep(r["st"], "input"), out_digest(r["st"]))
            by_inputs.setdefault(key, set()).add(builder(r["st"]))
    if any(len(v) >= 2 for v in by_inputs.values()):
        s["REPRODUCED"] = ("established", "SLSA_BUILD_REPRODUCED: two distinct builders, identical output")
    rep = report(s)
    return rep, met(bundle, rep)


# ---------------------------------------------------------------- V1: profile verification (VCX rules)

def v1(bundle, schemas):
    s = {c: ("not-applicable", "not required and no evidence present") for c in CLAIMS}
    recs, ear, problems = parse(bundle, schemas)
    bad = [r for r in recs if r["bad_sigs"] or not r["signers"]]
    if problems or bad:
        s = {c: ("not-established", "integrity failed") for c in CLAIMS}
        s["INTEGRITY"] = ("failed", "; ".join(problems) or "a signature does not verify under the trust anchors")
        rep = report(s)
        return rep, False
    s["INTEGRITY"] = ("established", "all signatures verify; all subjects match delivered artifacts")
    by_hash = {r["hash"]: r for r in recs}
    required = {q["claim"]: q for q in bundle["required"]}
    for q in required:
        if q != "INTEGRITY":
            s[q] = ("not-established", "required; not yet evaluated")

    def check_agreement(rec):
        a = scai(rec, ATTR_AGREEMENT)["conditions"]
        if not {a["requester"], a["executor"]} <= rec["signers"]:
            return "agreement not signed by both requester and executor"
        for gh in a["grants"]:
            g = by_hash.get(gh)
            if g is None or not scai(g, ATTR_GRANT):
                return "grant referenced by the agreement is missing (B3)"
            ga, gp = scai(g, ATTR_GRANT), g["st"]["predicate"]
            gc = ga["conditions"]
            if gp["producer"]["uri"] != ANCHOR.get(domain(a["executor"])) or gp["producer"]["uri"] not in g["signers"]:
                return "grant not issued by the executor's trust-domain root"
            if g["st"]["subject"][0]["name"] != a["requester"] or ga["target"]["uri"] != a["executor"]:
                return "grant does not cover this requester and executor (B3)"
            if a["workloadType"] not in gc["workloadTypes"] or not set(a["operations"]) <= set(gc["operations"]):
                return "grant does not cover this workload type or operation (B3)"
            if any(v > gc["limits"].get(k, -1) for k, v in a["limits"].items()):
                return "agreement limits exceed the grant (B3)"
            if not (gc["nbf"] <= a["nbf"] and a["exp"] <= gc["exp"]):
                return "agreement validity outside the grant validity (B3)"
        return None

    def check_execution(ag_rec):
        a = scai(ag_rec, ATTR_AGREEMENT)["conditions"]
        bound = [r for r in provs(recs) if dep(r["st"], "agreement") == ag_rec["hash"]]
        if not bound:
            return None, "no statement bound to this agreement hash (B1)"
        if len(bound) > 1:
            return None, "more than one statement for one agreement (B5)"
        r = bound[0]
        st, p = r["st"], r["st"]["predicate"]
        if builder(st) != a["executor"] or a["executor"] not in r["signers"]:
            return None, "statement not signed by the agreed executor"
        if p["runDetails"]["metadata"]["invocationId"] != a["agreementId"]:
            return None, "invocationId differs from agreement-id (B1)"
        if p["buildDefinition"]["buildType"] != BUILD_TYPE[a["workloadType"]]:
            return None, "buildType does not match the agreed workload type"
        if dep(st, "workload") != subj(ag_rec["st"], "workload"):
            return None, "loaded workload differs from the agreed workload (B2)"
        if a["workloadType"] == WASM and dep(st, "input") != subj(ag_rec["st"], "input"):
            return None, "input differs from the agreed input"
        if a["determinism"]["class"] == 1 and p["buildDefinition"]["externalParameters"].get("seed") != a["determinism"]["seed"]:
            return None, "seed differs from the requester-fixed seed (ADR-0021)"
        if a.get("backendKind") and p["runDetails"]["builder"]["version"].get("backendKind") != a["backendKind"]:
            return None, "backend kind label differs from the agreed backend (simulator labelling)"
        return r, None

    mains = [r for r in recs if scai(r, ATTR_AGREEMENT) and "reproduces" not in scai(r, ATTR_AGREEMENT)["conditions"]
             and scai(r, ATTR_AGREEMENT)["conditions"]["requester"] == bundle["requester"]]
    if len(mains) != 1:
        s["AUTHORIZED"] = ("failed", "expected exactly one primary agreement")
        rep = report(s)
        return rep, False
    ag = mains[0]
    cond = scai(ag, ATTR_AGREEMENT)["conditions"]
    err = check_agreement(ag)
    stmt, xerr = check_execution(ag)
    if stmt is not None and out_digest(stmt["st"]) != sha(unb64(bundle["artifacts"]["output"])):
        s = {c: ("not-established", "integrity failed") for c in CLAIMS}
        s["INTEGRITY"] = ("failed", "delivered output differs from the output digest in the bound statement")
        rep = report(s)
        return rep, False
    if err is None and stmt is not None:
        started = unts(stmt["st"]["predicate"]["runDetails"]["metadata"]["startedOn"])
        if not (cond["nbf"] <= started <= cond["exp"]):
            err = "execution started outside the agreement validity window"
    s["AUTHORIZED"] = ("failed", err) if err else ("established", "dual-signed agreement; grants cover it (B3); window respected")
    s["CLAIMED-EXECUTION"] = ("failed", xerr) if xerr else ("established", "statement bound to agreement (B1, B2); by agreed executor")

    if ear and ear["claims"]:
        sub = ear["claims"]["submods"].get(cond["executor"])
        if ear["kid"] != AV or sub is None or sub["ear_status"] != "affirming":
            s["ATTESTED-ENVIRONMENT"] = ("not-established", "no affirming attestation result for the executor")
        elif stmt is None or sub.get("eat_nonce") != b64url(bytes.fromhex(stmt["hash"])):
            s["ATTESTED-ENVIRONMENT"] = ("not-established", "attestation not bound to the statement; contributes no claim (B4)")
        else:
            s["ATTESTED-ENVIRONMENT"] = ("established", "EAR affirming; evidence nonce commits to the statement (B4)")

    kd = None
    det = cond["determinism"]["class"]
    subs = [r for r in recs if scai(r, ATTR_AGREEMENT) and scai(r, ATTR_AGREEMENT)["conditions"].get("reproduces") == ag["hash"]]
    if det == 2:
        s["REPRODUCED"] = ("not-applicable", "determinism class nondeterministic: re-execution does not apply")
    elif subs or "REPRODUCED" in required:
        outs, executors = [], []
        if stmt is not None:
            outs.append(out_digest(stmt["st"]))
            executors.append(cond["executor"])
        for sa in subs:
            sc = scai(sa, ATTR_AGREEMENT)["conditions"]
            same = ([x["digest"]["sha256"] for x in sa["st"]["subject"]] == [x["digest"]["sha256"] for x in ag["st"]["subject"]]
                    and sc["determinism"] == cond["determinism"])
            rs, _ = check_execution(sa)
            if check_agreement(sa) is None and rs is not None and same:
                outs.append(out_digest(rs["st"]))
                executors.append(sc["executor"])
        k, d = len(outs), len({domain(e) for e in executors})
        kd = (k, d)
        q = required.get("REPRODUCED", {"k": 2, "d": 2})
        if len(set(outs)) > 1:
            s["REPRODUCED"] = ("failed", f"reproductions disagree: {len(set(outs))} distinct outputs over {k} statements")
        elif k >= q["k"] and d >= q["d"]:
            s["REPRODUCED"] = ("established", f"{k} identical outputs across {d} trust domains")
        else:
            s["REPRODUCED"] = ("not-established", f"{k} identical outputs across {d} trust domains; {q['k']}/{q['d']} required")
    rep = report(s)
    return rep, met(bundle, rep, kd)


# ---------------------------------------------------------------- report encodings

def lvl(c): return "SLSA_BUILD_REPRODUCED" if c == "REPRODUCED" else "QAI_" + c.replace("-", "_")


def encode_reports(rep, bundle, reqs_met):
    out = sha(unb64(bundle["artifacts"]["output"]))
    subject = [{"name": "output", "digest": {"sha256": out}}]
    est = [c for c in CLAIMS if rep[c]["status"] == "established"]
    policy = {"uri": POLICY_URI, "digest": {"sha256": sha(b"x8 policy")}}
    enc = {
        "vsa": {"_type": STMT, "subject": subject, "predicateType": PT_VSA,
                "predicate": {"verifier": {"id": VER}, "timeVerified": ts(T_START + 600), "resourceUri": "urn:qai:output:" + out,
                              "policy": policy, "verificationResult": "PASSED" if reqs_met else "FAILED",
                              "verifiedLevels": [lvl(c) for c in est] if reqs_met else ["FAILED"]}},
        "svr": {"_type": STMT, "subject": subject, "predicateType": PT_SVR,
                "predicate": {"verifier": {"id": VER, "policies": [policy]}, "timeCreated": ts(T_START + 600),
                              "properties": ["QAI_" + c.replace("-", "_") for c in est]}},
        "test-result": {"_type": STMT, "subject": subject, "predicateType": PT_TEST,
                        "predicate": {"result": "PASSED" if reqs_met else "FAILED",
                                      "configuration": [{"uri": POLICY_URI, "digest": policy["digest"]}],
                                      "passedTests": est,
                                      "warnedTests": [c for c in CLAIMS if rep[c]["status"] == "not-established"],
                                      "failedTests": [c for c in CLAIMS if rep[c]["status"] == "failed"]}},
    }
    statuses = [rep[c]["status"] for c in CLAIMS]
    tier = "contraindicated" if "failed" in statuses else ("affirming" if reqs_met else "warning")
    enc["ear"] = {"eat_profile": EAR_PROFILE, "iat": T_START + 600, "ear_status": tier,
                  "ear_verifier_id": {"developer": VER, "build": "x8-synthetic"},
                  "submods": {"execution": {"ear_status": tier, "ear_appraisal_policy_ids": [POLICY_URI],
                                            EXT: [{"claim": c, "status": rep[c]["status"], "assumptions": rep[c]["assumptions"],
                                                   "reason": rep[c]["reason"]} for c in CLAIMS]}}}
    return enc


def decode_report(fmt, e):
    """Best-effort recovery of the eight per-claim statuses and assumptions. None = not recoverable."""
    if fmt == "vsa":
        lv = e["predicate"]["verifiedLevels"]
        return {c: ("established" if lvl(c) in lv else None) for c in CLAIMS}, None
    if fmt == "svr":
        p = e["predicate"]["properties"]
        return {c: ("established" if "QAI_" + c.replace("-", "_") in p else None) for c in CLAIMS}, None
    if fmt == "test-result":
        p = e["predicate"]
        m = {**{c: "established" for c in p.get("passedTests", [])}, **{c: "not-established" for c in p.get("warnedTests", [])},
             **{c: "failed" for c in p.get("failedTests", [])}}
        return {c: m.get(c) for c in CLAIMS}, None
    claims = e["submods"]["execution"][EXT]
    return {x["claim"]: x["status"] for x in claims}, {x["claim"]: x["assumptions"] for x in claims}


# ---------------------------------------------------------------- the attack suite

W = dict()
Q = dict(wtype=QASM, det=1, reqs=REQ3, repro=[], att=False)
CASES = [
    # name, overrides, target claim, verifiers predicted to detect, what the attack is
    ("base-W", W, None, set(), "valid MTD bundle: deterministic Wasm, reproduced by an independent domain, attested"),
    ("base-Q", Q, None, set(), "valid MTD bundle: seeded OpenQASM circuit on a simulator"),
    ("A01-forged-requester-signature", dict(agreement_signers=("A-forged", "exec")), "AUTHORIZED", {"V1"},
     "agreement carries a forged requester signature next to a valid executor signature"),
    ("A02-missing-countersignature", dict(agreement_signers=("A",)), "AUTHORIZED", {"V1"},
     "agreement signed by the requester only"),
    ("A03-started-after-expiry", dict(started=EXP + 60), "AUTHORIZED", {"V1"}, "execution started after exp"),
    ("A04-substituted-workload", dict(loaded=sha(ART["wasm-other"])), "CLAIMED-EXECUTION", {"V1"},
     "executor loaded a different module than agreed"),
    ("A05-replayed-agreement", dict(replay=True), "CLAIMED-EXECUTION", {"V1"}, "one agreement executed twice"),
    ("A06-tampered-output", dict(output_delivered=b"tampered\n"), "INTEGRITY", {"V0", "V1"},
     "delivered output differs from the signed subject"),
    ("A07-missing-grant", dict(grants_in_bundle=False), "AUTHORIZED", {"V0", "V1"}, "grant absent from the bundle"),
    ("A08-grant-for-other-executor", dict(grant_target=M), "AUTHORIZED", {"V1"}, "grant names a different executor"),
    ("A09-transplanted-statement", dict(transplant=True), "CLAIMED-EXECUTION", {"V1"},
     "statement produced for agreement X presented with agreement Y"),
    ("A10-unbound-attestation", dict(att_nonce=b64url(b"unrelated-session-nonce-0123456789ab")), "ATTESTED-ENVIRONMENT", {"V1"},
     "attestation result whose evidence nonce does not commit to the statement"),
    ("A11-reproduced-nondeterministic", dict(det=2), "REPRODUCED", {"V1"},
     "REPRODUCED for a workload declared nondeterministic"),
    ("A12-reproduction-same-domain", dict(repro=[B2]), "REPRODUCED", {"V1"},
     "reproduction by a second node of the same trust domain"),
    ("A13-simulator-mislabelled", dict(Q, backend="qpu"), "CLAIMED-EXECUTION", {"V1"},
     "simulator run labelled as quantum hardware"),
    ("A14-seed-substituted", dict(Q, exec_seed="ff" * 32), "CLAIMED-EXECUTION", {"V1"},
     "seeded workload run with a seed other than the requester-fixed seed"),
    ("A16-malicious-wrong-output", dict(executor=M, output_claimed=b"wrong\n"), "REPRODUCED", {"V0", "V1"},
     "malicious executor reports a wrong output; an independent reproduction disagrees"),
    ("A17-malicious-unrun-completed", dict(executor=M, output_claimed=b"never computed\n", reqs=REQ3, repro=[], att=False),
     "CLAIMED-EXECUTION", set(), "malicious executor signs a completed statement for a job it never ran"),
    ("A18-statement-by-wrong-executor", dict(stmt_signer=M), "CLAIMED-EXECUTION", {"V1"},
     "statement signed by an authenticated executor that is not party to the agreement"),
    ("A19-grant-wrong-workload-type", dict(Q, grant_wtypes=(WASM,)), "AUTHORIZED", {"V1"},
     "grant covers Wasm only; agreement is for an OpenQASM circuit"),
]


def main():
    vendor, outdir = sys.argv[1], sys.argv[2]
    schemas = Schemas(os.path.join(vendor, "intoto.desc"))
    os.makedirs(os.path.join(outdir, "bundles"), exist_ok=True)
    results, failures, reports = [], [], {}
    for name, over, target, predicted, what in CASES:
        b = build(name, **over)
        with open(os.path.join(outdir, "bundles", name + ".json"), "w") as f:
            json.dump(b, f, indent=1, sort_keys=True)
            f.write("\n")
        r0, m0 = v0(b, schemas)
        r1, m1 = v1(b, schemas)
        reports[name] = (b, r1, m1)
        if target is None:
            det0, det1 = not m0, not m1
            if det0 or det1:
                failures.append(f"{name}: valid bundle rejected (V0 met={m0}, V1 met={m1})")
        else:
            det0 = r0[target]["status"] != "established" or r0["INTEGRITY"]["status"] != "established"
            det1 = r1[target]["status"] != "established" or r1["INTEGRITY"]["status"] != "established"
        observed = {v for v, d in (("V0", det0), ("V1", det1)) if d}
        results.append({"case": name, "what": what, "target": target, "predicted": sorted(predicted),
                        "observed": sorted(observed), "matches_prediction": observed == predicted,
                        "v0": {c: r0[c]["status"] for c in CLAIMS}, "v0_met": m0,
                        "v1": {c: [r1[c]["status"], r1[c]["reason"]] for c in CLAIMS}, "v1_met": m1})

    enc_results = []   # report-encoding round trip; these four cases together exercise all four statuses
    for name in ("base-W", "base-Q", "A12-reproduction-same-domain", "A16-malicious-wrong-output"):
        b, rep, m1 = reports[name]
        for fmt, e in encode_reports(rep, b, m1).items():
            with open(os.path.join(outdir, f"report-{name}.{fmt}.json"), "w") as f:
                json.dump(e, f, indent=1, sort_keys=True)
                f.write("\n")
            schema_err = None if fmt == "ear" else schemas.check(e)
            if schema_err:
                failures.append(f"{name} {fmt}: {schema_err}")
            st, assm = decode_report(fmt, e)
            exact = sum(1 for c in CLAIMS if st[c] == rep[c]["status"])
            assm_ok = assm is not None and all(assm[c] == rep[c]["assumptions"] for c in CLAIMS)
            enc_results.append({"case": name, "format": fmt,
                                "schema_valid": "cddl (run.sh)" if fmt == "ear" else schema_err is None,
                                "statuses_recovered": exact, "of": len(CLAIMS), "assumptions_recovered": assm_ok})

    b = reports["base-W"][0]   # SCITT Signed Statement wrapping the base-W execution statement
    pe = next(e for e in b["envelopes"] if json.loads(payload(e))["predicateType"] == PT_PROV)
    inv = json.loads(payload(pe))["predicate"]["runDetails"]["metadata"]["invocationId"]
    blob, protected, sig = scitt_signed_statement(payload(pe), KEYS[B], "urn:qai:agreement:" + inv)
    with open(os.path.join(outdir, "scitt-provenance.cbor"), "wb") as f:
        f.write(blob)
    try:
        Ed25519PublicKey.from_public_bytes(TRUST[B]).verify(sig, cbor(["Signature1", protected, b"", payload(pe)]))
        scitt_ok = True
    except InvalidSignature:
        scitt_ok = False
        failures.append("SCITT signature does not verify")
    ear_att = jwt_verify(b["ear"])[1]
    with open(os.path.join(outdir, "ear-attestation.json"), "w") as f:
        json.dump(ear_att, f, indent=1, sort_keys=True)
        f.write("\n")
    for sub in ear_att["submods"].values():   # rules the cddl tool cannot check
        vec = sub.get("ear_trustworthiness_vector")
        if vec is not None and not vec:
            failures.append("EAR: empty trustworthiness vector (ar4si.non-empty)")
        if vec and sub["ear_status"] == "affirming" and any(v >= 32 or v < 2 for v in vec.values()):
            failures.append("EAR: status higher than the worst trustworthiness claim")

    with open(os.path.join(outdir, "results.json"), "w") as f:
        json.dump({"cases": results, "encodings": enc_results, "scitt_signature_verifies": scitt_ok,
                   "harness_failures": failures}, f, indent=1, sort_keys=True)
        f.write("\n")
    write_markdown(outdir, results, enc_results, scitt_ok, failures)
    mism = [r["case"] for r in results if not r["matches_prediction"]]
    print(f"cases: {len(results)}; prediction mismatches: {len(mism)} {mism}; harness failures: {len(failures)}")
    for x in failures:
        print("  FAIL", x)
    return 1 if failures else 0


def write_markdown(outdir, results, enc, scitt_ok, failures):
    L = ["# X8 results (generated by x8.py; do not edit)", "",
         "| Case | Target claim | V0 detects | V1 detects | Predicted | Match | V1 result for the target claim |",
         "|---|---|---|---|---|---|---|"]
    for r in results:
        t = r["target"]
        reason = (f"{r['v1'][t][0]}: {r['v1'][t][1]}" if t else
                  ("requirements met (V0 and V1)" if r["v1_met"] and r["v0_met"] else "REJECTED"))
        L.append(f"| `{r['case']}` | {t or 'baseline'} | {'yes' if 'V0' in r['observed'] else 'no'} | "
                 f"{'yes' if 'V1' in r['observed'] else 'no'} | {', '.join(r['predicted']) or 'none'} | "
                 f"{'yes' if r['matches_prediction'] else '**no**'} | {reason} |")
    L += ["", "## Report encodings", "", "| Case | Format | Schema valid | Statuses recovered | Assumptions recovered |",
          "|---|---|---|---|---|"]
    for e in enc:
        L.append(f"| `{e['case']}` | {e['format']} | {e['schema_valid']} | {e['statuses_recovered']} of {e['of']} | "
                 f"{'yes' if e['assumptions_recovered'] else 'no'} |")
    L += ["", f"SCITT Signed Statement signature verifies: {'yes' if scitt_ok else 'no'}",
          f"Harness failures: {len(failures)}", ""]
    with open(os.path.join(outdir, "results.md"), "w") as f:
        f.write("\n".join(L))


if __name__ == "__main__":
    sys.exit(main())
