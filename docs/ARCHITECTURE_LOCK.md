# Architecture Lock — Knowledge Engine

No database schema or Rust implementation should violate these rules.

## Core model

The engine is built around:

- Node: one thing in the knowledge system
- Blob: file bytes stored by SHA-256 hash
- Document Definition: what a node means
- Facet: controlled navigation metadata
- Edge: directed relationship between nodes
- Operation Bundle: validated user/AI change
- Change Log: undo/history for mutations

## Non-negotiable rules

1. Document definitions support inheritance, variants, versions, migrations, and per-node overlays.
2. Effective schemas are computed root-to-leaf. Child fields override parent fields. Cycles are rejected.
3. Metadata uses one small schema format: type, required, enum_values, description.
4. Metadata validation checks required fields and type matches.
5. A node may hold only one facet per dimension unless the dimension is explicitly multi-value.
6. Duplicate facet assignments are rejected.
7. Edges are directed: from_node_id, to_node_id, edge_type.
8. Edge types are validated against allowed edge rules.
9. Hierarchical edge types must reject cycles.
10. All user/AI structural changes apply as operation bundles in one transaction.
11. Validate every operation before applying any operation.
12. Any operation failure rolls back the full bundle.
13. Every applied bundle is logged for undo.
14. Migrating a node between definitions must never silently lose metadata.
15. Schema overlay migration decisions must be logged.
16. Extraction status must be honest: not_applicable, completed, unsupported, failed, pending.
17. Unsupported extraction returns null text and an honest extraction_error.
18. Blob orphan cleanup is manual only. Never auto-delete file bytes.

## First build target

Build only "Hello Knowledge Engine":

- Rust server runs
- SQLite schema exists
- blob store works
- document_definitions table exists
- seeded definitions exist:
  - plain_text@v1
  - generic_pdf@v1
  - generic_image@v1
  - generic_file@v1
- hello.txt ingests
- bytes stored by SHA-256 hash
- node created with exact document_definition_id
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
