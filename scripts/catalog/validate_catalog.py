#!/usr/bin/env python3
"""Validate a dirge model catalog document (built-in or user overlay).

Checks:
  * schema_version is 1 (the only version this validator knows);
  * every preset's default_model is a key of `models`, or a known existing
    id (one of the llmtrim tables, or an id passed with --known-id);
  * every families[].provider names a preset of the document (or of the
    --base document, for an overlay that adds rules over built-in presets);
  * no alias is declared twice: preset aliases must not collide with each
    other or with a preset name, and each per-provider model-alias map must
    not repeat a source id or name a provider that has no preset;
  * basic shapes: maps where maps belong, lists of strings in family rules,
    positive integers for context / max_output.

Usage (stdlib only; run with `python3 -I`):

    python3 -I scripts/catalog/validate_catalog.py src/catalog/data/catalog.json

    # an overlay, checked against the built-in document it is merged over
    python3 -I scripts/catalog/validate_catalog.py ~/.config/dirge/catalog.json \
        --base src/catalog/data/catalog.json

Exit status 0 when the document passes, 1 when any check fails.
"""

import argparse
import json
import os
import sys

SCHEMA_VERSION = 1
HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.dirname(os.path.dirname(HERE))
LLMTRIM_TABLES = [
    os.path.join(REPO, "src", "llmtrim", "data", "model_context.json"),
    os.path.join(REPO, "src", "llmtrim", "data", "model_reasoning.json"),
]


class DuplicateKey(ValueError):
    pass


def reject_duplicate_keys(pairs):
    seen = {}
    for key, value in pairs:
        if key in seen:
            raise DuplicateKey(f"duplicate JSON key {key!r}")
        seen[key] = value
    return seen


def load(path):
    with open(path, encoding="utf-8") as f:
        return json.load(f, object_pairs_hook=reject_duplicate_keys)


def table_ids(paths):
    ids = set()
    for path in paths:
        if not os.path.exists(path):
            continue
        with open(path, encoding="utf-8") as f:
            doc = json.load(f)
        table = doc.get("models", doc) if isinstance(doc, dict) else {}
        ids.update(table)
    return ids


def is_str_list(value):
    return isinstance(value, list) and all(isinstance(v, str) for v in value)


def validate(doc, base=None, known=()):
    errors = []
    err = errors.append

    if not isinstance(doc, dict):
        return ["document is not a JSON object"]
    version = doc.get("schema_version")
    if version != SCHEMA_VERSION:
        err(f"schema_version is {version!r}, expected {SCHEMA_VERSION}")

    base = base or {}
    providers = doc.get("providers", {})
    models = doc.get("models", {})
    families = doc.get("families", [])
    aliases = doc.get("aliases", {})
    shape_ok = True
    for name, value, kind in (("providers", providers, dict),
                              ("models", models, dict),
                              ("families", families, list),
                              ("aliases", aliases, dict)):
        if not isinstance(value, kind):
            err(f"`{name}` must be a JSON {'object' if kind is dict else 'array'}")
            shape_ok = False
    if not shape_ok:
        return errors

    all_presets = set(base.get("providers", {})) | set(providers)
    all_models = set(base.get("models", {})) | set(models) | set(known)

    # Presets: default_model and alias uniqueness. A name resolves to one
    # preset: its own key, or an alias it declares (here or in --base).
    owner = {name: name for name in all_presets}
    for name, preset in base.get("providers", {}).items():
        if not isinstance(preset, dict):
            continue
        if isinstance(providers.get(name), dict) and "aliases" in providers[name]:
            continue  # the overlay sets this preset's aliases, replacing these
        for alias in preset.get("aliases", []) if is_str_list(preset.get("aliases", [])) else []:
            owner.setdefault(alias.lower(), name)
    for name, preset in providers.items():
        if not isinstance(preset, dict):
            err(f"providers.{name}: must be an object")
            continue
        default = preset.get("default_model")
        if default is not None and default not in all_models:
            err(f"providers.{name}.default_model {default!r} is not in `models` "
                f"and is not a known existing id")
        names = preset.get("aliases", [])
        if not is_str_list(names):
            err(f"providers.{name}.aliases must be a list of strings")
            continue
        for alias in names:
            key = alias.lower()
            if key in owner and owner[key] != name:
                err(f"providers.{name}.aliases: {alias!r} is already "
                    f"{'a preset' if key in all_presets else 'an alias of ' + owner[key]}")
            elif key in owner:
                err(f"providers.{name}.aliases: {alias!r} repeats the preset's own name or alias")
            owner[key] = name

    # Family rules.
    for i, rule in enumerate(families):
        where = f"families[{i}]"
        if not isinstance(rule, dict):
            err(f"{where}: must be an object")
            continue
        provider = rule.get("provider")
        if provider not in all_presets:
            err(f"{where}.provider {provider!r} names no preset")
        for field in ("exact", "prefix", "exclude_prefix"):
            if field in rule and not is_str_list(rule[field]):
                err(f"{where}.{field} must be a list of strings")
        if not rule.get("exact") and not rule.get("prefix"):
            err(f"{where}: matches nothing (no `exact` and no `prefix`)")

    # Model aliases.
    for provider, table in aliases.items():
        if provider not in all_presets:
            err(f"aliases.{provider}: names no preset")
        if not isinstance(table, dict):
            err(f"aliases.{provider}: must be an object")
            continue
        for source, target in table.items():
            if not isinstance(target, str) or not target:
                err(f"aliases.{provider}.{source}: target must be a non-empty string")
            elif target == source:
                err(f"aliases.{provider}.{source}: aliases itself")
            elif target in table:
                err(f"aliases.{provider}.{source}: target {target!r} is itself an alias")

    # Model facts.
    for model_id, facts in models.items():
        if not isinstance(facts, dict):
            err(f"models.{model_id}: must be an object")
            continue
        for field in ("context", "max_output"):
            value = facts.get(field)
            if value is not None and (not isinstance(value, int)
                                      or isinstance(value, bool) or value <= 0):
                err(f"models.{model_id}.{field} must be a positive integer")
        for field in ("reasoning", "fixed_sampling"):
            if field in facts and not isinstance(facts[field], bool):
                err(f"models.{model_id}.{field} must be true or false")

    return errors


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("catalog", help="catalog.json to check")
    parser.add_argument("--base", metavar="CATALOG",
                        help="built-in document an overlay is merged over")
    parser.add_argument("--known-id", action="append", default=[], metavar="ID",
                        help="extra model id to accept as existing (repeatable)")
    args = parser.parse_args(argv)

    try:
        doc = load(args.catalog)
        base = load(args.base) if args.base else None
    except (OSError, ValueError) as e:
        print(f"FAIL {args.catalog}: {e}")
        return 1

    known = table_ids(LLMTRIM_TABLES) | set(args.known_id)
    errors = validate(doc, base, known)
    if errors:
        for e in errors:
            print(f"FAIL {e}")
        print(f"{args.catalog}: {len(errors)} problem(s)")
        return 1
    providers = doc.get("providers", {})
    print(f"OK {args.catalog}: schema_version {doc.get('schema_version')}, "
          f"{len(providers)} providers, {len(doc.get('models', {}))} models, "
          f"{len(doc.get('families', []))} family rules, "
          f"{sum(len(t) for t in doc.get('aliases', {}).values())} model aliases")
    return 0


if __name__ == "__main__":
    sys.exit(main())
