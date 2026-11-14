# Model catalog

dirge keeps what it knows about providers and models in a **catalog**: a JSON
document that names each provider preset, its default model, the rules that
tell which provider a model id belongs to, model-name aliases, and per-model
facts such as the context window. New GPT, Claude, Gemini or Kimi releases and
new OpenAI-compatible hosts are added by editing this data. No Rust changes.

You can extend or override the built-in catalog with your own file. This page
covers how the layers stack, what the document looks like, and the everyday
jobs: adding a host, bumping a default, refreshing a host's model list.

- [Layers](#layers)
- [The document](#the-document)
- [Overlay files](#overlay-files)
- [Merge rules](#merge-rules)
- [Adding an OpenAI-compatible host (Venice.ai)](#adding-an-openai-compatible-host-venice-ai)
- [Bumping a default model](#bumping-a-default-model)
- [Refreshing a host's model list](#refreshing-a-hosts-model-list)
- [Validating a catalog](#validating-a-catalog)

## Layers

Settings are resolved in this order. The first layer that answers wins:

1. **Your explicit configuration.** `--provider` / `--model` on the command
   line, then `config.json` (`provider`, `model`, `providers.<name>.*`,
   `context_window`). A `providers.<name>` entry in `config.json` always beats
   a catalog preset of the same name. See [config.md](config.md#providers-and-roles).
2. **Your catalog overlays,** in order: `$XDG_CONFIG_HOME/dirge/catalog.json`,
   then the file named by `$DIRGE_CATALOG`.
3. **The built-in catalog** compiled into dirge
   (`src/catalog/data/catalog.json`).
4. **Hard fallbacks** in code: the bundled models.dev snapshot for context
   windows, and a 128k context window when nothing knows the model.

A provider preset only supplies *data*: a base URL, the environment variable
that holds the key, a default model. How dirge talks to the provider (the wire
dialect and the auth flow) is a fixed set of built-in **provider types**:
`openai`, `openai-responses`, `anthropic`, `gemini`, `deepseek`, `glm`,
`cerebras`, `opencode`, `kimi`, `ollama`, `openrouter`, `requesty`, `opper`,
`cheaperinference`, `custom`. A new host that speaks one of these dialects,
usually OpenAI's Chat Completions, needs only a preset.

## The document

```json
{
  "schema_version": 1,
  "updated": "2026-11-14",
  "providers": {
    "venice": {
      "provider_type": "openai",
      "aliases": ["venice-ai"],
      "base_url": "https://api.venice.ai/api/v1",
      "api_key_env": "VENICE_API_KEY",
      "default_model": "kimi-k3-1-pro",
      "models_endpoint": "/models",
      "catalog_scoped": true
    },
    "openai": { "provider_type": "openai", "default_model": "gpt-6.1-sol" }
  },
  "families": [
    { "provider": "kimi", "exact": ["k3"], "prefix": ["kimi-", "k3."], "exclude_prefix": [] },
    { "provider": "openai", "prefix": ["gpt-", "chatgpt", "codex"], "exclude_prefix": ["gpt-oss-"] }
  ],
  "aliases": {
    "openai-codex": { "gpt-6": "gpt-6-sol", "gpt-6.1": "gpt-6.1-sol" }
  },
  "models": {
    "gpt-6.1-sol": { "context": 1050000, "max_output": 128000, "reasoning": true },
    "kimi-k3.1-pro": { "context": 1048576, "max_output": 131072, "reasoning": true, "fixed_sampling": true }
  }
}
```

Only `schema_version` is required. dirge ignores fields it does not know, so a
newer catalog still loads in an older dirge.

### `providers.<name>`: provider presets

| Field | Meaning |
|-------|---------|
| `provider_type` | The built-in behavior (dialect + auth) this preset uses. |
| `aliases` | Other names that select this preset (`--provider venice-ai`). |
| `base_url` | API base URL. |
| `api_key_env` | Environment variable that holds the API key. |
| `auth` | Auth mode, as in `config.json` (e.g. `chatgpt` for the Codex OAuth preset). |
| `default_model` | Model used when you name this provider but no model. |
| `models_endpoint` | Path (relative to `base_url`) that lists the host's models; used by refresh tooling. |
| `catalog_scoped` | `true` for hosts that serve many model families. While this provider is active, `/model <id>` keeps the current client instead of rerouting to the provider the id's family points at. Without it, `/model claude-opus-5-5` on Venice would jump to Anthropic. |

`openai-codex` is the preset for an `openai` provider that signs in with
ChatGPT (Codex OAuth). Its `default_model` replaces the OpenAI default when you
did not pick a model yourself.

### `families`: which provider a model id belongs to

`/model <id>` uses these rules to send an id to a configured provider of the
right kind. Rules are checked **in order and the first match wins**. A rule
matches a lower-cased id when the id is one of `exact`, or starts with one of
`prefix` and with none of `exclude_prefix`. OpenRouter-style `vendor/` prefixes
are stripped before matching (`deepseek/deepseek-v4-pro` reads as DeepSeek).
OpenAI `o`-series ids (`o3`, `o4-mini`) are recognized in code.

Local and self-hosted names (`llama3`, `qwen3:32b`) deliberately match no rule,
because the name says nothing reliable about who serves it. `gpt-oss-*` is
excluded from OpenAI for the same reason: an open-weight model is not hosted by
OpenAI's API.

### `aliases.<provider>`: model-name aliases

A per-provider map from a short or old id to the id that provider really
serves. The built-in catalog maps `gpt-6` → `gpt-6-sol` and `gpt-6.1` →
`gpt-6.1-sol` for `openai-codex`, because the ChatGPT backend only serves
the tiered names.

### `models.<id>`: model facts

| Field | Meaning |
|-------|---------|
| `context` | Context window in tokens. It sits below your explicit `providers.<name>.context_window` and top-level `context_window`, and above the bundled models.dev snapshot. |
| `max_output` | Largest completion the model produces, in tokens. Only set when the vendor documents it. |
| `reasoning` | The model thinks before answering (it accepts reasoning/effort parameters). |
| `fixed_sampling` | The model rejects sampling overrides. dirge omits `temperature` / `top_p` for it (Kimi K3.1). |
| `reasoning_effort` | Effort levels the vendor documents, for reference. |
| `source` | Free text noting where the facts came from. Informational. |

## Overlay files

You can put your own catalog in either of two places. dirge reads both if they
exist, in this order:

1. `$XDG_CONFIG_HOME/dirge/catalog.json`, which is usually
   `~/.config/dirge/catalog.json`. It sits next to `config.json`.
2. The path in `$DIRGE_CATALOG`, if that variable is set. Use it for a
   per-project or per-shell catalog, or to try an edit without touching
   your config directory:

   ```sh
   DIRGE_CATALOG=./my-catalog.json dirge --provider venice
   ```

An overlay uses the same format as the built-in document, with
`"schema_version": 1`, and only needs the parts you are changing. If an overlay
is malformed, dirge logs a warning, skips that file and starts normally.

## Merge rules

Each overlay is merged over the result so far:

- **`providers` and `models`** merge by key. An overlay entry for an existing
  name replaces only the fields it sets and keeps the rest. A new name is added.
- **`families`** from the overlay are **prepended**, so your rules are checked
  before the built-in ones and win any tie.
- **`aliases`** merge per provider: your `aliases.openai-codex` entries are
  added to the built-in ones, and an entry with the same source id replaces
  the built-in one.

So this overlay changes only Gemini's default and leaves every other Gemini
field (aliases, key variable) as shipped:

```json
{ "schema_version": 1, "providers": { "gemini": { "default_model": "gemini-4-carbon" } } }
```

## Adding an OpenAI-compatible host (Venice.ai)

Venice.ai serves models from many vendors behind one OpenAI-compatible
endpoint. The built-in catalog already includes it, and here is how that
preset is built. You would write the same thing for any other host.

1. **Write the preset.** Pick a name, set `provider_type` to the dialect the
   host speaks (`openai` for Chat Completions), and give the base URL and key
   variable:

   ```json
   {
     "schema_version": 1,
     "providers": {
       "venice": {
         "provider_type": "openai",
         "aliases": ["venice-ai"],
         "base_url": "https://api.venice.ai/api/v1",
         "api_key_env": "VENICE_API_KEY",
         "default_model": "kimi-k3-1-pro",
         "models_endpoint": "/models",
         "catalog_scoped": true
       }
     }
   }
   ```

   `catalog_scoped` is set because Venice serves `kimi-*`, `claude-*`,
   `gemini-*` and `openai-gpt-*` ids. Without it, `/model claude-opus-5-5`
   would leave Venice for the Anthropic provider.

2. **Use it:**

   ```sh
   export VENICE_API_KEY="..."
   dirge --provider venice                        # kimi-k3-1-pro
   dirge --provider venice --model claude-opus-5-5
   ```

   Inside a session, `/model gemini-4-argon` switches models and stays on
   Venice.

3. **Add model facts** so dirge knows each model's context window. Rather than
   typing them, generate them from the host's model list (see
   [Refreshing a host's model list](#refreshing-a-hosts-model-list)).

Venice uses its own ids. They are often a vendor id with dots turned into
dashes, e.g. `kimi-k3-1-pro` for Moonshot's `kimi-k3.1-pro` and
`openai-gpt-61-sol` for `gpt-6.1-sol`. Use the id the host lists.

If your dirge predates the catalog, the same host works as a plain
`config.json` provider entry:

```json
{
  "providers": {
    "venice": {
      "provider_type": "openai",
      "base_url": "https://api.venice.ai/api/v1",
      "api_key_env": "VENICE_API_KEY",
      "model": "kimi-k3-1-pro"
    }
  }
}
```

## Bumping a default model

When a vendor ships a new flagship, the default is one field.

- **Locally, for yourself:** add an overlay entry, e.g. in
  `~/.config/dirge/catalog.json`:

  ```json
  {
    "schema_version": 1,
    "providers": { "openai": { "default_model": "gpt-6.1-sol" } },
    "models": { "gpt-6.1-sol": { "context": 1050000, "max_output": 128000, "reasoning": true } }
  }
  ```

  Adding the model's facts too means its context window is right from the
  first turn.

- **In dirge itself:** edit `providers.<name>.default_model` in
  `src/catalog/data/catalog.json`, add or update `models.<id>`, bump
  `updated`, run the validator, and note the change under `Unreleased` in
  `CHANGELOG.md`. For ChatGPT-login users, also bump
  `providers.openai-codex.default_model` and add any short alias under
  `aliases.openai-codex`.

A `model` you set in `config.json` or with `--model` is never replaced by a
default bump.

## Refreshing a host's model list

Hosts add and retire models all the time. To regenerate the model facts from
a host's `GET /models` answer:

```sh
# 1. Save the host's model list
curl -s -H "Authorization: Bearer $VENICE_API_KEY" \
  https://api.venice.ai/api/v1/models > venice-models.json

# 2. Preview the models map it produces
python3 -I scripts/catalog/venice_models_to_catalog.py venice-models.json

# 3. Merge it into a catalog: your overlay, or the built-in one
python3 -I scripts/catalog/venice_models_to_catalog.py venice-models.json \
  --exclude-ids-from src/llmtrim/data/model_context.json \
  --merge-into src/catalog/data/catalog.json
```

The script uses only the Python standard library. It keeps only **text models
that support function calling**, because dirge is an agent and a model that
cannot call tools cannot drive it. Offline models are skipped. For each model
it reads `model_spec.availableContextTokens` as `context` and
`model_spec.capabilities.supportsReasoning` as `reasoning`.

The merge only adds. A new id is added, and an id the catalog already has
keeps every field it sets and only gains missing ones, so curated facts are
never overwritten. Running it twice changes nothing. `--exclude-ids-from`
skips ids another table already describes, so one host's serving limits do not
override a model's own facts for every provider.

Other hosts' `/models` answers have other shapes. The script is written for
Venice's `model_spec` block and is the template for other hosts.

A built-in `dirge models refresh` command is **planned**. It will fetch
`{base_url}{models_endpoint}` for a preset and write the result into your
overlay, replacing steps 1 to 3.

## Validating a catalog

```sh
# the built-in catalog
python3 -I scripts/catalog/validate_catalog.py src/catalog/data/catalog.json

# an overlay, checked against the built-in document it is merged over
python3 -I scripts/catalog/validate_catalog.py ~/.config/dirge/catalog.json \
  --base src/catalog/data/catalog.json
```

The validator checks that `schema_version` is 1, that every `default_model`
is a catalog model or an id dirge already knows, that family rules and alias
maps name existing presets, that no provider alias is declared twice, and
that numbers and flags have the right types. It exits non-zero on any
problem.
