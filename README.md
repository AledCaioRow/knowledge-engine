# Knowledge Engine

A local-first system for storing, organising, linking, and retrieving files, fragments,
ideas, and references through many **computed routes** instead of fixed folders.

Everything is a **node**. A node may carry file bytes (a content-addressed **blob**), has a
governed, versioned **definition**, carries **facets** (controlled navigation metadata), and
may have **edges** to other nodes. You reach a node by *route* — `format → pdf`,
`topic → retrieval`, `source → local` — never by a stored folder path.

Guiding principle: **do less, but make every piece real.** Unsupported capability is reported
honestly (`unsupported`, a real error, `null`) — never faked.

See [`docs/`](docs/) for the project vision (`PROJECT_OVERVIEW.md`), the binding
architecture contract (`ARCHITECTURE_LOCK.md`), and future UI requirements
(`UI_REQUIREMENTS.md`).

---

## Status

This is milestone 1 — **"Hello Knowledge Engine"** — plus a complete **read and write API**
so a UI can now be built against the engine. You can:

- **Ingest** a file (blob stored once by SHA-256, a typed/validated/faceted node created,
  honest extraction).
- **Read**: retrieve, list, browse by route, download bytes, read the navigation tree.
- **Write**: tag facets, link nodes with edges, and view relationships — all through a
  transactional **operation-bundle layer** with full **undo** and an audit history.

Every structural change goes through the operation layer (architecture rule 28): it
validates the whole bundle, applies it in one transaction, and records inverse operations
so any change can be undone.

---

## Quickstart

Requires a recent Rust toolchain (the crate uses `edition = "2024"`).

```bash
# build, lint, test
cargo build
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test          # unit tests + HTTP integration tests (read + write)

# run (defaults shown; override via env)
KNOWLEDGE_ENGINE_BIND=127.0.0.1:8080 \
DATABASE_URL=sqlite://data/knowledge_engine.sqlite \
BLOB_DIR=data/blobs \
cargo run
```

On startup the server creates `data/`, opens SQLite (WAL, foreign keys on), and runs the
embedded migration (`migrations/0001_core.sql`), which seeds the base definitions,
dimensions, facets, and edge types.

### Configuration

| Env var | Default | Meaning |
|---------|---------|---------|
| `KNOWLEDGE_ENGINE_BIND` | `127.0.0.1:8080` | Socket address to bind. |
| `DATABASE_URL` | `sqlite://data/knowledge_engine.sqlite` | SQLite database URL. |
| `BLOB_DIR` | `data/blobs` | Root of the content-addressed blob store. |

A `.env` file is loaded automatically if present.

---

## HTTP API

All responses are JSON unless noted. Errors share one envelope:

```json
{ "error": { "code": "not_found", "message": "node not found: …", "details": null } }
```

CORS is permissive (local-first, single-user) so a UI on another port can call the engine.

### `GET /health`
Liveness probe.
```json
{ "status": "ok", "service": "knowledge-engine" }
```

### `POST /ingest`  *(multipart/form-data, field `file`)*
Stores the bytes once, creates a node, runs honest extraction, applies the definition's
default facets. Returns the created node.

```bash
curl -F "file=@hello.txt" localhost:8080/ingest
```
```jsonc
{
  "node": {
    "id": "01KW…",                 // ULID
    "node_kind": "File",
    "definition_id": "plain_text",
    "definition_version": 1,
    "source_type": "Local",
    "title": "hello",
    "content_hash": "d8a86f8c…",   // SHA-256
    "mime": "text/plain",
    "metadata": { "original_filename": "hello.txt", "byte_size": 30, "mime": "text/plain",
                  "extracted_text": "…" },
    "extraction_status": "Completed",   // or "Unsupported" / "Failed" — never faked
    "extracted_text": "…",
    "extraction_error": null
    // …extraction bookkeeping, timestamps…
  }
}
```
Metadata that fails the definition's schema returns `422` with the field-level issues in
`error.details`.

### `GET /nodes`
List nodes, newest first. Optional **route filter** via `dimension` + `value`
(both required together). Paging via `limit` (default 100, max 500) and `offset`.

```bash
curl "localhost:8080/nodes"
curl "localhost:8080/nodes?dimension=format&value=pdf&limit=50"
```
```jsonc
{ "nodes": [ /* full node objects */ ], "count": 1,
  "route": { "dimension": "format", "value": "pdf" } }   // present only when filtering
```

### `GET /nodes/{id}`
One node plus its applied facets — everything a detail panel needs in a single call.
`404` if the node does not exist.
```jsonc
{ "node": { /* … */ },
  "facets": [ { "id": "facet_format_text", "dimension": "format",
                "value": "text", "cardinality": "Single" } ] }
```

### `GET /nodes/{id}/content`
Streams the original stored bytes with the node's MIME type and a
`Content-Disposition` filename. `404` if the node has no blob (e.g. a concept/external_ref).

### `GET /definitions`
The governed, versioned types (for a UI's type picker / filters).
```jsonc
{ "definitions": [ { "key": { "id": "plain_text", "version": 1 }, "name": "plain_text",
                     "parent": null, "field_schema": { "fields": { … } },
                     "default_facets": [ … ], "extraction_strategy": "plain_text" } ],
  "count": 4 }
```

### `GET /navigator`
The full **route tree**: every dimension with its facet values and a live node count —
the data the keyboard-first Navigator renders.
```jsonc
{ "dimensions": [
    { "name": "format", "description": "…", "cardinality": "Single",
      "facets": [ { "id": "facet_format_text", "dimension": "format",
                    "value": "text", "node_count": 1 }, … ] },
    { "name": "source", "cardinality": "Single", "facets": [ … ] },
    { "name": "topic",  "cardinality": "Multi",  "facets": [ … ] },
    { "name": "vault",  "cardinality": "Single", "facets": [ … ] } ] }
```

### Relationships — Links View

#### `GET /nodes/{id}/links`
Every relationship touching a node, split by direction, with neighbour titles — the data a
Links View renders.
```jsonc
{ "node_id": "01KW…",
  "outgoing": [ { "id": "01KW…", "edge_type": "RELATED", "neighbour_id": "01KX…",
                  "neighbour_title": "paper", "metadata": {}, "created_at": "…" } ],
  "incoming": [ … ] }
```

#### `POST /nodes/{id}/edges`
Create an edge from this node. Validated against the source definition's allowed edge types
and rejected if it would create a cycle in an acyclic relationship. Returns the bundle
receipt and the refreshed Links View.
```bash
curl -X POST localhost:8080/nodes/$A/edges \
  -H 'content-type: application/json' \
  -d '{ "to_node_id": "'$B'", "edge_type": "RELATED", "metadata": {} }'
```

### Facet tagging

#### `POST /nodes/{id}/facets`
Tag a node with a facet — by `facet_id`, or by `dimension` + `value`. Returns the bundle
receipt and the node's facets after the change.
```bash
curl -X POST localhost:8080/nodes/$ID/facets \
  -H 'content-type: application/json' \
  -d '{ "dimension": "topic", "value": "retrieval" }'
```

#### `DELETE /nodes/{id}/facets/{facet_id}`
Remove a facet from a node.

### Operation bundles (canonical mutation + undo)

All mutations above are convenience wrappers over this layer. A client (including an
AI/MCP client) may also submit bundles directly.

#### `POST /operations`
Apply a validated bundle in one transaction.
```jsonc
// request
{ "actor": "user",                          // system | user | ai
  "operations": [
    { "op": "add_facet",   "node_id": "…", "facet_id": "facet_topic_data" },
    { "op": "create_edge", "from_node_id": "…", "to_node_id": "…",
      "edge_type": "RELATED", "metadata": {} } ] }
// response (receipt)
{ "bundle_id": "01KW…", "status": "applied", "risk_level": "normal",
  "actor": "user", "operation_count": 2, "applied_changes": 2 }
```
Operation kinds: `add_facet`, `remove_facet`, `create_edge`, `delete_edge`. Idempotent
no-ops (e.g. adding a facet already present) are not counted in `applied_changes` and have
no inverse. A single invalid operation rolls back the whole bundle.

#### `POST /operations/{id}/undo`
Replay a bundle's inverse operations and mark it `reverted`.

#### `GET /operations`
Recent bundle history (for an undo stack / audit view).

Errors use the same envelope; e.g. a disallowed edge type or a cycle returns `422`, a
missing node `404`, an empty bundle `400`.

---

## Building a UI against this

A minimal client flow:

1. `GET /navigator` → render the route tree (dimensions → values + counts).
2. `GET /nodes` (or `GET /nodes?dimension=…&value=…`) → render the results list for the
   selected route.
3. `GET /nodes/{id}` → render the detail panel (node + facets).
4. `GET /nodes/{id}/content` → inline preview / download original bytes.
5. `GET /nodes/{id}/links` → render the Links View around the selected node.
6. `POST /ingest` → add a file; show `extraction_status` honestly (a `pdf` ingests fine as
   `Unsupported` — it is a valid, stored node, just not yet text-extractable).
7. `POST /nodes/{id}/facets`, `POST /nodes/{id}/edges`, `POST /operations` → mutate the
   graph; keep the returned `bundle_id` so a global **Undo** can call
   `POST /operations/{id}/undo`.

A concrete design for that interface lives in the project's UI design notes; the read and
write APIs above provide everything it needs.

---

## Architecture at a glance

```
src/
  model/       pure data types (no IO)
  engine/      pure domain logic — definition inheritance, metadata validation
  storage/     SQLite repositories (blob, definition, node, facet, edge) + blob store
  ops/         operation-bundle layer — validate, apply-in-transaction, undo, audit
  api/         axum HTTP surface (health, ingest, nodes, edges, definitions,
               navigator, operations)
migrations/    schema + seed data
docs/          vision, architecture contract, UI requirements
tests/         end-to-end HTTP tests over the real migration (read + write)
```

Layering is one-directional: `api → ops`/`engine` (pure logic) and `api → storage → model`.
All structural mutations flow through `ops`, the single writer for facets and edges. The
pure layers are unit-tested in isolation; `tests/read_api.rs` and `tests/write_api.rs`
exercise the real router + real migration end-to-end.

---

## Honesty contract (selected rules)

- No fabricated extracted text. `unsupported`/`failed` stay visibly so.
- Storage support and extraction support are separate questions — a file type can be stored
  even when it is not yet extractable.
- Blobs are content-addressed and de-duplicated; blob bytes are **never** auto-deleted.
- Definitions pin an exact `id + version`; child fields override parent fields.
- Unknown metadata fields are preserved (in `schema_overlay`), never silently dropped.

The full list is in [`docs/ARCHITECTURE_LOCK.md`](docs/ARCHITECTURE_LOCK.md).
