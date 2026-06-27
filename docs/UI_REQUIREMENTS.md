# UI Requirements — Knowledge Engine

This file captures UI requirements that must not be forgotten while the backend is being built.

This is not an implementation plan for the current phase.

The current backend focus remains:

- blob store
- definitions
- nodes
- facets
- ingest
- honest extraction
- operation bundles later

UI work comes later.

---

## 1. Main UI surfaces

The future app should have at least these main surfaces:

### Navigator

Fast keyboard-first retrieval.

Purpose:

- find known items quickly
- browse by computed routes
- move through facets without fixed folders

Examples:

- vault -> uni -> papers
- format -> pdf
- project -> dissertation
- topic -> text-to-SQL

### Links View

Automatic relationship view around one node.

Purpose:

- show what touches the selected node
- show RELATED, CITES, LOCATED_IN, DERIVED_FROM, SUPERSEDES etc.
- lightweight, not manually curated

### Hubs

Saved spatial workspaces.

Purpose:

- project/topic canvases
- user places nodes manually
- positions persist
- useful for research maps, arguments, clusters, drafts

### Detail Panel

Shows one selected node.

Should display:

- title
- definition
- metadata
- facets
- edges
- extraction status
- version/save history if applicable
- content preview if supported

---

## 2. Version history panel

The app needs a version history panel for documents/nodes that support saves.

It should list all save records:

- auto-save
- explicit save
- smart-save
- archived save
- deleted/restorable save during grace period

Each row should show:

- timestamp
- save type
- file size
- content hash
- title/label
- metadata summary
- extraction status
- storage tier
- keep forever status

Actions:

- open version
- compare version
- restore version
- rename/label version
- mark Keep Forever
- delete version
- recover archived version

Important rule:

The blob store stores bytes.

The graph/version layer tracks which version points to which blob hash.

---

## 3. Save types

### Auto-save

Created automatically every 5-10 minutes while a supported document is being edited.

Default retention:

- short lifespan
- deleted after a configurable period, e.g. 7-30 days
- similar to Word autorecover

Purpose:

- crash recovery
- temporary safety net
- not treated as meaningful history forever

### Explicit save

Created by direct user action.

Default retention:

- kept forever unless user hard-deletes

Purpose:

- user checkpoint
- meaningful version
- never cleaned up automatically

### Smart-save

AI-vetted auto-save promoted to meaningful checkpoint.

Default retention:

- kept forever, same as explicit save

Purpose:

- reduce noisy version history
- preserve meaningful structural/semantic changes

Important:

Smart-save suggestions are not silently accepted.
User must confirm.

---

## 4. Smart-save review UI

Smart-save is a future feature.

The UI should support an AI review flow like:

1. System collects auto-saves over time.
2. AI compares diff blocks.
3. AI suggests meaningful save points.
4. User reviews suggestions.
5. User accepts or rejects each suggested milestone.
6. Accepted saves become smart-saves.
7. Rejected auto-saves keep normal auto-save retention.

The review UI should show:

- suggested save timestamp
- summary of what changed
- confidence/reason
- diff preview
- affected sections
- accept button
- reject button
- accept all button
- keep as auto-save button

No smart-save should become permanent without user confirmation.

---

## 5. Keep Forever

The UI needs a Keep Forever toggle.

Possible levels:

- document-level Keep Forever
- version-level Keep Forever

Effect:

- prevents archival
- prevents garbage collection
- keeps the selected item/version in hot storage

UI locations:

- version history panel
- document settings
- storage preferences

Important:

Keep Forever should be visible and understandable.
It should not be hidden behind technical language.

---

## 6. Archival and recovery UI

Some versions may move to archive after a retention period.

Archived versions:

- are not shown by default in normal browsing
- remain recoverable
- may be slower to restore later
- may live in cheaper storage in future cloud mode

UI needs:

- "Show archived versions" toggle
- archived badge
- restore button
- restore progress/status
- explanation of where archived versions went

Do not make archive feel like delete.

Archive means:

- hidden/cold
- recoverable

Delete means:

- removal process started

Hard delete means:

- permanent removal after confirmation/grace rules

---

## 7. Deletion and restore flows

Deletion should have stages.

### Soft delete

User removes a node/version from active graph.

Blob bytes are not immediately deleted.

UI should show:

- item moved to deleted/recoverable area
- restore option
- grace period countdown if relevant

### Grace period

Blob/version remains recoverable.

UI should show:

- days remaining
- restore button
- hard delete button if allowed

### Archive tier

Blob/version may be moved out of hot storage.

UI should show:

- archived state
- restore request
- warning that recovery may take longer in future cloud mode

### Hard delete

Permanent removal.

Requires strong confirmation.

For red/destructive actions, UI should show:

- affected node count
- affected version count
- affected blob count
- whether undo is possible
- confirmation phrase if needed

---

## 8. Storage preferences UI

There should eventually be a settings panel for storage behaviour.

Possible settings:

- auto-save interval
- auto-save retention period
- smart-save enabled/disabled
- smart-save review frequency
- archive after X days
- Keep Forever defaults
- show archived versions by default
- local storage usage
- orphaned blob review
- manual cleanup

Important:

No automatic hard delete without explicit user policy and confirmation.

---

## 9. Blob/version UI mental model

The UI should not expose too much low-level blob detail by default.

User-facing language:

- version
- save
- checkpoint
- recovery copy
- archived version

Advanced/debug language:

- content hash
- blob path
- orphaned blob
- storage tier

The user should understand:

- same bytes are stored once
- restoring a version repoints the graph to an old blob
- deleting a version does not instantly delete bytes
- cleanup happens later and manually/under policy

---

## 10. Backend reminders for future versioning

Not for current phase, but likely needed later:

Possible tables:

- save_versions
- document_versions
- version_events
- storage_policies
- blob_retention
- cleanup_jobs

Possible fields:

- node_id
- content_hash
- save_type
- label
- created_at
- created_by
- keep_forever
- archived_at
- deleted_at
- hard_delete_after
- restored_from_version_id
- smart_save_reason
- smart_save_status

Save types:

- auto
- explicit
- smart

Storage state:

- hot
- archived
- deleted_pending_gc
- hard_deleted

Important:

A blob should only be considered orphaned if no node/version/save record references it.

Do not treat "node deleted" as automatically meaning "blob orphaned" if version history still references it.

---

## 11. UI risk warnings

The UI should visually separate risk levels.

### Normal

Safe/additive.

Examples:

- create node
- add non-conflicting facet
- create explicit save

### Amber

May disrupt organisation/navigation.

Examples:

- replace facet in a single-cardinality dimension
- migrate a node to a new definition
- accept AI smart-save suggestions
- change storage preferences
- rebind keyboard route

### Red

May delete data, break references, or affect many items.

Examples:

- hard delete version
- cleanup orphaned blobs
- bulk migration
- delete definition in use
- delete node with many edges
- delete archived versions

Red actions require strong confirmation.

---

## 12. Do not build yet

Do not build these yet:

- version history panel
- smart-save AI
- archive system
- Keep Forever toggle
- cleanup UI
- restore UI

This document is a reminder so those needs are not forgotten.

Current implementation should continue with the backend foundation first.
