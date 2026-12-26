# TODO — GeneCraft experiment workspace

> Campaign assignment only. Implementation has not started. Keep this checklist current on the PR branch. Before READY_FOR_FINAL_REVIEW, move durable user guidance and data contracts into their owning docs and remove this temporary root TODO.md from the diff.

## 1. Product goal

A researcher should be able to close the application on Friday, reopen a project on Monday and answer three questions without reconstructing the experiment from filenames. Which design did I intend to test? Which observations support the result? What changed since I reviewed it?

Use one end-to-end scenario to guide implementation. Import a small set of design documents and trace files, attach a sample sheet, review several samples together, inspect a discrepancy, save a decision, edit one source, then reopen the project. The previous decision must still be readable and the affected result must be visibly out of date.

## 2. Scope and ownership

- [x] Read CONTRIBUTING.md, the README and the provenance and interoperability notes. Inspect the current code before deciding which types need to change. Reuse existing readers, renderers and analysis functions.
- [ ] Start with the project panel in `src/ui/app.rs`, document and history state in `src/model.rs`, and action dispatch in `src/ui/actions.rs`. Keep project persistence separate from file codecs. Opening a standalone file must continue to work without creating a workspace.
- [ ] Implement the stages in order, in small reviewable commits. Each stage needs a working user path, failure handling and tests. Record evidence against the checklist. Avoid placeholder controls.
- [ ] Keep the campaign local and offline-capable. Cloud sync, a plugin ABI, remote execution, new scientific algorithms and release version changes are outside scope. Use original UI work and synthetic, redistributable fixtures.

## 3. Persistent workspace and document identity

- [ ] Support creating, opening, closing and reopening a local project. Show recent projects and user folders separately from the bundled examples. Keep the current file-open path and keyboard shortcuts.
- [ ] Give documents stable IDs independent of paths, display names and tab positions. Distinguish the original import, the project copy and the active revision. Make the storage choice clear at import. Never silently overwrite an import or remove a source file when removing a project entry.
- [x] Persist folder membership, source references, revisions and selection independently of open tabs. Define how moved projects, missing files, duplicate names and external changes are handled. Relinking must preserve identity and detect changed contents. — `src/workspace.rs`: `doc`, `folder`, `selected` records; `refresh`, `relink`, `display_label`; tests `same_basename_documents_stay_distinct_after_a_folder_move_and_restart`, `external_change_bumps_the_revision_and_missing_files_are_reported`, `relink_preserves_identity_and_detects_changed_content` (UI path still open).
- [ ] Version the project format. Test interrupted writes, failed saves, read-only storage and unsupported newer schemas. Preserve the last usable state and unsaved edits. Do not treat a failed read as an empty project. — format version 1, atomic save + `.bak`, `UnsupportedVersion`/`Corrupt`/`NotFound` errors and the tests `newer_schemas_are_refused_and_damaged_files_fall_back_to_the_backup`, `interrupted_and_failed_saves_keep_the_last_usable_state`, `read_only_storage_reports_an_error_and_keeps_the_project` are in `src/workspace.rs`; preserving unsaved edits is still open.

**Exit test** — Two files with the same basename remain distinct after a folder move and restart. Removing one project entry leaves both originals byte-identical.

## 4. Document table, metadata and batch actions

- [ ] Build a folder navigator, a sortable document table and a linked inspector. A single selection previews the document without opening another tab. A multiple selection shows shared fields, mixed values and applicable actions. Keep the focused row distinct from the selected set.
- [ ] Include name, type, length, parent, revision, review state and last update. Add project-defined text, numeric, date and categorical fields. Preserve units and distinguish missing values from zero.
- [ ] Import CSV or XLSX metadata through a preview with explicit key matching. Show duplicate keys, unmatched rows, conversion errors and pending overwrites. Apply only confirmed changes as one recoverable operation.
- [ ] Support keyboard range selection, explicit selection across filters, batch metadata edits and export. Display the affected count before applying. Report skipped or failed items individually and allow retry without duplicating successes.
- [ ] Save searches as dynamic collections. Combine metadata, document type, folder, annotation and review state. Membership should update after edits without copying or moving the underlying documents.

**Exit test** — Filter a mixed set, select three visible rows, change a field, undo and reopen. Hidden rows remain unchanged. A saved collection reflects the restored values.

## 5. Durable results and provenance

- [ ] Make alignments, assemblies and reports reopenable project documents. Preserve existing sequence and trace views. A result should survive closing its dialog, closing source tabs and restarting the application.
- [ ] Record ordered input IDs and revisions, operation name and version, resolved parameters, outputs and run status. Provide navigation from result to source and from source to dependent results.
- [ ] Track computational freshness separately from the human review decision. Invalidate affected descendants when relevant inputs change. A label or color change must not invalidate a sequence-only calculation. A missing source must never appear current.
- [ ] Preserve the prior result and its review when rerunning. Create a new result revision, compare it with the previous one and require fresh review where appropriate. Ignore late results for superseded inputs when presenting the current state.

**Exit test** — Change one source shared by two analyses. Both affected results become stale, an unrelated result stays current, and all original outputs remain inspectable after restart.

## 6. Batch review and linked evidence

- [ ] Allow users to associate existing reference documents and trace records with sample IDs. Preview proposed groupings and require resolution of missing or ambiguous matches. Keep every original trace accessible.
- [ ] Provide a review table with sample, reference revision, coverage, discrepancy count, evidence status and reviewer decision. Define the coverage denominator and display unavailable measurements explicitly. Missing evidence must never produce a passing result.
- [ ] Selecting a discrepancy synchronizes the reference, alignment, annotation and chromatogram views. Preserve orientation and coordinate mapping across gaps, reverse reads and the circular origin. Show when a displayed position has no corresponding observation.
- [ ] Support next/previous unresolved item, a review note, a recorded decision and an exportable report linked to the evidence revisions. Keep partial coverage, conflicting observations and stale results distinguishable.

**Exit test** — Synthetic fixtures cover a complete match, a mismatch, partial coverage, an ambiguous association and an unreadable trace. Demonstrate navigation from a table row to the exact supporting observation and back without losing selection.

## 7. Reusable local workflows

- [ ] Wrap existing operations behind typed inputs, parameters and outputs. Use one execution path for interactive and batch calls. Start with one reusable preset for the review scenario above.
- [ ] Expose selected parameters, preview inputs and incompatible documents, and keep long work off the UI thread. Provide progress, cancellation and item-level errors. Never publish partial output as complete.
- [ ] Save a versioned preset independently of run history. Preserve resolved parameters for each run. A later preset edit must leave previous reports unchanged.

**Exit test** — Run a preset on several documents, cancel midway, reopen and retry unfinished items. Previously completed outputs remain intact and every result links to the correct input revision.

## 8. Verification and handoff

- [ ] Add unit tests for identity, coordinate mapping, metadata validation and dependency invalidation. Add headless action tests for the complete scenario and persistence round trips using temporary directories.
- [ ] Exercise existing standalone open, save, undo, close, import protection and export flows. Run `cargo test --locked` and record the tested commit, commands, results and any untested platform behavior.
- [ ] Check keyboard navigation, narrow windows, light and dark appearance, and English, Simplified Chinese and Japanese strings. Attach UI evidence to the PR for the table, linked review and stale-result transition. Keep screenshots and build outputs out of Git.
- [ ] Update the README and project-format documentation. Summarize migration, recovery, limitations and verification in the PR. Remove temporary campaign files before final review. Stop at READY_FOR_FINAL_REVIEW without merging, tagging or publishing.
