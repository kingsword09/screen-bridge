#!/usr/bin/env python3
"""Fail when the resolved RDP connector graph has no permissive SPDX option."""

from __future__ import annotations

import json
import argparse
import re
import subprocess
import sys


PERMISSIVE = {
    "0BSD",
    "Apache-2.0",
    "BSD-1-Clause",
    "BSD-2-Clause",
    "BSD-3-Clause",
    "BSL-1.0",
    "CDLA-Permissive-2.0",
    "CC0-1.0",
    "ISC",
    "MIT",
    "MIT-0",
    "Unicode-3.0",
    "Unlicense",
    "Zlib",
    "LLVM-exception",
}


def strip_outer(value: str) -> str:
    value = value.strip()
    while value.startswith("(") and value.endswith(")"):
        depth = 0
        wraps_all = True
        for index, char in enumerate(value):
            if char == "(":
                depth += 1
            elif char == ")":
                depth -= 1
                if depth == 0 and index != len(value) - 1:
                    wraps_all = False
                    break
        if not wraps_all:
            break
        value = value[1:-1].strip()
    return value


def split_top_level(value: str, operator: str) -> list[str]:
    parts: list[str] = []
    depth = 0
    start = 0
    index = 0
    needle = f" {operator} "
    while index < len(value):
        char = value[index]
        if char == "(":
            depth += 1
        elif char == ")":
            depth -= 1
        elif depth == 0 and value.startswith(needle, index):
            parts.append(value[start:index].strip())
            index += len(needle)
            start = index
            continue
        index += 1
    if parts:
        parts.append(value[start:].strip())
    return parts


def has_permissive_choice(expression: str) -> bool:
    expression = strip_outer(expression)
    slash_or = re.match(r"^([A-Za-z0-9.-]+)\s*/\s*([A-Za-z0-9.-]+)$", expression)
    if slash_or:
        return any(has_permissive_choice(part) for part in slash_or.groups())
    alternatives = split_top_level(expression, "OR")
    if alternatives:
        return any(has_permissive_choice(part) for part in alternatives)
    requirements = split_top_level(expression, "AND")
    if requirements:
        return all(has_permissive_choice(part) for part in requirements)
    with_parts = split_top_level(expression, "WITH")
    if with_parts:
        return len(with_parts) == 2 and all(has_permissive_choice(part) for part in with_parts)
    return expression in PERMISSIVE


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--target", help="resolve target-specific dependencies for this Rust target")
    args = parser.parse_args()
    command = ["cargo", "metadata", "--format-version", "1"]
    if args.target:
        command.extend(["--filter-platform", args.target])
    metadata = subprocess.run(
        command,
        check=True,
        capture_output=True,
        text=True,
    )
    data = json.loads(metadata.stdout)
    root = next(package for package in data["packages"] if package["name"] == "screenbridge-rdp-connector")
    nodes = {node["id"]: node for node in data["resolve"]["nodes"]}
    reachable: set[str] = set()
    pending = [root["id"]]
    while pending:
        package_id = pending.pop()
        if package_id in reachable:
            continue
        reachable.add(package_id)
        pending.extend(dependency["pkg"] for dependency in nodes[package_id]["deps"])

    packages = [package for package in data["packages"] if package["id"] in reachable]
    rejected = [
        package
        for package in packages
        if not package["license"] or not has_permissive_choice(package["license"])
    ]
    if rejected:
        for package in rejected:
            print(
                f"rejected: {package['name']} {package['version']} license={package['license'] or 'UNKNOWN'}",
                file=sys.stderr,
            )
        return 1
    target = f" for {args.target}" if args.target else " for the current target"
    print(f"RDP connector license graph passed{target}: {len(packages)} packages have a permissive SPDX option")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
