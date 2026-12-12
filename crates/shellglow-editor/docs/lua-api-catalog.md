<!-- SPDX-License-Identifier: GPL-3.0-only -->
# API catalog format

The editor knows no scripting API by itself. A runtime that offers one (the Lua runtime, for example)
generates an **API catalog**, a JSON file that describes its modules, functions and constants. The editor
reads it to offer completion, signature help and hover. The catalog is data only: the editor never runs
anything from it.

The Rust types are in `src/catalog.rs` (`ApiCatalog` and the types it contains); they derive `Serialize`, so a
runtime written in Rust can build a catalog from the same types.

## Fields

### Catalog

| Field | Type | Required | Meaning |
|---|---|---|---|
| `format` | integer | yes | The catalog format. Always `1` for this version. |
| `language` | string | yes | The editor language id the catalog applies to, such as `lua`. Compared without case. |
| `name` | string | yes | What the API is called, for display. |
| `version` | string | no | The API's version, for display. |
| `modules` | array of modules | no | The API's modules. |
| `globals` | array of functions | no | Functions outside any module. |

### Module

| Field | Type | Required | Meaning |
|---|---|---|---|
| `name` | string | yes | The full dotted name, such as `example.fs`. A module `a.b` makes `a` complete as a module root and `b` complete after `a.`. |
| `doc` | string | no | Markdown. |
| `functions` | array of functions | no | |
| `constants` | array of constants | no | |
| `types` | array of types | no | Types the module returns or accepts (fields and methods). Read but not yet used for completion. |

### Function

| Field | Type | Required | Meaning |
|---|---|---|---|
| `name` | string | yes | The name inside its module, such as `read`. |
| `doc` | string | no | Markdown. |
| `params` | array of parameters | no | In call order. |
| `returns` | array of returns | no | In order (Lua functions can return several values). |
| `deprecated` | string | no | Present if deprecated: why, and what to use instead. Deprecated functions sort last. |

A **parameter** has `name` (required), `type`, `doc` and `optional` (boolean, default `false`).
A **return** has `type` and `doc`. A **constant** has `name` (required), `type`, `doc` and `value` (the value
as source text, for display). A **type** has `name` (required), `doc`, `fields` (each `name`, `type`, `doc`)
and `methods` (functions).

Types are free text written the way the language's users read them (`string`, `table`, `integer?`); the
editor shows them and does not check them.

## Versioning

- `format` changes only for a change an older editor would misread: a field removed, renamed or given a new
  meaning. The editor rejects a format it does not know (`CatalogError::UnsupportedFormat`).
- Adding a field is not a format change. Unknown fields are ignored, so a newer catalog still loads in an older
  editor, and an absent optional field takes its default.
- A catalog may be at most 8 MiB (`MAX_CATALOG_BYTES`).

## Example

```json
{
  "format": 1,
  "language": "lua",
  "name": "Example scripting API",
  "version": "0.1.0",
  "modules": [
    {
      "name": "example.fs",
      "doc": "Fictional file functions.",
      "functions": [
        {
          "name": "read",
          "doc": "Reads a whole file as text.",
          "params": [
            { "name": "path", "type": "string" },
            { "name": "encoding", "type": "string", "optional": true }
          ],
          "returns": [{ "type": "string" }]
        }
      ],
      "constants": [{ "name": "SEPARATOR", "type": "string", "value": "\"/\"" }]
    }
  ],
  "globals": []
}
```

A fuller one is `examples/lua-api.example.json`.

## Registering a catalog

```rust
use std::sync::Arc;
use shellglow_editor::catalog::{ApiCatalog, CatalogError, CatalogProvider};
use shellglow_editor::language::LanguageServices;

fn register(services: &mut LanguageServices, json: &str) -> Result<(), CatalogError> {
    let mut provider = CatalogProvider::new();
    provider.add(ApiCatalog::from_json(json)?);
    // More catalogs can be added; modules with the same name are merged.
    let provider = Arc::new(provider);
    services.register_completion("lua", provider.clone());
    services.register_signature("lua", provider.clone());
    services.register_hover("lua", provider);
    Ok(())
}
```

The provider answers only for documents whose language id matches a catalog's `language`, so registering it
for `*` is also safe.

What it offers:

- **Completion** after `.`: the members of the module before the dot (`example.fs.` offers `read`, `write`,
  `SEPARATOR`, …) and its sub-modules; at the top level, the module roots and the globals.
- **Signature help** inside a call such as `example.fs.read(path, |`: the signature and the active parameter,
  counting the commas directly inside the call (commas in strings, comments and nested brackets don't count).
- **Hover** on a module, function or constant name: its signature in a code block, then its documentation.
