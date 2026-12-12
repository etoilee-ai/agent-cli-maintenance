"""Offline feasibility check for the pinned macOS installers' file downloads."""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from shutil import copyfile
from subprocess import Popen, run
from tempfile import TemporaryDirectory
from threading import Event, Thread
from time import monotonic, sleep

chunk = b"x" * 65536
pause = Event()


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_GET(self):
        if self.path.endswith(".zst"):
            self.send_error(503)
            return
        self.send_response(200)
        if self.path.endswith(".gz"):
            self.send_header("Content-Length", str(3 * len(chunk)))
        self.end_headers()
        for _ in range(3):
            self.wfile.write(chunk)
            pause.wait(0.2)


with TemporaryDirectory(prefix="transfer probe ") as scratch, ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server:
    Thread(target=server.serve_forever, daemon=True).start()
    root = Path(scratch)
    adapter = root / "curl"
    copyfile("src/first_install/curl-observer.sh", adapter)
    adapter.chmod(0o700)
    env = {"HOME": scratch, "NO_PROXY": "*"}
    url = f"http://127.0.0.1:{server.server_port}/"
    output = root / "package"
    with Popen([adapter, "-fsSL", "--connect-timeout", "10", "--max-time", "300",
                url + "codex-package-aarch64-apple-darwin.tar.gz", "-o", output], env=env) as child:
        start = monotonic()
        sizes = set()
        while child.poll() is None and monotonic() - start < 5:
            if output.exists() and output.stat().st_size > 0:
                sizes.add(output.stat().st_size)
                assert b"Content-Length: 196608" in (root / "1/headers").read_bytes()
            sleep(.02)
        assert child.wait(2) == 0 and len(sizes) >= 2, sizes
    assert (root / "1/path").read_text() == str(output)
    assert int((root / "1/size").read_text()) == len(output.read_bytes()) == 196608
    assert run([adapter, "-fsSL", "-o", root / "packed", url + "claude.zst"], env=env).returncode == 22
    assert (root / "2/status").read_text() == "22"
    run([adapter, "-fsSL", "-o", root / "plain", url + "claude"], env=env, check=True)
    assert b"Content-Length:" not in (root / "3/headers").read_bytes()
    assert (root / "3/status").read_text() == "0" and (root / "plain").read_bytes() == chunk * 3
    run([adapter, "-fsSL", url + "manifest", "-o", root / "manifest"], env=env, check=True)
    # A managed curl can carry enterprise CA configuration for metadata.
    managed = root / "managed [curl]"
    managed.mkdir()
    tool = managed / "curl"
    tool.write_text('#!/bin/sh\nprintf "%s\\n" "$PATH" "$@"\nexit 17\n')
    tool.chmod(0o700)
    for prefix in ["", "/nonexistent:"]:
        result = run([adapter, "-fsSL", url + "manifest"], text=True, capture_output=True,
                     env={**env, "PATH": f"{prefix}{root}:{managed}:/usr/bin"}, timeout=5)
        assert result.returncode == 17
        assert result.stdout.splitlines() == [f"{prefix}{managed}:/usr/bin", "-fsSL", url + "manifest"]
    assert not (root / "4").exists()
    server.shutdown()
    print("Observed a slow transfer, failure and unknown-length fallback. Metadata excluded.")
