#!/usr/bin/env python3
"""Install the pinned ONNX Runtime library that ships beside the CLI.

The executable loads the library at run time instead of linking it, so every
release target uses the same build recipe. The pin lives in
`cli/onnxruntime.json` and is part of the CLI source digest, so changing it
invalidates existing native build manifests.
"""
import argparse
import hashlib
import json
from pathlib import Path, PurePosixPath
import re
import shutil
import tarfile
import tempfile
import urllib.parse
import urllib.request
import zipfile


ROOT = Path(__file__).resolve().parents[1]
PIN = "cli/onnxruntime.json"
HOSTS = {"github.com"}
LIBRARY = r"[A-Za-z0-9._-]{1,64}"
SEMVER = r"(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)"


def sha256(path):
    digest = hashlib.sha256()
    with open(path, "rb") as stream:
        for block in iter(lambda: stream.read(1 << 20), b""):
            digest.update(block)
    return digest.hexdigest()


def pin(root=ROOT):
    """Validate the pin before any download or extraction happens."""
    data = json.loads((Path(root) / PIN).read_text(encoding="utf-8"))
    if (not isinstance(data, dict) or type(data.get("schema")) is not int or data["schema"] != 1
            or not isinstance(data.get("version"), str)
            or not re.fullmatch(SEMVER, data["version"], flags=re.ASCII)
            or not isinstance(data.get("base"), str)
            or not isinstance(data.get("targets"), dict) or not data["targets"]):
        raise ValueError("cli/onnxruntime.json must declare schema 1, a SemVer version and targets")
    base = urllib.parse.urlsplit(data["base"])
    if (base.scheme != "https" or base.hostname not in HOSTS or base.username or base.password
            or base.query or base.fragment):
        raise ValueError("ONNX Runtime downloads must use the official HTTPS release host")
    for target, entry in data["targets"].items():
        if not re.fullmatch(r"[a-z0-9]+-[a-z0-9]+", target) or not isinstance(entry, dict):
            raise ValueError("invalid ONNX Runtime target entry")
        if (not isinstance(entry.get("archive"), str)
                or not re.fullmatch(r"[A-Za-z0-9._-]{1,96}\.(?:tgz|zip)", entry["archive"])
                or not isinstance(entry.get("member"), str) or not entry["member"]
                or not isinstance(entry.get("library"), str)
                or not re.fullmatch(LIBRARY, entry["library"])
                or not isinstance(entry.get("sha256"), str)
                or not re.fullmatch(r"[0-9a-f]{64}", entry["sha256"])):
            raise ValueError("invalid ONNX Runtime archive pin: " + target)
        member = PurePosixPath(entry["member"])
        if (member.is_absolute() or ".." in member.parts or "\\" in entry["member"]
                or ":" in entry["member"] or not member.name):
            raise ValueError("ONNX Runtime archive member must be a plain relative path: " + target)
    return data


def versions(root=ROOT):
    """The pinned version and the constant the CLI reports."""
    data = pin(root)
    source = (Path(root) / "cli/src/runtime.rs").read_text(encoding="utf-8")
    match = re.search(r'pub const VERSION: &str = "([^"]+)"', source)
    if not match:
        raise ValueError("cli/src/runtime.rs must declare the bundled ONNX Runtime version")
    if match.group(1) != data["version"]:
        raise ValueError("cli/src/runtime.rs and cli/onnxruntime.json disagree on ONNX Runtime")
    return data["version"]


def _cached_archive(root, data, entry):
    cache = Path(root) / "build" / ".cache"
    cache.mkdir(parents=True, exist_ok=True)
    archive = cache / entry["archive"]
    if archive.is_file() and sha256(archive) == entry["sha256"]:
        return archive
    url = data["base"] + "/" + entry["archive"]
    with urllib.request.urlopen(url, timeout=300) as response, tempfile.NamedTemporaryFile(
            dir=cache, delete=False) as staged:
        shutil.copyfileobj(response, staged, 1 << 20)
        temporary = Path(staged.name)
    if sha256(temporary) != entry["sha256"]:
        temporary.unlink()
        raise ValueError("ONNX Runtime archive does not match the pinned SHA256: " + entry["archive"])
    temporary.replace(archive)
    return archive


def _extract(archive, entry, destination):
    member = entry["member"]
    if archive.name.endswith(".zip"):
        with zipfile.ZipFile(archive) as packed:
            names = packed.namelist()
            if member not in names:
                raise ValueError("ONNX Runtime archive lacks the pinned library: " + member)
            with packed.open(member) as source, destination.open("wb") as output:
                shutil.copyfileobj(source, output)
        return
    with tarfile.open(archive, "r:gz") as packed:
        candidates = [item for item in packed.getmembers()
                      if item.name == member and item.isfile()]
        if len(candidates) != 1:
            raise ValueError("ONNX Runtime archive lacks the pinned library: " + member)
        with packed.extractfile(candidates[0]) as source, destination.open("wb") as output:
            shutil.copyfileobj(source, output)


def install(root, target, directory):
    """Write the pinned library for `target` into `directory` and return its path."""
    data = pin(root)
    entry = data["targets"].get(target)
    if entry is None:
        raise ValueError("no pinned ONNX Runtime for target: " + target)
    versions(root)
    directory = Path(directory)
    directory.mkdir(parents=True, exist_ok=True)
    destination = directory / entry["library"]
    _extract(_cached_archive(root, data, entry), entry, destination)
    destination.chmod(0o755)
    return destination


def library_name(root=ROOT, target="macos-arm64"):
    entry = pin(root)["targets"].get(target)
    if entry is None:
        raise ValueError("no pinned ONNX Runtime for target: " + target)
    return entry["library"]


def beside(root=ROOT, target="macos-arm64"):
    """Return the runtime library shipped beside a built CLI, or None when none is bundled."""
    root = Path(root)
    if not (root / "cli" / "onnxruntime.json").is_file():
        return None
    library = root / "build" / target / library_name(root, target)
    if not library.is_file() or library.is_symlink():
        raise ValueError("bundled runtime library is missing: " + str(library))
    return library


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=ROOT)
    parser.add_argument("--target", required=True)
    parser.add_argument("--into", type=Path, required=True)
    args = parser.parse_args()
    try:
        print(install(args.root, args.target, args.into))
    except (ValueError, OSError, KeyError) as error:
        parser.exit(2, f"ONNX Runtime install failed: {error}\n")


if __name__ == "__main__":
    main()
