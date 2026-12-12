"""Run the Swift host with one extracted executable and the shared fake providers."""
import json
import os
from pathlib import Path
import shutil
import signal
import subprocess
import sys
import tempfile
import time


def invoke(*args, answer="", code=0):
    run = subprocess.run([demo, binary, *args], input=answer, env=env,
                         timeout=20, text=True, capture_output=True, check=False)
    assert run.returncode == code, (run.returncode, run.stdout, run.stderr)
    assert "private-marker" not in run.stdout + run.stderr
    return json.loads(run.stdout), run.stderr


with tempfile.TemporaryDirectory() as directory:
    home = Path(directory).resolve()
    demo = home / "Swift host"
    binary = home / "Bundled tool"
    shutil.copy2(Path(sys.argv[1]).resolve(), binary)
    subprocess.run(["swiftc", "-warnings-as-errors", "-module-cache-path", home / "cache",
                    "examples/swift/Maintenance.swift", "examples/swift/main.swift",
                    "-o", demo], check=True)
    fixture = home / "provider"
    subprocess.run(["rustc", "--edition=2024", "tests/fixtures/cli.rs", "-o", fixture], check=True)
    first = home / ".local/bin"
    other = home / "shadow"
    release = home / ".local/share/claude/versions"
    for path in (first, other, release):
        path.mkdir(parents=True)
    env = {"HOME": str(home), "PATH": str(first), "MAINTENANCE_FIXTURE_AGENT": "codex"}
    shutil.copy2(fixture, first / "codex")
    failure, _ = invoke("unknown", code=1)
    assert failure["error"] == "failed" and "unknown adapter" in failure["detail"]
    env["MAINTENANCE_FIXTURE_MODE"] = "invalid-version"
    broken, _ = invoke("codex")
    assert broken["probe"]["kind"] == "version_invalid"
    del env["MAINTENANCE_FIXTURE_MODE"]
    codex, _ = invoke("codex")
    assert codex["authentication"] == "required" and codex["action"] == "ready"
    env["MAINTENANCE_FIXTURE_AGENT"] = "claude"
    shutil.copy2(fixture, release / "fixture")
    launcher = first / "claude"
    launcher.symlink_to(release / "fixture")
    shutil.copy2(fixture, other / "claude")
    status, _ = invoke("claude-code")
    assert status["can_update"] and status["authentication"] == "required"
    saved = status["launch"]["executable"]
    assert saved == str(launcher)
    request = ["claude-code", "--remembered-launcher", saved, "--update"]
    env["PATH"] = os.pathsep.join([str(other), str(first)])
    changed, _ = invoke(*request, answer="yes\n", code=1)
    assert changed["error"] == "target_changed" and changed["launcher_change"]["reason"] == "mismatch"
    # An unreadable version in the first directory must not hide a good second copy.
    shadow = other / "claude"
    shadow.write_text("#!/bin/sh\nexit 7\n")
    shadow.chmod(0o755)
    inventory = json.loads(subprocess.check_output([binary, "discover", "claude-code"], env=env))
    # Never execute a developer's real CLI found in a built-in system directory.
    if all(Path(c["launch"]["executable"]).is_relative_to(home) for c in inventory["candidates"]):
        selected, _ = invoke("claude-code", "--first-working")
        assert selected["launch"]["executable"] == saved and selected["can_update"]
    invalid, _ = invoke(*request, "--first-working", code=1)
    assert invalid["error"] == "usage"
    shutil.copy2(fixture, shadow)
    request += ["--search-dir", str(first)]
    invoke(*request, answer="no\n")
    assert not (home / "updated").exists()
    env["AGENT_CLI_CLAUDE_PATH"] = saved
    manual, _ = invoke(*request, answer="yes\n", code=1)
    assert manual["manual_reason"] == "custom_path"
    del env["AGENT_CLI_CLAUDE_PATH"]

    # Signal only once the fake updater and its child exist. The host sends cancel over stdin.
    env["MAINTENANCE_FIXTURE_MODE"] = "hold"
    with subprocess.Popen([demo, binary, *request], env=env, stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True) as child:
        try:
            child.stdin.write("yes\n")
            child.stdin.flush()
            deadline = time.monotonic() + 15
            while not (home / "tree-ready").exists():
                assert child.poll() is None and time.monotonic() < deadline, "update did not start"
                time.sleep(0.02)
            child.send_signal(signal.SIGINT)
            out, err = child.communicate(timeout=15)
            cancelled = json.loads(out)
            assert child.returncode == 1 and cancelled["error"] == "shutdown", (out, err)
            assert cancelled["reason"] == "stopping" and cancelled["category"] == "cancellation"
        finally:
            if child.poll() is None:
                child.kill()
    del env["MAINTENANCE_FIXTURE_MODE"]
    assert not (home / "updated").exists()
    # Deliberately unmet minimum produces exit 1 with a valid update and fresh check.
    result, progress = invoke(*request, "--minimum", "99.0.0", answer="yes\n", code=1)
    assert result["action"] == "update" and result["verification"]["meets_minimum"] is False
    assert result["verification"]["installation"]["version"] == "2.1.90"
    assert result["launch"]["executable"] == saved
    assert 'progress "update"' in progress and 'progress "verify"' in progress
    assert (home / "updated").exists() and not (home / "logins").exists()
    print("Swift host passed with both isolated providers")
