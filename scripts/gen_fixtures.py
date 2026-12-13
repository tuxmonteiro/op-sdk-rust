#!/usr/bin/env python3
"""Generate JSON fixtures from the installed 1Password Python SDK's pydantic types.

For every pydantic model in `onepassword.types`, synthesize an instance and
serialize it with `model_dump_json(by_alias=True)` - the exact wire shape the core
produces and Python parses. Rust tests deserialize these and re-serialize them,
proving the serde model matches the Python SDK.

Requires the `onepassword-sdk` distribution in the active interpreter.
No network or account access.

Usage:
    python scripts/gen_fixtures.py crates/op-sdk-rust/tests/fixtures
"""

from __future__ import annotations

import datetime
import enum
import json
import sys
import types
import typing
from pathlib import Path

from pydantic import BaseModel

MAX_DEPTH = 16
_visiting: set[int] = set()


def _types_module() -> types.ModuleType:
    import onepassword.types

    return onepassword.types


def _resolve(annotation: typing.Any) -> typing.Any:
    """Replace ForwardRefs with concrete types from onepassword.types."""
    if isinstance(annotation, typing.ForwardRef):
        module = vars(_types_module())
        try:
            return eval(annotation.__forward_arg__, module)  # noqa: S307
        except Exception:  # noqa: BLE001 - unresolved refs stay as None
            return annotation
    if isinstance(annotation, str):
        return getattr(_types_module(), annotation, annotation)
    args = typing.get_args(annotation)
    if not args:
        return annotation
    origin = typing.get_origin(annotation)
    new_args = tuple(_resolve(a) for a in args)
    try:
        if origin in (list, typing.List):
            return typing.List[new_args[0]]
        if origin in (dict, typing.Dict):
            return typing.Dict[new_args[0], new_args[1]]
        if origin is typing.Union or origin is types.UnionType:
            return typing.Union[new_args]  # type: ignore[return-value]
    except TypeError:
        pass
    return annotation


def sample(annotation: typing.Any, depth: int = 0) -> typing.Any:
    """Synthesize a JSON-serializable value for a field annotation."""
    if depth > MAX_DEPTH:
        return None

    annotation = _resolve(annotation)
    origin = typing.get_origin(annotation)
    args = typing.get_args(annotation)

    if annotation is type(None):
        return None

    if origin is typing.Union or origin is types.UnionType:
        non_none = [a for a in args if a is not type(None)]
        return sample(non_none[0], depth + 1) if non_none else None

    if origin in (list, typing.List):
        return [sample(args[0], depth + 1)]
    if origin in (dict, typing.Dict):
        return {"key": sample(args[1], depth + 1)}
    if origin is typing.Literal:
        value = args[0]
        return value.value if isinstance(value, enum.Enum) else value

    # Parametrized pydantic generics (e.g. Response[T, E]) carry model_fields.
    if hasattr(annotation, "model_fields"):
        return build(annotation, depth + 1)

    if isinstance(annotation, type):
        if issubclass(annotation, enum.Enum):
            return next(iter(annotation)).value
        if annotation is str:
            return "sample"
        if annotation is int:
            return 1
        if annotation is float:
            return 1.0
        if annotation is bool:
            return True
        if annotation is bytes:
            return [1, 2, 3]
        if annotation is datetime.datetime:
            return "2026-12-01T16:15:12.123456Z"
        if issubclass(annotation, BaseModel):
            return build(annotation, depth + 1)

    return None


def build(model: type[BaseModel], depth: int = 0) -> dict:
    model_id = id(model)
    if model_id in _visiting or depth > MAX_DEPTH:
        return {}
    _visiting.add(model_id)
    try:
        out: dict = {}
        for name, field in model.model_fields.items():
            alias = field.alias or name
            out[alias] = sample(field.annotation, depth)
        return out
    finally:
        _visiting.discard(model_id)


def walk_models(module: types.ModuleType) -> list[type[BaseModel]]:
    models = []
    for obj in vars(module).values():
        if (
            isinstance(obj, type)
            and issubclass(obj, BaseModel)
            and obj is not BaseModel
            and getattr(obj, "__module__", None) == module.__name__
        ):
            models.append(obj)
    return models


def main(argv: list[str]) -> int:
    if len(argv) != 2:
        print(__doc__, file=sys.stderr)
        return 2
    outdir = Path(argv[1])
    outdir.mkdir(parents=True, exist_ok=True)

    import onepassword.types as t

    fixtures = {}
    skipped = {}
    for model in walk_models(t):
        try:
            data = build(model)
            raw = model.model_validate(data).model_dump_json(by_alias=True)
        except Exception as exc:  # noqa: BLE001 - report, keep going
            skipped[model.__name__] = str(exc).splitlines()[0]
            continue
        fixtures[model.__name__] = json.loads(raw)

    target = outdir / "types.json"
    target.write_text(json.dumps(fixtures, indent=2, sort_keys=True) + "\n")
    print(f"wrote {len(fixtures)} fixtures to {target}", file=sys.stderr)
    for name, reason in sorted(skipped.items()):
        print(f"skipped {name}: {reason}", file=sys.stderr)
    return 0 if not skipped else 1


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
