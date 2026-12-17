"""Integration checks for the documented JSON contract. Requires python-jsonschema."""

import copy
import json
import os
from pathlib import Path
import shutil
import subprocess as sp
import sys
import tempfile

from jsonschema import Draft202012Validator

CLI = Path(__file__).resolve().parents[1]
SCHEMA = json.loads((CLI.parent / "docs/report-v4.schema.json").read_text())


def main():
    binary = Path(sys.argv[1]).resolve() if len(sys.argv) > 1 else shutil.which("cargo-borrowmap")
    if not binary:
        raise SystemExit("Pass the installed cargo-borrowmap executable as the first argument")
    Draft202012Validator.check_schema(SCHEMA)
    validate = Draft202012Validator(SCHEMA)

    def report(project, *options, status=1):
        command = [binary, *options, "--json", "--", "--offline"]
        run = sp.run(command, cwd=project, capture_output=True)
        if run.returncode != status:
            raise RuntimeError(run.stderr.decode())
        output = json.loads(run.stdout)
        validate.validate(output)
        assert not output.get('scratch_warning'), output.get('scratch_warning')
        assert 0 <= output['scratch_bytes'] <= output['invocation']['cache_mib'] * 1024**2
        assert output['scratch_evicted_bytes'] >= 0
        assert all(m.endswith('Cargo.toml') and not Path(m).is_absolute() for m in output['member_manifests'])
        for case in output["cases"]:
            for fix in case["fixes"]:
                if fix.get("advisory"):
                    assert not fix["edits"] and fix["patch"] and not fix.get("number")
                else:
                    assert fix["modified_files"] == sorted({e["file"] for e in fix["edits"]})
        saved = json.loads((project / "target/borrowmap/latest.json").read_text())
        if saved != output:
            raise ValueError("JSON and on-disk report diverged")
        return output

    with tempfile.TemporaryDirectory() as work:
        os.environ["XDG_STATE_HOME"] = str(Path(work) / "state")
        demo = Path(work) / "demo"
        shutil.copytree(CLI / "fixtures/store-workspace", demo, ignore=shutil.ignore_patterns("target"))
        sp.run(["git","init","-q"], cwd=demo, check=True)
        sp.run(["git","add","."], cwd=demo, check=True)
        sp.run(["git","-c","user.name=Test","-c","user.email=test@example.com",
                "-c","commit.gpgSign=false","commit","-qm","fixture"], cwd=demo, check=True)
        result = report(demo, "--verify-tests")
        # Check the repository quick start against its actual files. The
        # packaged Rust ledger test uses an independent temporary workspace.
        (case,) = result["cases"]
        assert case["lens"]["defined"] == "store/src/pricing.rs:10:8"
        assert case["id"] == "app/src/report.rs:6:5:E0502"
        assert [f["class"] for f in case["fixes"]] == [4, 2, 1]
        assert len(result["tests"]["failures"]) == 1
        for fix in case["fixes"]:
            tests = fix["tests"]
            assert fix["check"] == "ok" and not tests["incomplete"]
            assert tests["before_failures"] == tests["after_failures"] == result["tests"]["failures"]
        assert result["git"]["dirty"] is False
        assert "--verify-tests" in result["by"]["command"]
        assert result["invocation"]["test_scope"] == "selected"
        assert result["invocation"]["test_timeout"] == 300
        assert set(result["selection"]["selected"]) == {"app", "store"}
        assert result["tests"]["by_kind"]["unit"]["failed"] == 1
        assert result["tests"]["failure_details"][0]["package"] == "store"
        for damage in ("status", "hash", "source", "tests", "blocked", "scope", "timeout", "lost", "review", "default", "counter", "advice"):
            changed = copy.deepcopy(result)
            fix = changed["cases"][0]["fixes"][0]
            if damage == "status":
                fix["check"] = "partial"
            if damage == "hash":
                fix["edits"][0]["hash"] = "truncated"
            if damage == "source":
                fix["edits"][0]["original"] = "unwanted full buffer"
            if damage == "blocked":
                fix["tier"] = "blocked"
            if damage == "scope":
                fix["unchecked_dependents"] = ["worker"]
            if damage == "tests":
                fix["tests"]["new_failures"] = 1
            if damage == "timeout":
                fix["tests"]["timed_out"] = True
            if damage == "lost":
                fix["tests"]["lost_features"] = ["lib/payments"]
            if damage == "review":
                fix["review_id"] = "r1"
            if damage == "advice":
                fix["advisory"] = "Review only"
            if damage == "default":
                fix["configuration_checks"] = [dict(result="regression", package="app", features="default", command="cargo check")]
            if damage == "counter":
                fix["tests"]["by_kind"]["unit"]["passed"] = -1
            if validate.is_valid(changed):
                raise ValueError(f"Undetected invalid numbered patch ({damage})")
        with (demo / "app/src/main.rs").open("a") as source:
            source.write("// tracked change\n")
        assert report(demo, "-p", "store", status=0)["git"]["dirty"] is True
        sample = Path(work) / "sample"
        (sample / "src").mkdir(parents=True)
        (sample / "Cargo.toml").write_text("[package]\nname='sample'\nversion='0.1.0'\nedition='2021'\n")
        source = sample / "src/lib.rs"
        source.write_text("pub fn bad(x:&Option<String>)->String{x.unwrap()}")
        report(sample)
        source.write_text("fn a(s:&String)->String{s.clone() + &*s} fn b(s:&String)->String{*s} fn c(s:&String)->String{*s}")
        report(sample)
        source.write_text("pub fn f()->bool{1}")
        report(sample, status=3)
        source.write_text("pub fn owned(x:String)->String{x.clone()}")
        audit = report(sample, "audit", "--verify-tests", status=0)
        if audit["cases"][0]["category"] != "copy":
            raise ValueError("Expected a checked copy omission")
        for action, state in ((["apply", "1"], "applied"), (["undo"], "undone")):
            sp.run([binary, *action, "--report", audit["report_id"]], cwd=sample,
                   check=True, capture_output=True)
            saved = json.loads((sample / "target/borrowmap/latest.json").read_bytes())
            validate.validate(saved)
            assert saved["application"]["state"] == state and saved["application"]["numbers"] == [1]
        source.write_text("pub fn length(x:&mut String)->usize { x.len() }")
        advisory = report(sample, "audit", "--public", status=0)
        first = advisory["cases"][0]["fixes"][0]
        assert first["review_id"] == "r1" and first["tier"] == "blocked"
        assert first["advisory"] and advisory["audit_counts"]["findings"] == 1
        source.write_text("pub fn owned(x:String)->String{x.clone()}")
        comparison = report(sample, "audit", "--matrix", "--verify-tests", status=0)
        assert comparison["matrix"]["review_only"]
        candidate = comparison["cases"][0]["fixes"][0]
        assert candidate["permission"] == "review-only"
        candidate["permission"] = "can-apply"
        assert not validate.is_valid(comparison), "matrix unexpectedly granted edit eligibility"
    print("Schema checks passed for fixes, coverage, recovery, unrelated errors, audit and matrix.")


if __name__ == "__main__":
    main()
