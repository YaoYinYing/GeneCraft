# Experiment workspace and project format

The experiment workspace keeps a local research project together in one folder: the documents you
intend to test, the observations that support a result, the decisions you made and what changed
since you reviewed it. It is part of the desktop application — open it with **File ▸ Experiment
Workspace…** or the **Workspace** link above the project list. Opening single files (File ▸ Open
File, samples, drag and drop) still works without any project; nothing is created until you ask
for a project.

The workspace screen replaces the document view while it is visible (the document tabs stay
open underneath; closing the workspace or double-clicking a document row returns to them).

## Project folder

A project is an ordinary folder holding `project.gcproj` (plain text, UTF-8, tab-separated records)
and, for documents imported as copies, a `copies/<id>/<file name>` tree. A project that references
reagents from the reagent library also holds `reagents.snap` (JSON): a snapshot of each referenced
product, its provider, source and catalog revision plus user notes and overrides, readable even
when the provider is disabled, removed or upgraded — see
[Reagent library: project snapshots](reagent-library.md#project-snapshots-reagentssnap).

| Record | Fields | Meaning |
| --- | --- | --- |
| header | `genecraft-project`, version | Format version (`1`). A file written by a newer version is refused, never loaded as empty. |
| `name` | name | Project name. |
| `created` | Unix seconds | Creation time. |
| `selected` | comma-separated document ids | Persisted selection (independent of open tabs). |
| `next-id` | number | Forward-only id counter shared by documents, folders, collections, results, presets and batches. |
| `folder` | id, name, parent id or empty | A project folder. Folders form a tree (no cycles, parents must exist). |
| `doc` | id, name, kind, folder, storage, path, copy file, revision, fingerprint, imported from, length, updated, review, note | One document entry. `kind` is `dna`, `protein`, `trace` or `other`; `storage` is `linked` (uses `path`) or `copy` (uses `copy file`). |
| `meta` | document id, field, value | One metadata value. A missing record is a missing value — different from `0`. |
| `field` | key, kind, unit, options… | A project-defined field: `text`, `number` (with optional unit), `date` (`YYYY-MM-DD`, calendar-checked) or `category` (allowed options). |
| `collection` | id, name, text, kinds, folder, review, `key=value`… | A saved dynamic collection (see below). |
| `result` | id, name, operation, operation version, status, created, supersedes, preset, review, summary, output, note, `in|doc|revision|content key`…, `p|key|value`… | A durable workflow result with provenance (see below). |
| `preset` | id, name, version, operation, `key=value`… | A reusable, versioned workflow preset. |
| `batch` | id, name, preset reference, state, operation, parameters, then item triples (document id, state, detail) | A batch run of a preset over several documents. |
| `sample` | sample id, reference document, trace document, decision, note | A sample linked to a reference and a trace record, with the reviewer decision. |

Tabs, newlines and backslashes inside values are escaped (`\t`, `\n`, `\r`, `\\`). Known records
must have their exact field counts and references must resolve (a document's folder, a folder's
parent, a collection's folder and fields, a result's `supersedes`, a batch's preset, a batch's
documents that are still pending or cancelled, a sample's documents); a malformed known record or
a broken reference is treated as damage, never silently skipped. Finished and failed batch items
are history: they may name a document that was removed from the project later. Record kinds that
a later version adds are skipped on load, so an older build can still read a newer file, but it
will not write those records back.

### Identity, storage and revisions

- Every document gets a stable id (`doc-N`) and a revision that starts at 1 and grows when its
  content changes. Ids are never reused: the counter only moves forward and is saved with the
  project; ids whose `copies/<id>` folder still exists on disk are skipped, also after recovering
  from a backup.
- At import choose **Link** (the entry references the file where it is) or **Copy** (the bytes are
  stored in `copies/<id>/<file name>` inside the project). A copy is created exclusively and an
  existing file is never overwritten; a source file is only ever read. Two files with the same
  name stay distinct entries (`sample.dna`, `sample.dna (2)` in the table).
- Removing an entry deletes only the project record. The linked file and the project copy stay on
  disk. Sample links to the document are cleared; in batches, items that were still pending or
  cancelled are recorded as failed ("the document was removed from the project") so nothing
  runnable is left without its input and the batch can close, while finished items keep their
  history and results. The saved project stays loadable.
- Moving the whole project folder is fine: copies move with it and linked entries still point at
  their original paths.
- **Refresh** checks every document against its file: a changed file bumps the revision and is
  marked "changed on disk"; a missing file is marked "file missing" and the entry stays.
  Re-pointing a document (relink) keeps its id; same content keeps the revision, different
  content bumps it.
- Importing metadata, changing metadata or a review decision is one saved step and can be undone
  (**Undo last edit**; the undo stack is kept for the session).

### Saving, recovery and errors

`save` writes `project.gcproj.new`, flushes it, copies the current valid `project.gcproj` to
`project.gcproj.bak` (only when the primary parses as a valid project of this format), then
renames the new file over the primary. Every mutation (import, relink, folder move, removal,
selection, metadata batch, review decision, collection, result, preset, batch item, sample link)
is applied in memory and saved as one step; when the save fails the in-memory project is rolled
back to what is on disk, so a failed removal can never be committed by a later save.

On open:

- a missing file is "not found" (never an empty project);
- a newer format version is refused (`UnsupportedVersion`);
- a damaged or truncated primary falls back to `project.gcproj.bak` and the workspace reports that
  the project was recovered;
- an interrupted save leaves a `.new` file that is ignored on open and removed by the next save;
- a directory where the temp or backup file should go makes the save fail with the error shown in
  the status line; the previous primary and backup stay as they were.

Creating a project never resets an existing one: if the folder already holds a primary or a
backup project file, creation is refused and you can open the existing project instead.

## Document table, metadata and collections

The Documents view has a folder navigator (folders, unfiled, all), filter controls (text over
name, note and metadata values; document type; review state; a metadata field containing a
value), a sortable table (name, type, length, folder, revision, review, updated — click a header
to sort, click again to reverse) and a linked inspector.

- Single click selects and focuses a row; Ctrl-click toggles; Shift-click extends the range from
  the anchor; Up/Down move the focus, Shift+Up/Down extend the selection. The selection is saved
  with the project.
- A single selection shows the document's details (id, kind, folder, revision, length, storage,
  origin, last update, stale flags), its review decision and note, and its metadata. Values are
  validated by field kind; a blank value clears the value (missing), `0` is stored as the number
  zero. Units stay next to the number (`12.5 ng/µL`).
- A multiple selection shows shared fields (value, `mixed`, or missing in all) and the batch
  actions. **Batch edit** applies one value to all selected documents with the affected count on
  the button; invalid values are reported per item and skipped, and the whole edit is one undo
  step.

**Import metadata…** reads a CSV or XLSX sheet (first worksheet), lets you pick the key column and
map each column to a project field (headers equal to a field name are mapped automatically), and
previews every row before anything changes: ready rows with their changes, pending overwrites
(field and old value), duplicate keys (the key or a second row resolving to the same document),
unmatched keys, ambiguous names (import by document id instead) and conversion errors (column,
value and reason). **Apply ready rows** applies every ready row as one recoverable operation.
Blank cells leave existing values alone. **Export CSV** writes the selected rows (or all visible
rows) with one column per field, units in the header, missing values as empty cells and zero as
`0`.

**Save filter** stores the current filter as a named dynamic collection. A collection combines a
text search, document types, a folder scope (any, unfiled or one folder), a review state and
metadata filters; its members are evaluated against the current documents every time it is used,
so edits, moves and undo change membership without copying or moving anything. Removing a field
drops it from collections; removing a collection leaves every document untouched.

## Durable results and provenance

The Results view runs typed operations — **Pairwise alignment** (two sequence documents; matrix,
mode, gap open, gap extend) and **Document report** (one sequence document; minimum ORF length,
reverse strand). An operation has an id, a version, validated parameters with defaults and a
number of inputs; interactive runs, reruns and preset batches all execute the same operation code.

- A run records the ordered inputs with the revision and a content key of what was read, the
  operation and its version, the resolved parameters, the text output, a summary and the status.
  Results are saved in the project and reopen with it; the output is always inspectable, also
  after the source tabs are closed or the project is restarted.
- **Freshness** is tracked separately from the review decision. A result is current when every
  input exists and still has the content key it was computed from. For sequence documents the
  content key is the parsed sequence, so a label or colour edit inside the file bumps the
  document revision but does not invalidate a sequence-only calculation. A sequence change makes
  every result that uses that document stale while unrelated results stay current; a missing
  source is never current.
- **Rerun** (also offered as *Rerun on current inputs* on stale results) computes a new result
  revision with a new id that supersedes the old one. The previous result keeps its output and
  review; the lineage head is what the list presents. **Compare with previous** shows the old
  output; the detail line reports whether the output changed. A new revision starts unreviewed,
  unless the output is identical to a reviewed previous revision (then that decision carries
  over).
- The review decision (Unreviewed, Approved, Needs changes) and note are saved per result and can
  be changed at any time without touching freshness. Selecting a result lists the other results
  that share its inputs and links each input to its source document.

## Batch review and linked evidence

The Review view associates samples with a reference document and a trace record (kind `trace`).

- **Preview groupings** reads a sample sheet CSV (`sample`, `reference`, `trace`; a missing trace
  column is allowed). Names may be document ids, file names, file stems or display labels.
  Existing samples are flagged and not overwritten; ambiguous names list the candidates so one
  can be picked; missing matches stay unresolved. **Link N ready samples** applies the resolved
  rows in one saved step. Samples can also be linked by hand.
- The review table shows per sample: reference label and revision, coverage, discrepancy count,
  evidence status and the reviewer decision. **Coverage** is the number of reference positions
  covered by an observed read base divided by the full reference length (`covered / reference
  length`); only a local alignment of the read against the reference counts. When no complete
  evidence exists (no reference linked, no trace linked, trace or reference unreadable, read too
  short or not aligning) coverage and discrepancy count are shown as `—` — an unavailable
  measurement, never a passing result.
- Selecting a sample opens the evidence detail. Discrepancies (columns where both the reference
  and the observed read base exist and do not match; IUPAC ambiguity codes are honoured) can be
  stepped through with Previous/Next. The alignment strip shows the reference row, the read row
  and a `^` under the selected discrepancy with 1-based positions on both sides; a reverse-strand
  read is aligned as its reverse complement and reported positions are mapped back to the read's
  own 5′→3′ orientation. **Locate** takes a 1-based reference position: it reports the read base
  observing it (and selects the discrepancy there), or states that the position has no
  corresponding observation in this read (outside the aligned region or deleted in the read).
  The chromatogram strip draws the four dye channels of the trace around the called base of the
  current observation, with a marker on the selected base.
- **Save decision** stores the reviewer decision and note per sample. **Export report** writes a
  plain-text report with the project, every sample's reference revision, trace, evidence status,
  coverage and its denominator, discrepancies with positions on both sides and the decision.

## Reusable presets and batch runs

The Presets view saves an operation with resolved parameters under a name and a version. Editing
a preset bumps its version; runs and batches keep the resolved parameters they were executed
with, so editing a preset never changes an earlier result or report. A preset that a batch was
started from cannot be deleted while that batch exists (the batch references its preset, and the
project file must stay loadable); edit the preset to store a new version instead. Unused presets
are deleted outright.

A batch runs a single-document preset over several documents on a background thread. At start the
batch captures the preset's operation and resolved parameters and creates one pending item per
document. Each item reads its input once, runs the operation and its outcome is saved
immediately as it arrives: a completed item stores a result linked to the input revision, a
failing item records its error text. An unfinished item whose input cannot be read — a removed
document, a missing or unreadable file — is recorded as failed right away, so every requested
item gets a durable, visible outcome. **Cancel** stops the worker and marks the pending items
cancelled while completed results stay; the batch remains open and **Retry unfinished** makes
the cancelled items pending again and runs only those — completed items are never rerun. If an
input's content changed while its item was running, the late result is discarded and the item is
marked failed, so a superseded input never publishes a current result. Batches, their captured
parameters and item states are saved with the project, so an interrupted batch is still
retryable after restarting the application. A running batch belongs to its project: switching,
closing or creating a project stops and detaches the worker, and its remaining messages are
never applied to the next project.

## Limitations and notes

- The project format is version 1; newer-version files are refused. Older builds skip records
  they do not know and do not write them back.
- Portability: linked documents store absolute paths. Moving a project keeps copies working;
  linked files have to be at the same path or relinked.
- Local alignment only: circular wrap-around at the origin is not modelled in evidence alignments,
  and a read is aligned in one orientation (the better-scoring of forward and reverse complement).
- The undo stack covers metadata, review decisions and metadata imports for the current session;
  it is not saved in the project file.
- Removing a document entry clears it from samples and the selection; batches keep their item
  list (pending or cancelled items become failed, finished items stay; a result whose source was
  removed reports its freshness as source missing).
- A preset used by any batch cannot be deleted; edit it (new version) instead.
- Everything is local and offline; there is no cloud sync, plugin API or remote execution.
