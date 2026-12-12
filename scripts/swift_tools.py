"""Package or install the tested macOS helper. Only the Python standard library is needed."""
import argparse
import gzip
import hashlib
import io
import json
import os
from pathlib import Path
import re
import struct
import subprocess
import tarfile
import tempfile

NAME = "agent-cli-maintenance"
TARGETS = {"arm64": ("darwin-arm64", 0x0100000C), "x86_64": ("darwin-x64", 0x01000007)}
PROTOCOL = 2


def require(condition, message):
    if not condition:
        raise ValueError(message)


def checksum(data):
    return hashlib.sha256(data).hexdigest()


def validate(data, arch):
    require(data[:8] == struct.pack("<II", 0xFEEDFACF, TARGETS[arch][1]),
            f"Expected a thin {arch} Mach-O tool")


def filename(arch):
    return f"{NAME}-{TARGETS[arch][0]}.tar.gz"


def package(directory, version, revision, native):
    directory.mkdir(parents=True, exist_ok=True)
    manifest = dict(version=version, revision=revision, protocol_version=PROTOCOL, tools={})
    for arch, (target, _) in TARGETS.items():
        data = (native / target / NAME).read_bytes()
        validate(data, arch)
        buffer = io.BytesIO()
        with tarfile.open(fileobj=buffer, mode="w") as archive:
            entry = tarfile.TarInfo(NAME)
            entry.mode = 0o755
            entry.size = len(data)
            archive.addfile(entry, io.BytesIO(data))
        packed = gzip.compress(buffer.getvalue(), mtime=0)
        path = directory / filename(arch)
        path.write_bytes(packed)
        manifest["tools"][arch] = dict(file=path.name, sha256=checksum(packed),
                                      executable_sha256=checksum(data))
    index = (json.dumps(manifest, indent=2, sort_keys=True) + "\n").encode()
    (directory / "manifest.json").write_bytes(index)
    lines = [f"{checksum(index)}  manifest.json\n"]
    lines += [f"{t['sha256']}  {t['file']}\n" for t in manifest["tools"].values()]
    (directory / "SHA256SUMS").write_text("".join(lines))
    print(lines[0].strip())


def embed(directory, version, revision, manifest_sha256, arch, output):
    index = (directory / "manifest.json").read_bytes()
    require(checksum(index) == manifest_sha256, "Manifest checksum mismatch")
    manifest = json.loads(index)
    require((manifest["version"], manifest["revision"], manifest["protocol_version"]) ==
            (version, revision, PROTOCOL), "SDK version, revision or protocol mismatch")
    tool = manifest["tools"][arch]
    require(tool["file"] == filename(arch), "Unexpected archive name")
    packed = (directory / filename(arch)).read_bytes()
    require(checksum(packed) == tool["sha256"], "Archive checksum mismatch")
    with tarfile.open(fileobj=io.BytesIO(packed), mode="r:gz") as archive:
        entry, = archive.getmembers()
        require(entry.name == NAME and entry.isfile() and entry.mode == 0o755, "Invalid tool entry")
        data = archive.extractfile(entry).read()
    require(checksum(data) == tool["executable_sha256"], "Executable checksum mismatch")
    validate(data, arch)
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output.parent) as temp:
        path = Path(temp) / NAME
        path.write_bytes(data)
        path.chmod(0o755)
        # Cross-builds rely on the matching native CI job for the runtime handshake.
        if os.uname().sysname == "Darwin" and os.uname().machine == arch:
            metadata = json.loads(subprocess.check_output([path, "--version"], timeout=15))
            require((metadata["name"], metadata["version"], metadata["protocol_version"]) ==
                    (NAME, version, PROTOCOL), "Unexpected tool version or protocol")
        os.replace(path, output)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(required=True)
    pack = commands.add_parser("pack")
    pack.set_defaults(action=package)
    pack.add_argument("--native", type=Path, default=Path("native"))
    install = commands.add_parser("embed")
    install.set_defaults(action=embed)
    install.add_argument("--arch", required=True, choices=TARGETS)
    install.add_argument("--output", type=Path, required=True)
    install.add_argument("--manifest-sha256", required=True)
    for command in (pack, install):
        command.add_argument("directory", type=Path)
        command.add_argument("--version", required=True)
        command.add_argument("--revision", required=True)
    options = vars(parser.parse_args())
    require(re.fullmatch(r"[0-9a-f]{40}", options["revision"]), "Expected full Git revision")
    require(re.fullmatch(r"\d+\.\d+\.\d+", options["version"]), "Expected release version X.Y.Z")
    options.pop("action")(**options)


if __name__ == "__main__":
    main()
