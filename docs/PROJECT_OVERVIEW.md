# Knowledge Engine — Project Overview

## One-line description

Knowledge Engine is a local-first system for storing, organising, linking, and retrieving files, fragments, ideas, references, and future API-synced objects through many computed routes instead of fixed folders.

## What it is

This is not a normal file manager.

A normal file manager says: this file lives in this folder.

Knowledge Engine says:

- this thing is a node
- it may have file bytes
- it has a definition
- it has facets
- it may have edges
- it can be reached through many routes

A document can be reached by vault, project, format, topic, person, date, or any other controlled facet without duplicating the file.

Routes are computed from metadata and facets. They are not stored as permanent folder paths.

## Core idea

Everything is a node.

Examples:

- local file
- PDF
- image
- fragment of a PDF
- quote
- idea
- question
- external URL
- arXiv reference
- email later
- calendar event later
- API-synced object later

Nodes may point to file bytes through a content hash, or they may exist without local bytes.

## Core components

Blob:
Actual file bytes stored by SHA-256 hash.

Node:
One thing in the knowledge system.

Definition:
The governed, versioned meaning/type of a node.

Facet:
Controlled navigation metadata.

Edge:
Directed relationship between nodes.

Operation Bundle:
Validated user/AI structural change.

Change Log:
Undo/history for mutations.

## First milestone

The first milestone is Hello Knowledge Engine.

It proves:

1. Rust server runs.
2. SQLite schema exists.
3. Blob store works.
4. Definitions are seeded.
5. A hello.txt file can be uploaded.
6. The file bytes are hashed and stored once.
7. A node is created.
8. The node is assigned plain_text@v1.
9. Real metadata is stored.
10. Default facets are applied.
11. Plain text extraction works.
12. Unsupported extraction is honest.
13. The node can be retrieved.
14. The original file bytes can be retrieved.

## Not built yet

Not in the first milestone:

- AI filing
- AI setup wizard
- Gmail sync
- PDF extraction
- OCR
- vector search
- desktop UI
- keyboard navigator
- graph hubs
- cloud sync

## Long-term direction

The system can later support:

- keyboard-first navigation
- many routes to the same item
- links view around a node
- saved hubs/canvases
- AI-assisted filing
- AI-assisted definition creation
- API-synced objects such as Gmail or Calendar
- semantic/vector search
- local-first desktop app
- cloud blob storage later

The engine should remain separate from the UI.

The engine should be usable by:

- desktop app
- CLI
- local API
- MCP server
- AI agents
- future mobile or web app

## Design principle

Do less, but make every piece real.

Unsupported features must say they are unsupported.

No fake AI.
No fake extractors.
No fake sync.
No fake routes.
