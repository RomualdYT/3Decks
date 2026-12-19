"""Assemble a draft from verified Tauri packages and the tagged source tree."""

import base64
import json
import os
import runpy
import shutil
import subprocess
import sys
import tempfile
from datetime import datetime, timezone
from pathlib import Path

from check_release_version import ROOT, check


def verify_signature(package: Path, signature: str, public_key: str) -> None:
    with tempfile.TemporaryDirectory() as temp:
        key = Path(temp) / "key.pub"
        sig = Path(temp) / "package.minisig"
        key.write_bytes(base64.b64decode(public_key.strip(), validate=True))
        sig.write_bytes(base64.b64decode(signature, validate=True))
        subprocess.run(["minisign", "-Vm", package, "-p", key, "-x", sig], check=True)


def updater_platforms(directory: Path, tag: str, repository: str, public_key: str) -> dict:
    prefix = f"3Decks_{tag.removeprefix('v')}_"
    packages = {
        "darwin-aarch64": "aarch64.app.tar.gz",
        "darwin-x86_64": "x64.app.tar.gz",
        "windows-x86_64": "x64-setup.exe",
    }
    for arch in ("aarch64", "x64"):
        dmg = directory / f"{prefix}{arch}.dmg"
        if not dmg.is_file() or not dmg.stat().st_size:
            raise ValueError(f"Missing macOS installer: {dmg.name}")

    platforms = {}
    for target, suffix in packages.items():
        package = directory / (prefix + suffix)
        signature = (directory / (package.name + ".sig")).read_text().strip()
        verify_signature(package, signature, public_key)
        platforms[target] = {
            "signature": signature,
            "url": f"https://github.com/{repository}/releases/download/{tag}/{package.name}?download=1",
        }
    return platforms


def prepare(directory: Path) -> None:
    tag = os.environ["GITHUB_REF_NAME"]
    check(tag)
    version = tag.removeprefix("v")
    notes_file = ROOT / "docs/releases" / f"{tag}.md"
    timestamp = datetime.now(timezone.utc).isoformat()
    manifest = {
        "version": version,
        "notes": notes_file.read_text(encoding="utf-8"),
        "pub_date": timestamp,
        "platforms": updater_platforms(
            directory, tag, os.environ["GITHUB_REPOSITORY"], os.environ["DECKS_UPDATER_PUBKEY"]
        ),
    }
    commit = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip()
    encode = runpy.run_path(str(ROOT / "apps/console/packaging/package_version.py"))["encode"]
    info = {
        "version": version,
        "source_commit": commit,
        "built_at": timestamp,
        "github_actions_used": True,
        "targets": ["aarch64-apple-darwin", "x86_64-apple-darwin", "x86_64-pc-windows-msvc", "Nintendo 3DS/2DS"],
        "console_title_version": encode(tag),
        "updater_signatures": "Verified all three packages with the repository public key.",
        "manual_qualification": "Installation, updates and console behavior require manual qualification.",
    }
    for extension in ("zip", "tar.gz"):
        archive = directory.resolve() / f"3Decks-{version}-source.{extension}"
        subprocess.run(
            ["git", "archive", f"--prefix=3Decks-{version}/", f"--output={archive}", commit],
            cwd=ROOT, check=True,
        )
    shutil.copyfile(notes_file, directory / "RELEASE-NOTES.md")
    for name, data in [("latest.json", manifest), ("BUILD-INFO.json", info)]:
        (directory / name).write_text(json.dumps(data, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")


if __name__ == "__main__":
    prepare(Path(sys.argv[1]))
