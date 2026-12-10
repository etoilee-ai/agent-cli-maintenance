"""Check that a provider's live stdout and stderr reach only the interactive terminal."""
import errno
import json
import os
from pathlib import Path
import pty
import select
import signal
import subprocess
import sys
import tempfile
import termios
import time

binary = Path(sys.argv[1]).resolve()
with tempfile.TemporaryDirectory() as temp:
    home = Path(temp)
    provider = home / "codex"
    provider.write_text("""#!/bin/sh
case "$*" in
'login status') if test -f "$HOME/done"; then echo 'Logged in'; else echo 'Not logged in'; exit 1; fi;;
login) echo test-stdout-url; echo test-stderr-url >&2
       while test ! -f "$HOME/continue"; do /bin/sleep .05; done
       : > "$HOME/done";;
esac
""")
    provider.chmod(0o755)
    env = {"HOME": temp, "PATH": temp, "AGENT_CLI_CODEX_PATH": str(provider)}
    args = [str(binary), "login", "codex"]
    pid, terminal = pty.fork()
    if pid == 0:
        attrs = termios.tcgetattr(2)
        attrs[3] |= termios.TOSTOP
        termios.tcsetattr(2, termios.TCSANOW, attrs)
        with (home / "response").open("wb") as response:
            os.dup2(response.fileno(), 1)
        os.execve(args[0], args, env)

    transcript = b""
    deadline = time.monotonic() + 15
    try:
        while time.monotonic() < deadline:
            if not select.select([terminal], [], [], 0.2)[0]:
                continue
            try:
                data = os.read(terminal, 4096)
            except OSError as error:
                if error.errno != errno.EIO:
                    raise
                break
            if not data:
                break
            transcript += data
            if b"test-stdout-url" in transcript and b"test-stderr-url" in transcript:
                (home / "continue").touch()
        else:
            os.kill(pid, signal.SIGKILL)
            raise TimeoutError("terminal login did not finish")
    finally:
        os.close(terminal)
        _, status = os.waitpid(pid, 0)
    assert status == 0 and (home / "continue").exists()
    assert json.loads((home / "response").read_bytes())["authentication"] == "authenticated"
    (home / "done").unlink()
    result = subprocess.run(args, env=env, capture_output=True, timeout=15, check=True)
    assert json.loads(result.stdout)["authentication"] == "authenticated" and not result.stderr
