#!/usr/bin/env python3
"""Turn an OpenAI-compatible host's GET /models answer into dirge catalog models.

Written for Venice.ai (https://api.venice.ai/api/v1/models), whose entries
carry a `model_spec` block:

    model_spec.availableContextTokens          -> models.<id>.context
    model_spec.capabilities.supportsReasoning  -> models.<id>.reasoning

Only text models with `capabilities.supportsFunctionCalling` are kept: dirge
is an agent, and a model that cannot call tools cannot drive it. Models
flagged `offline` are skipped. `maxCompletionTokens` is NOT emitted as
`max_output`: it is the host's completion cap, not the model's.

Usage (stdlib only; run with `python3 -I`):

    # print the models map
    python3 -I scripts/catalog/venice_models_to_catalog.py venice-models.json

    # leave out ids dirge already knows from another table, so one host's
    # hosting limits never override the model's own facts for every provider
    python3 -I scripts/catalog/venice_models_to_catalog.py venice-models.json \
        --exclude-ids-from src/llmtrim/data/model_context.json

    # merge into the built-in catalog: new ids are added, an id the catalog
    # already has keeps every field it sets and only gains the missing ones
    python3 -I scripts/catalog/venice_models_to_catalog.py venice-models.json \
        --exclude-ids-from src/llmtrim/data/model_context.json \
        --merge-into src/catalog/data/catalog.json

The input may be the raw `/models` answer (`{"data": [...]}`) or a bare list.
"""

import argparse
import json
import sys

SOURCE_TAG = "venice /models"


def load_entries(path):
    with open(path, encoding="utf-8") as f:
        doc = json.load(f)
    if isinstance(doc, dict):
        doc = doc.get("data", [])
    if not isinstance(doc, list):
        raise SystemExit(f"{path}: expected a /models answer with a `data` list")
    return doc


def known_ids(paths):
    """Ids named by other tables: a {"models": {...}} document or a bare map."""
    ids = set()
    for path in paths:
        with open(path, encoding="utf-8") as f:
            doc = json.load(f)
        table = doc.get("models", doc) if isinstance(doc, dict) else {}
        ids.update(table.keys())
    return ids


def model_facts(entry):
    """The catalog facts for one /models entry, or None to skip it."""
    if entry.get("type", "text") != "text":
        return None
    spec = entry.get("model_spec") or {}
    caps = spec.get("capabilities") or {}
    if not caps.get("supportsFunctionCalling"):
        return None
    if spec.get("offline"):
        return None
    facts = {}
    context = spec.get("availableContextTokens") or entry.get("context_length")
    if isinstance(context, int) and context > 0:
        facts["context"] = context
    if isinstance(caps.get("supportsReasoning"), bool):
        facts["reasoning"] = caps["supportsReasoning"]
    facts["source"] = SOURCE_TAG
    return facts


def build_models(entries, exclude):
    models = {}
    for entry in entries:
        model_id = entry.get("id")
        if not isinstance(model_id, str) or not model_id or model_id in exclude:
            continue
        facts = model_facts(entry)
        if facts is not None:
            models[model_id] = facts
    return dict(sorted(models.items()))


def merge_into(path, models):
    with open(path, encoding="utf-8") as f:
        catalog = json.load(f)
    existing = catalog.setdefault("models", {})
    added = filled = 0
    for model_id, facts in models.items():
        if model_id not in existing:
            existing[model_id] = facts
            added += 1
            continue
        current = existing[model_id]
        gained = []
        for key, value in facts.items():
            if key == "source":
                continue  # a curated entry keeps its own provenance
            if key not in current:
                current[key] = value
                gained.append(key)
                filled += 1
        if gained:
            # Say where the filled fields came from, beside the curated
            # provenance. Idempotent: a re-run gains nothing and adds nothing.
            note = f"{', '.join(gained)} from {SOURCE_TAG}"
            current["source"] = "; ".join(
                part for part in (current.get("source"), note) if part)
    catalog["models"] = dict(sorted(existing.items()))
    with open(path, "w", encoding="utf-8") as f:
        json.dump(catalog, f, indent=2, ensure_ascii=False)
        f.write("\n")
    print(f"merged into {path}: {added} model(s) added, {filled} field(s) filled",
          file=sys.stderr)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("models_json", help="saved GET /models answer")
    parser.add_argument("--exclude-ids-from", action="append", default=[],
                        metavar="FILE",
                        help="skip ids named in this table (repeatable)")
    parser.add_argument("--merge-into", metavar="CATALOG",
                        help="merge into this catalog.json instead of printing")
    args = parser.parse_args(argv)

    models = build_models(load_entries(args.models_json),
                          known_ids(args.exclude_ids_from))
    if args.merge_into:
        merge_into(args.merge_into, models)
    else:
        json.dump(models, sys.stdout, indent=2, ensure_ascii=False)
        sys.stdout.write("\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
