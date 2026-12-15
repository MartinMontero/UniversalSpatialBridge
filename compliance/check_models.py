#!/usr/bin/env python3
"""Model license gate.

Scans the repository's tracked files for references to ML models and ML source
repositories and checks each one against compliance/model-registry.toml.

Approved entries that carry `conditions` (license copies to ship, terms-of-service
restrictions) are printed as notices whenever they are referenced.

Fails (exit 1) when:
  - any file mentions something that matches a `denied` registry entry,
  - a Hugging Face model id, a git submodule URL or a weight-file download URL
    (.pt, .onnx, .tflite, ...) has no registry entry,
  - with --strict, a reference matches an entry still marked `pending`.

Standard library only (Python 3.11+), so it runs anywhere without installs.
"""

from __future__ import annotations

import argparse
import re
import subprocess
import sys
import tomllib
from dataclasses import dataclass, field
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
DEFAULT_REGISTRY = REPO_ROOT / "compliance" / "model-registry.toml"

# Paths that talk *about* models rather than use them. Prose is not a dependency.
SKIP_PREFIXES = ("compliance/", "docs/", ".github/")
SKIP_SUFFIXES = (".md", ".png", ".jpg", ".jpeg", ".gif", ".ico", ".pdf")

# Hugging Face model ids, in the forms code actually uses them.
HF_PATTERNS = [
    re.compile(r"huggingface\.co/(?!datasets/|spaces/|docs/)([\w.-]+/[\w.-]+)"),
    re.compile(
        r"(?:from_pretrained|hf_hub_download|snapshot_download|pipeline)\s*\(\s*"
        r"(?:[\w]+\s*=\s*)?[\"']([\w.-]+/[\w.-]+)[\"']"
    ),
    re.compile(r"\b(?:repo_id|model_id|model_name)\s*[=:]\s*[\"']([\w.-]+/[\w.-]+)[\"']"),
]
# Direct downloads of weight files (build scripts, Gradle tasks, fetch helpers).
WEIGHT_URL = re.compile(
    r"https?://[^\s\"'<>()]+?\.(?:pt|pth|onnx|tflite|task|safetensors|ckpt|bin|mlmodel|gguf)\b"
)
SUBMODULE_URL = re.compile(r"^\s*url\s*=\s*(\S+)", re.MULTILINE)


@dataclass
class Entry:
    name: str
    status: str
    patterns: list[re.Pattern]
    reason: str = ""
    conditions: list[str] = field(default_factory=list)

    def matches(self, text: str) -> bool:
        return any(p.search(text) for p in self.patterns)


@dataclass
class Report:
    errors: list[str] = field(default_factory=list)
    warnings: list[str] = field(default_factory=list)
    ok: list[str] = field(default_factory=list)
    # Obligations of approved entries that are in use, keyed by entry name.
    notices: dict[str, list[str]] = field(default_factory=dict)


def load_registry(path: Path) -> list[Entry]:
    data = tomllib.loads(path.read_text(encoding="utf-8"))
    entries = []
    for raw in data.get("entry", []):
        status = raw["status"]
        if status not in ("approved", "pending", "denied"):
            raise ValueError(f"{path}: entry {raw.get('name')!r} has unknown status {status!r}")
        entries.append(
            Entry(
                name=raw["name"],
                status=status,
                patterns=[re.compile(m, re.IGNORECASE) for m in raw["match"]],
                reason=raw.get("reason", ""),
                conditions=list(raw.get("conditions", [])),
            )
        )
    return entries


def tracked_files(root: Path) -> list[str]:
    out = subprocess.run(
        ["git", "ls-files", "-z"], cwd=root, check=True, capture_output=True
    ).stdout.decode()
    return [p for p in out.split("\0") if p]


def should_scan(path: str) -> bool:
    if path == ".gitmodules":
        return True
    return not path.startswith(SKIP_PREFIXES) and not path.lower().endswith(SKIP_SUFFIXES)


def find_references(path: str, text: str) -> list[str]:
    refs: list[str] = []
    if path == ".gitmodules":
        refs.extend(SUBMODULE_URL.findall(text))
    for pat in HF_PATTERNS:
        refs.extend(pat.findall(text))
    refs.extend(WEIGHT_URL.findall(text))
    # De-duplicate, keep order.
    return list(dict.fromkeys(r.rstrip("/") for r in refs))


def check(files: dict[str, str], registry: list[Entry], strict: bool = False) -> Report:
    report = Report()
    denied = [e for e in registry if e.status == "denied"]

    for path, text in files.items():
        # 1. Denied names anywhere in the file (catches pip/npm/cargo deps, imports, URLs).
        for entry in denied:
            for pat in entry.patterns:
                m = pat.search(text)
                if m:
                    line = text.count("\n", 0, m.start()) + 1
                    report.errors.append(
                        f"{path}:{line}: '{m.group(0)}' matches denied entry "
                        f"'{entry.name}'. {entry.reason}"
                    )
                    break

        # 2. Every concrete model id / submodule must be registered.
        for ref in find_references(path, text):
            entry = next((e for e in registry if e.matches(ref)), None)
            if entry is None:
                report.errors.append(
                    f"{path}: '{ref}' is not in compliance/model-registry.toml. "
                    "Add an entry with its verified code and weights licenses."
                )
            elif entry.status == "denied":
                pass  # already reported by the text scan above
            elif entry.status == "pending":
                msg = f"{path}: '{ref}' uses '{entry.name}', whose license review is still pending."
                (report.errors if strict else report.warnings).append(msg)
            else:
                report.ok.append(f"{path}: '{ref}' -> {entry.name} (approved)")
                if entry.conditions:
                    report.notices[entry.name] = entry.conditions

    return report


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--registry", type=Path, default=DEFAULT_REGISTRY)
    ap.add_argument("--root", type=Path, default=REPO_ROOT)
    ap.add_argument("--strict", action="store_true", help="treat pending entries as failures")
    args = ap.parse_args(argv)

    registry = load_registry(args.registry)
    files = {}
    for rel in tracked_files(args.root):
        if not should_scan(rel):
            continue
        p = args.root / rel
        if not p.is_file():
            continue
        try:
            files[rel] = p.read_text(encoding="utf-8")
        except UnicodeDecodeError:
            continue  # binary file

    report = check(files, registry, strict=args.strict)
    for line in report.ok:
        print(f"ok:      {line}")
    for name, conditions in report.notices.items():
        print(f"notice:  conditions for '{name}':")
        for c in conditions:
            print(f"           - {c}")
    for line in report.warnings:
        print(f"warning: {line}")
    for line in report.errors:
        print(f"error:   {line}")
    print(
        f"\nScanned {len(files)} files against {len(registry)} registry entries: "
        f"{len(report.errors)} error(s), {len(report.warnings)} warning(s), "
        f"{len(report.notices)} model(s) with conditions to meet."
    )
    return 1 if report.errors else 0


if __name__ == "__main__":
    sys.exit(main())
