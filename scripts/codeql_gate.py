"""Fails when CodeQL found something of high or critical severity that nobody has looked at.

Accepted findings are listed below by rule and file, each with its reason. SECURITY_AUDIT.md says more."""
import glob
import json
import sys

ACCEPTED: dict[tuple[str, str], str] = {
    ("rust/disabled-certificate-check", "crates/server/tests/strangers.rs"): "a test that plays the attacker, against a server it started",
    ("rust/unsafe-deserialization", "crates/engine/src/lib.rs"): "serde fills in plain fields of a fixed type; JSON can't create anything else",
    ("rust/cleartext-logging", "crates/engine/src/find.rs"): "the message of a failed test, about made-up film names",
}

bad = 0
for path in glob.glob(f"{sys.argv[1]}/**/*.sarif", recursive=True):
    for run in json.load(open(path, encoding="utf-8"))["runs"]:
        parts = [run["tool"]["driver"], *run["tool"].get("extensions", [])]
        rules = {r["id"]: r.get("properties", {}) for p in parts for r in p.get("rules", [])}
        for x in run["results"]:
            at = x["locations"][0]["physicalLocation"]
            file, line = at["artifactLocation"]["uri"], at.get("region", {}).get("startLine")
            score = float(rules.get(x["ruleId"], {}).get("security-severity", 0))
            why = ACCEPTED.get((x["ruleId"], file))
            print(f"{score:4} {x['ruleId']} {file}:{line} {x['message']['text'][:160]}" + (f"  (accepted: {why})" if why else ""))
            bad += score >= 7 and not why
print(f"{bad} serious findings")
sys.exit(bool(bad))
