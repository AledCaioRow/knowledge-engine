# Architecture Lock — Knowledge Engine

This file is the repo-level architecture contract.

No database schema or Rust implementation should violate these rules.

No stubs. No fake features. Unsupported capability must be represented honestly as null, unsupported, not_applicable, or a structured validation error.

## Core model

The engine is built around:

- Node: one thing in the knowledge system.
- Blob: file bytes stored by SHA-256 content hash.
- Definition: the governed, versioned meaning/type of a node.
- Facet: controlled navigation metadata.
- Edge: directed relationship between nodes.
- Operation Bundle: validated user/AI change.
- Change Log: undo/history for mutations.

## Node kind vs definition vs MIME

These are separate.

node_kind is the structural category used by the engine.

Allowed node_kind values:

- file
- fragment
- concept
- external_ref
- api_object

definition is the meaningful governed type.

Examples:

- plain_text@v1
- generic_pdf@v1
- research_paper@v1
- invoice@v1
- email@v1
- idea@v1

mime is the physical/media format where relevant.

Examples:

- text/plain
- application/pdf
- image/png

Example node:

- node_kind: file
- mime: application/pdf
- definition_id: research_paper
- definition_version: 1

## Non-negotiable rules

1. Definitions support inheritance, variants, versions, migrations, and per-node overlays.
2. A node pins one exact definition version: definition_id + definition_version.
3. Effective schemas are computed root-to-leaf through parent_definition_id.
4. Child definition fields override parent definition fields on name clash.
5. Definition inheritance cycles are rejected.
6. Metadata uses one small schema format: type, required, enum_values, description, range/format fields.
7. Metadata validation checks required fields and type matches.
8. Unknown metadata fields are not silently dropped.
9. Unknown or one-off fields must be kept in schema_overlay or reported for user decision.
10. Facet dimensions have cardinality: single or multi.
11. A node may hold only one facet value in a single dimension unless explicitly replacing.
12. Duplicate facet assignments are idempotent or rejected, but never duplicated.
13. Default facets from definitions carry definition provenance.
14. User-assigned facets override/yield priority over definition-assigned facets.
15. Edges are directed: from_node_id, to_node_id, edge_type.
16. Edge types are validated against the source node definition's allowed edge types, unless the definition allows global edge types.
17. Hierarchical/acyclic edge types must reject cycles.
18. Deleting a node must cascade-delete its edges through an operation bundle so undo can restore them.
19. All user/AI structural changes apply as operation bundles in one transaction.
20. Every operation in a bundle must be validated before any operation is applied.
21. Any operation failure rolls back the full bundle.
22. Every applied bundle is logged with inverse operations for undo.
23. Migrating a node between definitions must never silently lose metadata.
24. Migration decisions for schema overlays must be logged.
25. Extraction status must be honest.
26. Unsupported extraction returns extracted_text = null and a real extraction_error.
27. Blob orphan cleanup is manual only. Never auto-delete file bytes.
28. AI may propose changes only through the operation layer. No raw SQL. No direct writes. No code mutation.

## Extraction statuses

Allowed extraction statuses:

- not_applicable
- pending
- completed
- partial
- unsupported
- failed

Use extracted_at, not completed_at.

Extraction fields:

- extraction_status
- extraction_strategy
- extracted_text
- extraction_error
- retry_count
- last_retried_at
- extracted_at
- extract_signature

No fabricated extracted text.

## Required functions later

Definitions:

- compute_effective_schema(definition_id, definition_version)
- validate_metadata_against_definition(metadata, effective_schema)

Facets:

- apply_facets(node_id, facets, replace)

Edges:

- validate_edge_creation(from_node_id, to_node_id, edge_type)
- would_create_hierarchical_cycle(from_node_id, to_node_id, edge_type)

Operations:

- apply_operation_bundle(bundle)
- undo_operation_bundle(bundle_id)

Migration:

- plan_node_definition_migration(node_id, to_definition_id, to_definition_version)
- apply_node_definition_migration(plan)

Blobs:

- find_orphaned_blobs()
- find_missing_blobs()
- cleanup_orphaned_blobs()

## First real target: Hello Knowledge Engine

The first working milestone must prove:

- server runs
- SQLite schema exists
- blob store works
- definitions table exists
- seeded definitions exist:
  - plain_text@v1
  - generic_pdf@v1
  - generic_image@v1
  - generic_file@v1
- hello.txt ingests
- bytes are stored by SHA-256 hash
- node is created with exact definition version
- default metadata is real
- default facets are real
- plain text extraction is real
- unsupported extraction is honest
- node can be retrieved
- bytes can be retrieved

No fake AI.
No fake Gmail.
No fake PDF extraction.
No UI yet.

---

## Storage support vs extraction support

The engine must separate **storage support** from **extraction support**.

A file type can be storable even if it is not extractable yet.

Rules:

1. Blob storage accepts bytes regardless of file type.
2. Ingest should not fail just because extraction is unsupported.
3. Unsupported extraction must use:
   - `extraction_status = unsupported`
   - `extracted_text = null`
   - a clear `extraction_error`
4. A file can still become a valid node even when extraction is unsupported.
5. Extraction support can be added later without changing blob storage.
6. The engine must never fabricate extracted text.
7. The engine must never pretend unsupported extraction succeeded.

Example:

PDF before PDF extraction exists:

- bytes are stored
- blob record is created
- node is created
- definition is `generic_pdf@v1`
- facets are applied
- extraction_status is `unsupported`
- extracted_text is `null`

This is valid ingest.

Storage asks: "Can we safely keep this thing?"

Extraction asks: "Can we understand content from this thing?"

Those are separate questions.
