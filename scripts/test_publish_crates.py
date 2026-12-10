import hashlib
import io
import json
import os
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch
from urllib.error import HTTPError

import publish_crates as release


class ReleaseTest(unittest.TestCase):
    def test_retry_only_selects_the_missing_crate(self):
        version = json.loads(Path("package.json").read_text())["version"]
        digest = hashlib.sha256(b"contract").hexdigest()
        with tempfile.TemporaryDirectory() as temp:
            directory = Path(temp)
            (directory / f"agent-cli-contract-{version}.crate").write_bytes(b"contract")
            (directory / f"agent-cli-maintenance-{version}.crate").write_bytes(b"core")
            records = [[{"vers": version, "cksum": digest, "yanked": False}], []]
            with patch.object(release, "index_records", side_effect=records), patch.object(release.subprocess, "run") as run:
                release.main(directory)
            args = run.call_args.args[0]
            self.assertEqual(args[args.index("-p"):], ["-p", "agent-cli-maintenance"])
            self.assertIn("--no-verify", args)

    def test_auth_checks_the_outgoing_checksum_after_read_preflight(self):
        request = {"registry": {"index-url": "sparse+https://index.crates.io/"}, "kind": "get", "operation": "read"}
        archives = {"agent-cli-maintenance@0.1.0": "verified"}
        with patch.dict(os.environ, CRATES_IO_RELEASE_TOKEN="test"):
            self.assertEqual(release.credential(request, archives)["Ok"]["cache"], "never")
            request.update(operation="publish", name="agent-cli-maintenance", vers="0.1.0", cksum="different")
            with self.assertRaises(ValueError):
                release.credential(request, archives)
            request["cksum"] = "verified"
            self.assertEqual(release.credential(request, archives)["Ok"]["token"], "test")

    def test_index_retries_a_transient_error_and_rejects_changed_content(self):
        failure = HTTPError("index", 503, "Unavailable", {}, None)
        response = io.BytesIO(b'{"vers":"0.1.0","cksum":"different","yanked":false}\n')
        with patch.object(release, "urlopen", side_effect=[failure, response]), patch.object(release.time, "sleep") as sleep:
            with self.assertRaises(ValueError):
                release.is_published("agent-cli-contract", "0.1.0", "verified")
            sleep.assert_called_once_with(1)


if __name__ == "__main__":
    unittest.main()
