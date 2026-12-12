"""Run the Swift host with one extracted executable and the shared fake providers."""
import json
import os
from pathlib import Path
import select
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
    build = ["swift", "build", "--package-path", "examples/swift", "--scratch-path", home / "build"]
    subprocess.run([*build, "-Xswiftc", "-warnings-as-errors"], check=True)
    path = subprocess.check_output([*build, "--show-bin-path"], text=True).strip()
    shutil.copy2(Path(path) / "MaintenanceDemo", demo)
    fixture = home / "provider"
    subprocess.run(["rustc", "--edition=2024", "tests/fixtures/cli.rs", "-o", fixture], check=True)
    first = home / ".local/bin"
    other = home / "shadow"
    release = home / ".local/share/claude/versions"
    for path in (first, other, release):
        path.mkdir(parents=True)
    env = {"HOME": str(home), "PATH": str(first), "MAINTENANCE_FIXTURE_AGENT": "codex"}
    shutil.copy2(fixture, first / "codex")
    subprocess.run(["swift", "test", "--scratch-path", home / "client-build",
                    "--filter", "packagedTool", "-Xswiftc", "-warnings-as-errors"],
                   env={**os.environ, "MAINTENANCE_SWIFT_TEST_HOME": str(home)}, check=True)
    failure, _ = invoke("unknown", code=1)
    assert failure["error"] == "unsupported"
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
            assert child.returncode == 1 and out, (child.returncode, out, err)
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
    # Host-owned login, independent of the update path and of any live account.
    login = ["claude-code", "--external-login", "--remembered-launcher", saved]
    changed, _ = invoke(*login, answer="yes\n", code=1)
    assert changed["error"] == "target_changed"
    login += ["--search-dir", str(first)]
    for flags in [["--update"], ["--first-working"], ["--login-timeout-ms", "0"]]:
        assert invoke(*login, *flags, code=1)[0]["error"] == "usage"
    assert invoke("codex", "--login-timeout-ms", "5", code=1)[0]["error"] == "usage"
    declined, _ = invoke(*login, answer="no\n")
    assert declined == {"authentication": "required"}
    env["MAINTENANCE_FIXTURE_MODE"] = "unknown"
    assert invoke(*login, answer="yes\n", code=1)[0]["error"] == "manual_login"
    del env["MAINTENANCE_FIXTURE_MODE"]
    assert not (home / "logins").exists()

    # Another client finished sign-in while consent was pending. Skip the child.
    with subprocess.Popen([demo, binary, *login], env=env, stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True) as child:
        assert select.select([child.stderr], [], [], 15)[0]
        assert "Type yes" in child.stderr.readline()
        (home / "authorized").touch()
        out, err = child.communicate(input="yes\n", timeout=15)
        assert child.returncode == 0 and json.loads(out)["authentication"] == "authenticated", (out, err)
        assert not (home / "logins").exists()
        (home / "authorized").unlink()

    # Replace a release behind the same launcher during consent. Even the
    # replacement's status command must not execute under the old approval.
    with subprocess.Popen([demo, binary, *login], env=env, stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True) as child:
        assert select.select([child.stderr], [], [], 15)[0]
        assert "Type yes" in child.stderr.readline()
        replacement = release / "replacement"
        replacement.write_text('#!/bin/sh\necho ran > "$HOME/unapproved"\n')
        replacement.chmod(0o755)
        replacement.replace(release / "fixture")
        out, err = child.communicate(input="yes\n", timeout=15)
        assert child.returncode == 1 and json.loads(out)["error"] == "target_changed", (out, err)
        assert not (home / "unapproved").exists()
        (release / "fixture").unlink()
        shutil.copy2(fixture, release / "fixture")

    # The command succeeded but moved its own release. Never credit the new copy.
    shutil.copy2(fixture, replacement)
    env["MAINTENANCE_FIXTURE_MODE"] = "move-release"
    changed, log = invoke(*login, answer="yes\n", code=1)
    assert changed.get("error") == "target_changed", (changed, log, replacement.exists())
    assert (home / "authorized").exists() and not replacement.exists()
    (home / "authorized").unlink()

    for reason in ["stopping", "timeout"]:
        # The previous update also used this fixture and its readiness marker.
        (home / "tree-ready").unlink(missing_ok=True)
        env["MAINTENANCE_FIXTURE_MODE"] = "hold-login"
        if reason == "stopping":
            with subprocess.Popen([demo, binary, *login], env=env, stdin=subprocess.PIPE,
                                  stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True) as child:
                child.stdin.write("yes\n")
                child.stdin.flush()
                deadline = time.monotonic() + 15
                while not (home / "tree-ready").exists():
                    assert child.poll() is None and time.monotonic() < deadline, "no login child"
                    time.sleep(0.02)
                child.send_signal(signal.SIGINT)
                out, err = child.communicate(timeout=15)
                assert child.returncode == 1 and json.loads(out) == {
                    "error": "shutdown", "reason": "stopping"}, (out, err)
        else:
            failure, _ = invoke(*login, "--login-timeout-ms", "1500", answer="yes\n", code=1)
            assert failure == {"error": "timeout"}, failure
        assert (home / "tree-ready").exists()
        for name in ["helper-pid", "updater-pid"]:
            try:
                os.kill(int((home / name).read_text()), 0)
            except ProcessLookupError:
                continue
            raise AssertionError(f"{name} survived {reason}")

    for mode in ["login-fails", "no-credentials"]:
        env["MAINTENANCE_FIXTURE_MODE"] = mode
        status, log = invoke(*login, answer="yes\n", code=1)
        assert status == {"authentication": "required"} and "Verifying" in log, (status, log)
    env["MAINTENANCE_FIXTURE_MODE"] = "login-environment"
    status, log = invoke(*login, answer="yes\n")
    assert (home / "env-ok").exists()
    assert status == {"authentication": "authenticated"} and "login-v1-" not in log
    del env["MAINTENANCE_FIXTURE_MODE"]
    status, log = invoke(*login, answer="yes\n")
    assert status == {"authentication": "authenticated"} and "Type yes" not in log
    assert (home / "logins").read_text() == "attempt\n" * 3
    (home / "authorized").unlink()
    env["MAINTENANCE_FIXTURE_AGENT"] = "codex"
    custom = home / "pinned codex"
    shutil.copy2(fixture, custom)
    env["AGENT_CLI_CODEX_PATH"] = str(custom)
    assert invoke("codex", "--external-login", answer="yes\n")[0] == {"authentication": "authenticated"}
    assert (home / "logins").read_text() == "attempt\n" * 4
    print("Swift host passed with both isolated providers")
