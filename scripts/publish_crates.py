#!/usr/bin/env python3
"""Resume an immutable release only when existing crates match the verified archives."""

import hashlib
import json
import os
import subprocess
import sys
import time
from pathlib import Path
from urllib.error import HTTPError, URLError
from urllib.request import urlopen


def index_records(name):
    for attempt in range(4):
        try:
            with urlopen(f"https://index.crates.io/ag/en/{name}", timeout=30) as response:
                return [json.loads(line) for line in response]
        except HTTPError as error:
            if error.code == 404:
                return []
            if attempt == 3 or error.code not in (408, 429, 500, 502, 503, 504):
                raise
        except (TimeoutError, URLError):
            if attempt == 3:
                raise
        time.sleep(2 ** attempt)


def is_published(name, version, checksum):
    records = index_records(name)
    for record in records:
        if record["vers"] == version:
            if record["yanked"] or record["cksum"] != checksum:
                raise ValueError(f"{name} {version} is yanked or differs from the tested archive")
            return True
    return False


def credential(request, archives):
    # Cargo computes cksum from the actual open tarball immediately before the upload.
    indexes = {"sparse+https://index.crates.io/", "https://github.com/rust-lang/crates.io-index"}
    if request["registry"]["index-url"] not in indexes or request["kind"] != "get":
        raise ValueError("Unsupported registry or credential request")
    if request.get("operation") == "publish":
        key = f'{request["name"]}@{request["vers"]}'
        if key not in archives or request["cksum"] != archives[key]:
            raise ValueError("Cargo's upload differs from the verified archive: " + key)
    elif request.get("operation") != "read":
        raise ValueError("Unsupported registry operation")
    return {"Ok": {"kind": "get", "token": os.environ["CRATES_IO_RELEASE_TOKEN"],
                   "cache": "never", "operation_independent": False}}


def credential_provider():
    print('{"v":[1]}', flush=True)
    archives = json.loads(os.environ["VERIFIED_CRATE_CHECKSUMS"])
    for line in sys.stdin:
        try:
            response = credential(json.loads(line), archives)
        except ValueError as error:
            response = {"Err": {"kind": "other", "message": str(error)}}
        print(json.dumps(response), flush=True)


def main(directory):
    version = json.loads(Path("package.json").read_text())["version"]
    missing = []
    checksums = {}
    for name in ("agent-cli-contract", "agent-cli-maintenance"):
        archive = directory / f"{name}-{version}.crate"
        if not archive.is_file():
            raise FileNotFoundError(archive)
        checksum = hashlib.sha256(archive.read_bytes()).hexdigest()
        checksums[f"{name}@{version}"] = checksum
        if not is_published(name, version, checksum):
            missing.extend(["-p", name])
    if missing:
        # Cargo orders the selected packages by dependency. The pack job already verified
        # them without registry credentials, so the upload must not run any build scripts.
        provider = "registry.credential-provider=" + json.dumps([str(Path(__file__).resolve())])
        subprocess.run(["cargo", "--config", provider, "publish", "--locked", "--registry", "crates-io",
                        "--no-verify", *missing], check=True,
                       env={**os.environ, "VERIFIED_CRATE_CHECKSUMS": json.dumps(checksums)})


if __name__ == "__main__":
    if sys.argv[1:] == ["--cargo-plugin"]:
        credential_provider()
    else:
        main(Path(sys.argv[1]))
