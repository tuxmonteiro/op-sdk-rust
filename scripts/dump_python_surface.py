#!/usr/bin/env python3
"""Dump the public operation surface of the vendored 1Password Python SDK.

Emits a JSON manifest consumed by `tests/parity` and by the fixture generator.
No network or account access: it only reads module source statically.

Usage:
    python scripts/dump_python_surface.py > tests/parity/manifest.json
"""

from __future__ import annotations

import ast
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SDK_SRC = ROOT / "python" / "onepassword-sdk-python" / "src" / "onepassword"

# Sub-clients exposed from Client (client.py) and the modules defining them.
MODULES = [
    "secrets",
    "items",
    "items_files",
    "items_shares",
    "vaults",
    "environments",
    "groups",
]

CLIENTS = {
    "items_files": "items.files",
    "items_shares": "items.shares",
}


def invocation_name(tree: ast.AST, func: ast.AST) -> str | None:
    """Find the string literal passed at parameters.name inside the function body."""
    for node in ast.walk(func):
        if isinstance(node, ast.Dict):
            for key, value in zip(node.keys, node.values):
                if isinstance(key, ast.Constant) and key.value == "name":
                    if isinstance(value, ast.Constant) and isinstance(value.value, str):
                        return value.value
    return None


def _const_str(node: ast.AST) -> str | None:
    if isinstance(node, ast.Constant) and isinstance(node.value, str):
        return node.value
    return None


def _dict_get(node: ast.Dict, key: str) -> ast.AST | None:
    for k, v in zip(node.keys, node.values):
        if _const_str(k) == key:
            return v
    return None


def param_keys(tree: ast.AST, func: ast.AST) -> list[str]:
    """Return keys of the inner parameters dict of the invocation envelope."""
    # Envelope: {"name": "<Op>", "parameters": {...}} (optionally under "invocation").
    for node in ast.walk(func):
        if not isinstance(node, ast.Dict):
            continue
        if _dict_get(node, "name") is not None and _dict_get(node, "parameters") is not None:
            inner = _dict_get(node, "parameters")
            if isinstance(inner, ast.Dict):
                return [_const_str(k) for k in inner.keys if _const_str(k) is not None]  # type: ignore[misc]
    return []



def dump_module(module: str) -> list[dict]:
    path = SDK_SRC / f"{module}.py"
    tree = ast.parse(path.read_text(encoding="utf-8"))
    out: list[dict] = []
    for cls in [n for n in tree.body if isinstance(n, ast.ClassDef)]:
        client = CLIENTS.get(module)
        for fn in cls.body:
            if not isinstance(fn, (ast.FunctionDef, ast.AsyncFunctionDef)):
                continue
            if fn.name.startswith("_"):
                continue
            is_async = isinstance(fn, ast.AsyncFunctionDef)
            out.append(
                {
                    "module": module,
                    "class": cls.name,
                    "client": client or module,
                    "method": fn.name,
                    "async": is_async,
                    "invocation": invocation_name(tree, fn),
                    "parameters": param_keys(tree, fn),
                    "staticmethod": any(
                        isinstance(d, ast.Name) and d.id == "staticmethod"
                        for d in fn.decorator_list
                    ),
                }
            )
    return out


def main() -> int:
    ops: list[dict] = []
    for module in MODULES:
        ops.extend(dump_module(module))
    manifest = {
        "sdk_version": read_version(),
        "operations": sorted(ops, key=lambda o: (o["module"], o["method"])),
    }
    json.dump(manifest, sys.stdout, indent=2)
    print()
    return 0


def read_version() -> str:
    version_file = ROOT / "python" / "onepassword-sdk-python" / "version.py"
    tree = ast.parse(version_file.read_text(encoding="utf-8"))
    for node in tree.body:
        if isinstance(node, ast.Assign):
            for target in node.targets:
                if isinstance(target, ast.Name) and target.id == "SDK_VERSION":
                    return node.value.value  # type: ignore[return-value]
    return "unknown"


if __name__ == "__main__":
    raise SystemExit(main())
