PRAGMA foreign_keys = ON;

CREATE TABLE IF NOT EXISTS blobs (
  content_hash TEXT PRIMARY KEY,
  byte_size INTEGER NOT NULL,
  mime TEXT,
  stored_path TEXT NOT NULL,
  ingested_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS definitions (
  id TEXT NOT NULL,
  version INTEGER NOT NULL,
  name TEXT NOT NULL,
  parent_definition_id TEXT,
  parent_definition_version INTEGER,
  category TEXT NOT NULL CHECK (category IN ('content', 'reference', 'concept', 'fragment', 'live')),
  status TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('draft', 'active', 'deprecated')),
  description TEXT,
  field_schema TEXT NOT NULL DEFAULT '{}',
  default_metadata TEXT NOT NULL DEFAULT '{}',
  default_facets TEXT NOT NULL DEFAULT '[]',
  allowed_edge_types TEXT NOT NULL DEFAULT '[]',
  extraction_strategy TEXT,
  ai_extract_prompt TEXT,
  ai_filing_prompt TEXT,
  renderer_hint TEXT,
  icon TEXT,
  created_by TEXT NOT NULL DEFAULT 'system' CHECK (created_by IN ('system', 'user', 'ai')),
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,

  PRIMARY KEY (id, version),
  UNIQUE(name, version),

  CHECK (
    (parent_definition_id IS NULL AND parent_definition_version IS NULL)
    OR
    (parent_definition_id IS NOT NULL AND parent_definition_version IS NOT NULL)
  ),

  FOREIGN KEY (parent_definition_id, parent_definition_version)
    REFERENCES definitions(id, version)
);

CREATE TABLE IF NOT EXISTS nodes (
  id TEXT PRIMARY KEY,

  node_kind TEXT NOT NULL CHECK (
    node_kind IN ('file', 'fragment', 'concept', 'external_ref', 'api_object')
  ),

  definition_id TEXT NOT NULL,
  definition_version INTEGER NOT NULL,

  source_type TEXT NOT NULL CHECK (
    source_type IN ('local', 'downloaded', 'external_ref', 'api_synced', 'concept')
  ),

  title TEXT NOT NULL,

  content_hash TEXT REFERENCES blobs(content_hash),
  uri TEXT,
  connector TEXT,
  mime TEXT,

  schema_overlay TEXT NOT NULL DEFAULT '{}',
  metadata TEXT NOT NULL DEFAULT '{}',

  extraction_status TEXT NOT NULL DEFAULT 'pending' CHECK (
    extraction_status IN ('not_applicable', 'pending', 'completed', 'partial', 'unsupported', 'failed')
  ),
  extraction_strategy TEXT,
  extracted_text TEXT,
  extraction_error TEXT,
  retry_count INTEGER NOT NULL DEFAULT 0,
  last_retried_at TEXT,
  extracted_at TEXT,
  extract_signature TEXT,

  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  last_synced_at TEXT,

  FOREIGN KEY (definition_id, definition_version)
    REFERENCES definitions(id, version)
);

CREATE INDEX IF NOT EXISTS idx_nodes_definition
ON nodes(definition_id, definition_version);

CREATE INDEX IF NOT EXISTS idx_nodes_hash
ON nodes(content_hash);

CREATE INDEX IF NOT EXISTS idx_nodes_kind
ON nodes(node_kind);

CREATE INDEX IF NOT EXISTS idx_nodes_source_type
ON nodes(source_type);

CREATE TABLE IF NOT EXISTS dimensions (
  name TEXT PRIMARY KEY,
  description TEXT NOT NULL,
  cardinality TEXT NOT NULL DEFAULT 'multi' CHECK (cardinality IN ('single', 'multi')),
  created_by TEXT NOT NULL DEFAULT 'system' CHECK (created_by IN ('system', 'user', 'ai')),
  created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS facets (
  id TEXT PRIMARY KEY,
  dimension TEXT NOT NULL REFERENCES dimensions(name) ON DELETE CASCADE,
  value TEXT NOT NULL,
  parent_id TEXT REFERENCES facets(id),
  description TEXT,
  created_by TEXT NOT NULL DEFAULT 'user' CHECK (created_by IN ('system', 'user', 'ai')),
  created_at TEXT NOT NULL,
  UNIQUE(dimension, value, parent_id)
);

CREATE INDEX IF NOT EXISTS idx_facets_dimension
ON facets(dimension);

CREATE TABLE IF NOT EXISTS node_facets (
  node_id TEXT NOT NULL REFERENCES nodes(id) ON DELETE CASCADE,
  facet_id TEXT NOT NULL REFERENCES facets(id) ON DELETE CASCADE,
  assigned_by TEXT NOT NULL DEFAULT 'user' CHECK (assigned_by IN ('system', 'user', 'ai', 'definition')),
  confidence REAL,
  assigned_at TEXT NOT NULL,
  PRIMARY KEY (node_id, facet_id)
);

CREATE INDEX IF NOT EXISTS idx_node_facets_node
ON node_facets(node_id);

CREATE INDEX IF NOT EXISTS idx_node_facets_facet
ON node_facets(facet_id);

CREATE TRIGGER IF NOT EXISTS trg_node_facets_single_dimension_conflict
BEFORE INSERT ON node_facets
FOR EACH ROW
WHEN (
  SELECT d.cardinality
  FROM facets f
  JOIN dimensions d ON d.name = f.dimension
  WHERE f.id = NEW.facet_id
) = 'single'
AND EXISTS (
  SELECT 1
  FROM node_facets existing_nf
  JOIN facets existing_f ON existing_f.id = existing_nf.facet_id
  JOIN facets new_f ON new_f.id = NEW.facet_id
  WHERE existing_nf.node_id = NEW.node_id
    AND existing_f.dimension = new_f.dimension
    AND existing_nf.facet_id != NEW.facet_id
)
BEGIN
  SELECT RAISE(ABORT, 'facet_dimension_conflict');
END;

CREATE TABLE IF NOT EXISTS edge_types (
  name TEXT PRIMARY KEY,
  description TEXT NOT NULL,
  directed INTEGER NOT NULL DEFAULT 1 CHECK (directed IN (0, 1)),
  acyclic INTEGER NOT NULL DEFAULT 0 CHECK (acyclic IN (0, 1)),
  created_by TEXT NOT NULL DEFAULT 'system' CHECK (created_by IN ('system', 'user', 'ai')),
  created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS edges (
  id TEXT PRIMARY KEY,
  from_node_id TEXT NOT NULL REFERENCES nodes(id) ON DELETE CASCADE,
  to_node_id TEXT NOT NULL REFERENCES nodes(id) ON DELETE CASCADE,
  edge_type TEXT NOT NULL REFERENCES edge_types(name),
  metadata TEXT NOT NULL DEFAULT '{}',
  assigned_by TEXT NOT NULL DEFAULT 'user' CHECK (assigned_by IN ('system', 'user', 'ai')),
  created_at TEXT NOT NULL,
  UNIQUE(from_node_id, to_node_id, edge_type)
);

CREATE INDEX IF NOT EXISTS idx_edges_from
ON edges(from_node_id);

CREATE INDEX IF NOT EXISTS idx_edges_to
ON edges(to_node_id);

CREATE INDEX IF NOT EXISTS idx_edges_type
ON edges(edge_type);

CREATE TABLE IF NOT EXISTS operation_bundles (
  id TEXT PRIMARY KEY,
  actor TEXT NOT NULL CHECK (actor IN ('system', 'user', 'ai')),
  risk_level TEXT NOT NULL CHECK (risk_level IN ('normal', 'amber', 'red')),
  status TEXT NOT NULL CHECK (status IN ('applied', 'reverted')),
  operations TEXT NOT NULL,
  inverse_operations TEXT NOT NULL,
  created_at TEXT NOT NULL,
  applied_at TEXT NOT NULL,
  reverted_at TEXT
);

CREATE TABLE IF NOT EXISTS change_log (
  id INTEGER PRIMARY KEY,
  bundle_id TEXT NOT NULL REFERENCES operation_bundles(id),
  actor TEXT NOT NULL CHECK (actor IN ('system', 'user', 'ai')),
  op TEXT NOT NULL,
  payload TEXT NOT NULL,
  inverse TEXT NOT NULL,
  risk TEXT NOT NULL CHECK (risk IN ('normal', 'amber', 'red')),
  status TEXT NOT NULL DEFAULT 'applied' CHECK (status IN ('applied', 'reverted')),
  created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS definition_migrations (
  id TEXT PRIMARY KEY,
  from_definition_id TEXT NOT NULL,
  from_definition_version INTEGER NOT NULL,
  to_definition_id TEXT NOT NULL,
  to_definition_version INTEGER NOT NULL,
  proposed_by TEXT NOT NULL CHECK (proposed_by IN ('system', 'user', 'ai')),
  migration_plan TEXT NOT NULL,
  affected_node_count INTEGER NOT NULL,
  risk_level TEXT NOT NULL CHECK (risk_level IN ('normal', 'amber', 'red')),
  status TEXT NOT NULL CHECK (status IN ('draft', 'applied', 'rejected', 'reverted')),
  created_at TEXT NOT NULL,
  applied_at TEXT,

  FOREIGN KEY (from_definition_id, from_definition_version)
    REFERENCES definitions(id, version),

  FOREIGN KEY (to_definition_id, to_definition_version)
    REFERENCES definitions(id, version)
);

INSERT OR IGNORE INTO dimensions
(name, description, cardinality, created_by, created_at)
VALUES
('source', 'Where this item came from.', 'single', 'system', datetime('now')),
('format', 'Physical or digital format of the item.', 'single', 'system', datetime('now')),
('vault', 'User-defined top-level access area.', 'single', 'system', datetime('now')),
('topic', 'Subject/topic labels. Multi-value because one item can cover several topics.', 'multi', 'system', datetime('now'));

INSERT OR IGNORE INTO facets
(id, dimension, value, parent_id, description, created_by, created_at)
VALUES
('facet_source_local', 'source', 'local', NULL, 'Stored from local files.', 'system', datetime('now')),
('facet_format_text', 'format', 'text', NULL, 'Plain text file.', 'system', datetime('now')),
('facet_format_pdf', 'format', 'pdf', NULL, 'PDF file.', 'system', datetime('now')),
('facet_format_image', 'format', 'image', NULL, 'Image file.', 'system', datetime('now')),
('facet_format_file', 'format', 'file', NULL, 'Generic file.', 'system', datetime('now'));

INSERT OR IGNORE INTO edge_types
(name, description, directed, acyclic, created_by, created_at)
VALUES
('RELATED', 'Loose relationship between two nodes.', 1, 0, 'system', datetime('now')),
('LOCATED_IN', 'A fragment is located inside a parent node/file.', 1, 1, 'system', datetime('now')),
('CITES', 'One node cites another.', 1, 0, 'system', datetime('now')),
('SUPERSEDES', 'One node/version supersedes another.', 1, 1, 'system', datetime('now')),
('DERIVED_FROM', 'One node is derived from another.', 1, 1, 'system', datetime('now'));

INSERT OR IGNORE INTO definitions
(id, version, name, parent_definition_id, parent_definition_version, category, status, description,
 field_schema, default_metadata, default_facets, allowed_edge_types, extraction_strategy,
 ai_extract_prompt, ai_filing_prompt, renderer_hint, icon, created_by, created_at, updated_at)
VALUES
(
  'plain_text',
  1,
  'plain_text',
  NULL,
  NULL,
  'content',
  'active',
  'A local plain text document with real text extraction.',
  '{"fields":{"original_filename":{"type":"string","required":true,"description":"Original uploaded filename."},"byte_size":{"type":"integer","required":true,"description":"File size in bytes."},"mime":{"type":"string","required":true,"description":"Detected MIME type."},"extracted_text":{"type":"string","required":false,"description":"Extracted text content."}}}',
  '{}',
  '[{"dimension":"source","value":"local"},{"dimension":"format","value":"text"}]',
  '["RELATED","LOCATED_IN","DERIVED_FROM"]',
  'plain_text',
  NULL,
  NULL,
  'plain_text',
  'text',
  'system',
  datetime('now'),
  datetime('now')
),
(
  'generic_pdf',
  1,
  'generic_pdf',
  NULL,
  NULL,
  'content',
  'active',
  'A local PDF file. PDF text extraction is not implemented yet.',
  '{"fields":{"original_filename":{"type":"string","required":true,"description":"Original uploaded filename."},"byte_size":{"type":"integer","required":true,"description":"File size in bytes."},"mime":{"type":"string","required":true,"description":"Detected MIME type."}}}',
  '{}',
  '[{"dimension":"source","value":"local"},{"dimension":"format","value":"pdf"}]',
  '["RELATED","LOCATED_IN","CITES","DERIVED_FROM"]',
  NULL,
  NULL,
  NULL,
  'pdf_viewer',
  'pdf',
  'system',
  datetime('now'),
  datetime('now')
),
(
  'generic_image',
  1,
  'generic_image',
  NULL,
  NULL,
  'content',
  'active',
  'A local image file. OCR/image extraction is not implemented yet.',
  '{"fields":{"original_filename":{"type":"string","required":true,"description":"Original uploaded filename."},"byte_size":{"type":"integer","required":true,"description":"File size in bytes."},"mime":{"type":"string","required":true,"description":"Detected MIME type."}}}',
  '{}',
  '[{"dimension":"source","value":"local"},{"dimension":"format","value":"image"}]',
  '["RELATED","LOCATED_IN","DERIVED_FROM"]',
  NULL,
  NULL,
  NULL,
  'image_preview',
  'image',
  'system',
  datetime('now'),
  datetime('now')
),
(
  'generic_file',
  1,
  'generic_file',
  NULL,
  NULL,
  'content',
  'active',
  'A local file with unsupported or unknown extraction.',
  '{"fields":{"original_filename":{"type":"string","required":true,"description":"Original uploaded filename."},"byte_size":{"type":"integer","required":true,"description":"File size in bytes."},"mime":{"type":"string","required":false,"description":"Detected MIME type, if known."}}}',
  '{}',
  '[{"dimension":"source","value":"local"},{"dimension":"format","value":"file"}]',
  '["RELATED","LOCATED_IN","DERIVED_FROM"]',
  NULL,
  NULL,
  NULL,
  'generic_file',
  'file',
  'system',
  datetime('now'),
  datetime('now')
);
