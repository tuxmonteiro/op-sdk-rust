#!/usr/bin/env python3
"""Generate Rust serde types mirroring the vendored 1Password Python SDK's types.py.

Reads the pydantic models from `onepassword.types` (via PYTHONPATH) and emits
`crates/op-shared/src/types.rs` plus a fixture registry used by the round-trip test.

Enum values, field aliases, optionality and tagged unions are all derived from the
Python source, so re-running this after an SDK upgrade regenerates the snapshot.

Usage:
    PYTHONPATH=python/onepassword-sdk-python/src \\
        python scripts/gen_rust_types.py
"""

from __future__ import annotations

import datetime
import enum
import sys
import types
import typing
from pathlib import Path

from pydantic import BaseModel

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "crates" / "op-shared" / "src" / "types.rs"
REGISTRY = ROOT / "crates" / "op-sdk-rust" / "tests" / "fixtures" / "registry.rs"

# Tagged unions in types.py: rust enum name -> Python variant model names.
UNIONS: dict[str, list[str]] = {
    "ItemFieldDetails": [
        "ItemFieldDetailsOtp",
        "ItemFieldDetailsSshKey",
        "ItemFieldDetailsAddress",
    ],
    "ValidRecipient": ["ValidRecipientEmail", "ValidRecipientDomain"],
    "ItemUpdateFailureReason": [
        "ItemUpdateFailureReasonItemValidationError",
        "ItemUpdateFailureReasonItemStatusPermissionError",
        "ItemUpdateFailureReasonItemStatusIncorrectItemVersion",
        "ItemUpdateFailureReasonItemStatusFileNotFound",
        "ItemUpdateFailureReasonItemStatusTooBig",
        "ItemUpdateFailureReasonItemNotFound",
        "ItemUpdateFailureReasonInternal",
    ],
    "ItemsGetAllError": ["ItemsGetAllErrorItemNotFound", "ItemsGetAllErrorInternal"],
    "ResolveReferenceError": [
        "ResolveReferenceErrorParsing",
        "ResolveReferenceErrorFieldNotFound",
        "ResolveReferenceErrorVaultNotFound",
        "ResolveReferenceErrorTooManyVaults",
        "ResolveReferenceErrorItemNotFound",
        "ResolveReferenceErrorTooManyItems",
        "ResolveReferenceErrorTooManyMatchingFields",
        "ResolveReferenceErrorNoMatchingSections",
        "ResolveReferenceErrorIncompatibleTOTPQueryParameterField",
        "ResolveReferenceErrorUnableToGenerateTotpCode",
        "ResolveReferenceErrorSSHKeyMetadataNotFound",
        "ResolveReferenceErrorUnsupportedFileFormat",
        "ResolveReferenceErrorIncompatibleSshKeyQueryParameterField",
        "ResolveReferenceErrorUnableToParsePrivateKey",
        "ResolveReferenceErrorUnableToFormatPrivateKeyToOpenSsh",
        "ResolveReferenceErrorOther",
    ],
    "PasswordRecipe": [
        "PasswordRecipeMemorable",
        "PasswordRecipePin",
        "PasswordRecipeRandom",
    ],
}

# Generic response wrappers resolved by hand (pydantic generic substitution is not
# introspectable in a stable way).
SPECIAL = """
/// One element of a batch response.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Response<T, E> {
    pub content: Option<T>,
    pub error: Option<E>,
}

/// Batch item update results, keyed by item ID.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemsUpdateAllResponse {
    pub individual_responses: Vec<Response<Item, ItemUpdateFailureReason>>,
}

/// Batch item get results, keyed by item ID.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemsGetAllResponse {
    pub individual_responses: Vec<Response<Item, ItemsGetAllError>>,
}

/// Batch item delete results, keyed by item ID.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemsDeleteAllResponse {
    pub individual_responses: std::collections::BTreeMap<String, Response<(), ItemUpdateFailureReason>>,
}

/// Batch secret resolution results, keyed by secret reference.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolveAllResponse {
    pub individual_responses: std::collections::BTreeMap<String, Response<ResolvedReference, ResolveReferenceError>>,
}
"""

SPECIAL_NAMES = {
    "ItemsUpdateAllResponse",
    "ItemsGetAllResponse",
    "ItemsDeleteAllResponse",
    "ResolveAllResponse",
    "Response",
}

# Python model -> Rust module-level type name (only where we rename).
RENAMES: dict[str, str] = {}


def types_module() -> types.ModuleType:
    import onepassword.types

    return onepassword.types


def resolve(annotation: typing.Any) -> typing.Any:
    if isinstance(annotation, typing.ForwardRef):
        try:
            return eval(annotation.__forward_arg__, vars(types_module()))  # noqa: S307
        except Exception:  # noqa: BLE001
            return annotation
    args = typing.get_args(annotation)
    if not args:
        return annotation
    origin = typing.get_origin(annotation)
    new = tuple(resolve(a) for a in args)
    try:
        if origin in (list, typing.List):
            return typing.List[new[0]]
        if origin in (dict, typing.Dict):
            return typing.Dict[new[0], new[1]]
        if origin is typing.Union or origin is types.UnionType:
            return typing.Union[new]  # type: ignore[return-value]
    except TypeError:
        pass
    return annotation


def is_enum(annotation: typing.Any) -> bool:
    return isinstance(annotation, type) and issubclass(annotation, enum.Enum)


def pascal(value: str) -> str:
    """camelCase or snake_case tag -> Rust PascalCase variant name."""
    cleaned = "".join(ch for ch in value if ch.isalnum() or ch == "_")
    parts = [p for p in cleaned.split("_") if p]
    out = "".join(p[:1].upper() + p[1:] for p in parts)
    if not out:
        out = "Variant"
    if out[0].isdigit():
        out = f"V{out}"
    return out


def union_reverse_map() -> dict[str, str]:
    return {v: u for u, vs in UNIONS.items() for v in vs}


def rust_type(annotation: typing.Any) -> str:
    annotation = resolve(annotation)
    origin = typing.get_origin(annotation)
    args = typing.get_args(annotation)

    if annotation is type(None):
        return "()"

    if origin is typing.Union or origin is types.UnionType:
        non_none = [a for a in args if a is not type(None)]
        optional = len(non_none) != len(args)
        if len(non_none) == 1:
            return f"Option<{rust_type(non_none[0])}>"
        # A union of variants under a known tagged union maps to that union.
        names = {a.__name__ for a in non_none if isinstance(a, type)}
        reverse = union_reverse_map()
        owners = {reverse[n] for n in names if n in reverse}
        base = "serde_json::Value"
        if len(owners) == 1 and names <= set(UNIONS[next(iter(owners))]):
            base = next(iter(owners))
        return f"Option<{base}>" if optional else base

    if origin in (list, typing.List):
        return f"Vec<{rust_type(args[0])}>"
    if origin in (dict, typing.Dict):
        return f"std::collections::BTreeMap<{rust_type(args[0])}, {rust_type(args[1])}>"
    if origin is typing.Literal:
        value = args[0]
        if isinstance(value, enum.Enum):
            return type(value).__name__
        return "String"

    if isinstance(annotation, type):
        name = annotation.__name__
        if name.startswith("Response["):
            return "serde_json::Value"
        if issubclass(annotation, datetime.datetime):
            return "crate::timestamps::DateTime"
        if name == "bytes":
            return "crate::bytes::Bytes"
        if is_enum(annotation):
            return RENAMES.get(name, name)
        if issubclass(annotation, BaseModel):
            return RENAMES.get(name, name)
        if annotation is str:
            return "String"
        if annotation is int:
            return "i64"
        if annotation is bool:
            return "bool"
        if annotation is float:
            return "f64"

    return "serde_json::Value"


def to_camel(name: str) -> str:
    head, *rest = name.split("_")
    return head + "".join(p[:1].upper() + p[1:] for p in rest)


def field_lines(
    field: typing.Any, name: str, indent: str, visibility: str = "pub "
) -> list[str]:
    rust_name = name
    if rust_name in {"type", "ref", "match", "move", "box", "loop", "async", "await", "try"}:
        rust_name = f"{rust_name}_"
    ty = rust_type(field.annotation)
    alias = field.alias
    lines = []
    if alias and alias != to_camel(name):
        lines.append(f'{indent}#[serde(rename = "{alias}")]')
    if ty.startswith("Option<"):
        lines.append(f"{indent}#[serde(default)]")
    lines.append(f"{indent}{visibility}{rust_name}: {ty},")
    return lines


def emit_struct(name: str, model: type[BaseModel]) -> str:
    fields: list[str] = []
    for fname, field in model.model_fields.items():
        fields.extend(field_lines(field, fname, "    "))
    body = "\n".join(fields)
    return (
        f"#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]\n"
        f'#[serde(rename_all = "camelCase")]\n'
        f"pub struct {RENAMES.get(name, name)} {{\n{body}\n}}\n"
    )


def emit_enum(name: str, enum_cls: type[enum.Enum]) -> str:
    variants = []
    for member in enum_cls:
        variants.append(f'    #[serde(rename = "{member.value}")]\n    {member.name},')
    body = "\n".join(variants)
    return (
        f"#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]\n"
        f"pub enum {name} {{\n{body}\n}}\n"
    )


def emit_union(name: str, variants: list[str]) -> tuple[str, dict[str, str]]:
    module = types_module()
    lines = [
        "#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]",
        '#[serde(tag = "type")]',
        f"pub enum {name} {{",
    ]
    mapping: dict[str, str] = {}
    for variant_name in variants:
        model = getattr(module, variant_name)
        tag = None
        payload_fields = []
        for fname, field in model.model_fields.items():
            if fname == "type":
                resolved = resolve(field.annotation)
                tag = typing.get_args(resolved)[0]
                if isinstance(tag, enum.Enum):
                    tag = tag.value
                continue
            payload_fields.append((fname, field))
        assert tag is not None, variant_name
        suffix = variant_name.removeprefix(name)
        rust_variant = pascal(suffix) if suffix else "Variant"
        if payload_fields:
            fields: list[str] = []
            for fname, field in payload_fields:
                fields.extend(field_lines(field, fname, "        ", ""))
            lines.append(f'    #[serde(rename = "{tag}")]')
            lines.append(f"    {rust_variant} {{")
            lines.extend(fields)
            lines.append("    },")
        else:
            lines.append(f'    #[serde(rename = "{tag}")]')
            lines.append(f"    {rust_variant},")
        mapping[variant_name] = f"{name}::{rust_variant}"
    lines.append("}")
    return "\n".join(lines) + "\n", mapping


def main() -> int:
    module = types_module()

    # Collect enums and models by declaration category.
    enum_names = []
    model_names = []
    for name, obj in vars(module).items():
        if getattr(obj, "__module__", None) != module.__name__:
            continue
        if isinstance(obj, type) and issubclass(obj, enum.Enum):
            enum_names.append(name)
        elif (
            isinstance(obj, type)
            and issubclass(obj, BaseModel)
            and obj is not BaseModel
        ):
            model_names.append(name)

    variant_models = {v for vs in UNIONS.values() for v in vs}
    skip = variant_models | SPECIAL_NAMES
    skip |= {"Response"}  # defined in SPECIAL

    chunks = [
        "// @generated by scripts/gen_rust_types.py from python/onepassword-sdk-python/src/onepassword/types.py",
        "// Do not edit by hand: re-run the generator after upgrading the vendored SDK.",
        "#![allow(clippy::struct_field_names)]",
        "#![allow(non_camel_case_types)]",
        "#![allow(non_upper_case_globals)]",
        "#![allow(unused_variables)]",
        "",
    ]

    for name in sorted(enum_names):
        chunks.append(emit_enum(name, getattr(module, name)))

    mapping: dict[str, str] = {}
    for rust_name, variants in UNIONS.items():
        code, variant_map = emit_union(rust_name, variants)
        chunks.append(code)
        mapping.update(variant_map)

    for name in sorted(model_names):
        if name in skip:
            continue
        chunks.append(emit_struct(name, getattr(module, name)))

    chunks.append(SPECIAL)

    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_text("\n".join(chunks))

    # Fixture registry: fixture key -> Rust type.
    variant_to_union = {v: u for u, vs in UNIONS.items() for v in vs}
    fixture_keys = sorted(module_models(module))
    lines = [
        "// @generated by scripts/gen_rust_types.py",
        "use op_shared::types::*;",
        "",
        "pub fn check(name: &str, value: serde_json::Value) -> bool {",
        "    match name {",
    ]
    for key in fixture_keys:
        if key == "Response":
            lines.append(f'        "{key}" => value_roundtrip(value),')
            continue
        ty = variant_to_union.get(key, RENAMES.get(key, key))
        lines.append(f'        "{key}" => roundtrip::<{ty}>(value),')
    lines.append('        _ => panic!("unknown fixture {name}"),')
    lines.append("    }")
    lines.append("}")
    lines.append("")
    lines.append("fn value_roundtrip(value: serde_json::Value) -> bool {")
    lines.append("    value.is_object()")
    lines.append("}")
    lines.append("")
    lines.append("fn roundtrip<T: serde::Serialize + serde::de::DeserializeOwned>(value: serde_json::Value) -> bool {")
    lines.append("    let parsed: T = serde_json::from_value(value.clone()).expect(\"deserialize\");")
    lines.append("    let out = serde_json::to_value(&parsed).expect(\"serialize\");")
    lines.append("    out == value")
    lines.append("}")
    REGISTRY.parent.mkdir(parents=True, exist_ok=True)
    REGISTRY.write_text("\n".join(lines) + "\n")

    print(f"wrote {OUT}", file=sys.stderr)
    print(f"wrote {REGISTRY}", file=sys.stderr)
    return 0


def module_models(module: types.ModuleType) -> set[str]:
    return {
        name
        for name, obj in vars(module).items()
        if getattr(obj, "__module__", None) == module.__name__
        and isinstance(obj, type)
        and issubclass(obj, BaseModel)
        and obj is not BaseModel
    }


if __name__ == "__main__":
    raise SystemExit(main())
