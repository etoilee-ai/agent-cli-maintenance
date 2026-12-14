"""Validate pinned macOS bundles in an isolated arm64 GitHub runner home."""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile

# Reviewed Homebrew cask digests. Never launch the GUI, install, update or log in.
APPS = [
    ("ChatGPT", "26.1209.32027", "8953b2422557bb9b72d8174b7c8475bbb3d36266b88bd142178b6cdfe3b5c29c",
     "codex-cli/bin/codex"),
    ("Codex", "26.623.141536", "d948dc36b8358f5a2924b033fbf08398eea7860dc9e97cb5ab9b354490283a0a", "codex"),
]


def verify(home):
    tool = Path("target/release/agent-cli-maintenance").resolve()
    apps = home / "Applications"
    apps.mkdir()
    env = {"HOME": str(home), "PATH": "/usr/bin:/bin", "CODEX_HOME": str(home / ".codex")}

    def run(op, *args):
        return json.loads(subprocess.check_output([tool, op, "codex", *args], cwd=home,
                                                  env=env, timeout=90))

    for name, version, digest, entry in APPS:
        archive = home / f"{name}.zip"
        url = f"https://persistent.oaistatic.com/codex-app-prod/{name}-darwin-arm64-{version}.zip"
        subprocess.run(["curl", "-fsSL", "--proto", "=https", "--max-time", "180",
                        "-o", archive, url], check=True)
        with archive.open("rb") as stream:
            checksum = hashlib.sha256()
            for chunk in iter(lambda: stream.read(1048576), b""):
                checksum.update(chunk)
            if checksum.hexdigest() != digest:
                raise ValueError(f"Unexpected {name} archive")
        subprocess.run(["ditto", "-x", "-k", archive, apps], check=True, timeout=120)
        bundle = apps / f"{name}.app"
        path = bundle / "Contents/Resources" / entry
        owner = dict(name=name, bundle_id="com.openai.codex", bundle_path=str(bundle),
                     maintenance="parent_application")
        inventory = run("discover")["candidates"]
        candidate = next(c for c in inventory if c["launch"]["executable"] == str(path))
        assert candidate.get("application_owner") == owner, candidate
        desktop = candidate["desktop"]
        assert desktop["publisher"] == "openai" and desktop["maintenance"] == "parent_application", candidate
        assert desktop["kind"] == ("wrapper" if name == "ChatGPT" else "native"), candidate
        relation = candidate["codex_entrypoints"]
        if name == "ChatGPT":
            native = bundle / "Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS/codex"
            assert relation == dict(native=str(native), wrapper=str(path), recommended=False)
            inner = next(c for c in inventory if c["launch"]["executable"] == str(native))
            assert inner["codex_entrypoints"] == dict(relation, recommended=True)
            assert inner["application_owner"] == owner and inner["desktop"]["kind"] == "native"
            assert str(native) not in candidate["aliases"]
            selected = ["--search-dir", inner["search_dir"], "--remembered-launcher", native]
            checked = run("check", *selected, "--probe-timeout-ms", "30000")
            assert checked["verification"]["installation"]["executable"] == str(native)
            assert not checked["can_update"] and checked["application_owner"] == owner
        else:
            assert relation == dict(native=str(path), wrapper=None, recommended=True)
        args = ["--search-dir", candidate["search_dir"], "--remembered-launcher", path]
        plan = run("plan", *args)
        assert plan["application_owner"] == owner and plan["target_key"] is None, plan
        assert not plan["plan"]["automatic"] and not plan["plan"]["commands"], plan
        result = run("check", *args, "--probe-timeout-ms", "30000")
        assert result["desktop"] == plan["desktop"] == desktop
        assert result["application_owner"] == owner and not result["can_update"], result
        assert result["verification"]["installation"]["executable"] == str(path), result
        alias = home / "bin" / "codex"
        alias.parent.mkdir(exist_ok=True)
        alias.symlink_to(path)
        aliased = run("plan", "--search-dir", alias.parent, "--remembered-launcher", alias)
        assert aliased["application_owner"] == owner and not aliased["plan"]["commands"], aliased
        subprocess.run(["swift", "test", "--filter", "signedDesktopSample", "-Xswiftc", "-warnings-as-errors"],
                       env={**os.environ, "DESKTOP_SAMPLE_HOME": str(home), "DESKTOP_SAMPLE_APP": name},
                       check=True, timeout=240)
        alias.unlink()
        if name == "ChatGPT":
            # Break only the wrapper in the disposable fixture. The independently signed
            # nested program remains usable, but the damaged parent loses ownership.
            path.unlink()
            remaining = run("discover")["candidates"]
            assert all(c["launch"]["executable"] != str(path) for c in remaining)
            inner = next(c for c in remaining if c["launch"]["executable"] == str(native))
            assert inner["codex_entrypoints"]["recommended"] and not inner.get("application_owner"), inner
            assert run("check", *selected, "--probe-timeout-ms", "30000")["verification"]
            assert not run("plan", *selected)["plan"]["automatic"]
        print(name, version, result["verification"]["installation"]["version"], flush=True)


if __name__ == "__main__":
    if os.environ.get("GITHUB_ACTIONS") != "true" or os.environ.get("RUNNER_ENVIRONMENT") != "github-hosted":
        raise SystemExit("Only run on a disposable hosted runner")
    with tempfile.TemporaryDirectory(dir=os.environ["RUNNER_TEMP"]) as directory:
        verify(Path(directory).resolve())
