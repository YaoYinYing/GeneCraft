GeneCraft 1.13.0 — what's new

- **More sample formats.** **Actions → Biosamples…** now opens EMBL (`.embl`, `.imgt`), SnapGene (`.dna`), ABI sequencing traces (`.ab1`, `.fsa`), UniProt (`.txt`), PIR (`.pir`) and FASTQ (`.fastq`) samples alongside FASTA and GenBank: DNA and protein records are read with their features, qualifiers and translations, protein FASTA and protein GenBank records load as protein documents, and ABI traces open in the Trace view with their chromatogram, called bases and Phred quality. Files of the newer formats that cannot be read as a sample (a text file named `.ab1`, a trace without base calls, a gapped PIR alignment) are skipped instead of being offered.
- **Biosamples collection as a submodule.** The DNALinux/biosamples reference collection is pinned as the git submodule `third_party/biosamples` (backup fork `YaoYinYing/biosamples`) instead of being vendored; the Biosamples dialog browses it by format with a preview, and can fetch a shallow copy from GitHub when the submodule is not checked out. GeneCraft ships no bundled sample files: it starts on the welcome screen with the Documents list, and the demo-data generator is gone.
- **SnapGene sync.** **Actions → SnapGene Sync…** migrates a SnapGene data folder: it finds the usual folders (or takes any folder), lists every `.dna` file as new, changed, up to date or unreadable, copies new and changed files into a GeneCraft library folder, records each file in a SQLite manifest for incremental syncs and adds the primers carried by imported documents to the primer database. Nothing in the SnapGene folder is changed or deleted.
- **Settings in SQLite, grouped like a system preferences window.** User settings are stored in a small SQLite database (`settings.db`, table `settings`) instead of a configuration file, and Preferences sorts them into Appearance, Language, Panels, Map view, Sequence view and Tour tags. The primer dialog scrolls its form and keeps Save and Cancel pinned below it.
- **Colour-blind mode.** Preferences → Appearance offers a color-blind friendly palette that remaps the feature, enzyme, primer and tool colours; the choice is saved with the settings.
- **Auto Primer Design.** Mutagenesis mismatched bases are highlighted in red in the result-card primer sequences (with a legend), the key parameters and annealing / extension / cycle conditions are emphasised in the report, and the cloning process is drawn as a standalone SVG figure (**Export SVG…**) and inside the PDF and Word protocol exports; designed output, protocol text and printed documents follow the interface language.
- **Trace view alignment.** Called bases, confidence bars, the ruler, selection and the hover read-out are placed over the trace's own peaks, so traces whose peaks are not evenly spaced (ABI 3730 runs in particular) line up with the chromatogram.
- **Translations and documentation.** New dialogs, formats and messages are translated into English, Japanese and Chinese; README, `FEATURE.md`, the user manual and the development and interoperability docs cover the new formats, the submodule provenance and the settings database.

GeneCraft 1.12.0 — what's new

- **Experiment workspace.** **File ▸ Experiment Workspace…** (or the **Workspace** button in the sidebar) opens a local project folder that keeps a whole experiment together: documents with stable ids (linked or copied into the project), folders, project-defined metadata, dynamic saved collections, durable results with provenance and freshness, sample review with linked evidence, and versioned presets that run as background batches. Standalone file opening is unchanged; see `docs/project-workspace.md` for the user guide and the project-format contract.
- **Project files** (`project.gcproj`, format 1) save atomically with a rolling valid backup: a damaged primary falls back to the backup with a visible notice, an interrupted save leaves the previous file usable, a failed save rolls the live state back, and malformed records or broken references are reported instead of silently skipped. Removing a document or a preset never makes the saved project unloadable.
- **Documents table.** Sortable columns, text / kind / review / metadata filters, anchored Shift-range and keyboard selection saved with the project, text / number+unit / date / category metadata fields where missing is different from zero, batch edits as single undoable steps, keyed CSV/XLSX metadata import with a preview (overwrites, duplicates, unmatched, ambiguous, conversion errors) and per-item results, and CSV export.
- **Results and provenance.** Operations (document report, pairwise alignment) produce durable results that record the operation version, resolved parameters, each input's document id, revision and content key, the preset used and the output. Freshness is reported per input (content unchanged, changed since the run, source missing); reruns supersede the previous revision and carry its review over only when the output is unchanged.
- **Batch review with linked evidence.** Samples link a reference document and a sequencing trace; the read is aligned locally against the reference in its best orientation, discrepancies are listed with reference and read coordinates, and the alignment strip with the chromatogram is shown around the selected discrepancy. Sample sheets (CSV) load with unique-name matching and candidate resolution, reviewer decisions are saved, a plain-text report can be exported, and missing or unreadable evidence never counts as a pass.
- **Presets and batches.** Versioned presets capture resolved parameters; a batch runs a preset over several documents on a background thread with per-item states saved as they arrive (done with its result, failed with the reason, pending, cancelled). Cancel stops the worker and leaves the batch retryable; a late result for an input that changed is discarded; unreadable inputs are recorded as failed at once; switching or closing a project stops and detaches the running worker. A preset used by a batch cannot be deleted (edit it for a new version).
- **New startup options** `--project <DIR>` and `--ws-view <documents|results|review|presets>` open a project in the workspace directly.

GeneCraft 1.11.0 — what's new

- Golden Gate results now carry read-only diagnostics beside the design — overhang uniqueness, palindromes and reverse-complement pairs, usable sites per part, and whether the assembled product is re-cut by the same enzyme — so a green result no longer hides checks that were never made (`golden_gate_diagnostics_report_overhangs_sites_and_recut`, `golden_gate_flow_creates_product`).
- CDS features flag an internal stop codon and a join() whose coding length after codon_start is not a multiple of three, in the feature table, description panel and sequence-view tooltip (`internal_stop_codon_check_is_table_driven`, `join_frame_check_is_table_driven`, `cds_checks_flag_an_internal_stop_and_the_join_frame`).
- transl_table is labelled as recorded but not applied and whole-sequence codon usage as frame 1 including non-coding bases (`transl_table_is_recorded_but_not_applied`, `codon_dialog_says_when_it_counts_the_whole_sequence_in_frame_1`); c. labels now honour codon_start (`c_labels_are_numbered_from_c1_of_the_codon_start_reading_frame`).
- The Enzymes and Primers tabs now use the same card layout as the Features tab: direction or role badge, summary line, on/off switch and a miniature sequence track; cut positions and binding sites stay clickable (`enzyme_cards_reuse_the_feature_card_layout`, `primer_cards_reuse_the_feature_card_layout`).
- Primer analysis: hairpins, self-dimers and hetero-dimers are scored with nearest-neighbour ΔG (a 3' end paired over 5 nt or more is extendable), and each primer's 3'-terminal probe is scanned on both strands of the template for exact sites, 3'-anchored near matches (potential off-targets, up to 3 mismatches) and matches whose mismatch falls in the 3'-terminal 5 bases — the last is where a mutagenesis primer with a mutated 3'-terminal base maps on the template. The primer dialog shows a Hairpin & dimers card and a Specificity block, and the Primers tab details show a one-line analysis (`primer_analysis::tests`, `primer_dialog_shows_hairpin_dimer_and_specificity_checks`, `primer_dialog_maps_a_3_prime_terminal_mismatch_to_the_template`).
- The PCR dialog reports the recommended annealing temperature (lower primer Tm − 3 °C, held inside 50–72 °C) and warns when it meets the 50 °C floor or the 72 °C ceiling; it also lists primer dimer, hairpin, self-dimer and specificity rows and warns about extendable dimers, stable hairpins, several exact sites or near matches (`pcr_diagnostics_show_anneal_temp_interactions_and_specificity`, `pcr_diagnostics_warn_about_low_annealing_temperature_and_extendable_dimers`).
- Tm values are shown with one decimal everywhere.
- Mutagenesis primers align to the template with mismatches: a mutagenesis primer (imported from the mutagenesis tab of Auto Primer Design, or flagged with the new "Mutagenesis primer" checkbox) binds over its whole homologous stretch with up to 3 mismatches, and the mismatched bases show in red in the primer dialog, in the Primers tab and on the map; without the flag a primer keeps its plain 5' tail. The flag and mismatch offsets are stored in `.dna` files.
- Map primers are drawn as a thick blue line shaped `` `-----> ``: a backtick tick at the 5' end and an arrowhead at the 3' end.
- Auto Primer Design can add a designed primer to the primer list of the open document ("Add to Primers"); a name that already exists is numbered instead of duplicated, and the primer dialog warns about duplicate names and refuses to save them.

GeneCraft 1.10.0 — what's new

GeneCraft 1.10.0 is the resource-provenance release. It removes every bundled resource whose origin was questionable and puts an explicit clean-room policy, provenance registry and third-party notices in place. All features of 1.9.0 and 1.9.1 remain.

RESOURCE PROVENANCE AND CLEAN-ROOM POLICY
- All 27 bundled sample files (plasmids, PCR and cloning constructs, reporter genes, vectors, Sanger traces, Gateway vectors, the attB PCR product) are now synthetic, independently generated demonstration files with original names and folder layout. They are produced byte-for-byte deterministically by examples/gen_samples.rs from fixed seeds; no sequence, annotation, chromatogram or artwork is taken from another application's sample project or resource bundle.
- The common-feature table is now GeneCraft's own synthetic part library ("GC" parts) generated with the samples, so feature detection works on the bundled demonstrations without a third-party collection.
- The four substitution matrices (BLOSUM62, PAM250, DNAFULL, NUC44) were re-entered from their canonical published sources and carry provenance headers.
- New provenance files: NOTICE, THIRD_PARTY_LICENSES.md (fonts, published data tables, Rust crates), CONTRIBUTING.md (clean-room development policy), docs/interoperability.md (what each format and site-recognition decision is based on), docs/development-provenance.md (resource history and remediation) and assets/SOURCES.toml (origin, license, redistribution status and SHA-256 of every asset under assets/).
- README wording that described data or interface text as derived from another product was removed; the MIT license, open-source development and .dna read/write interoperability are unchanged.
- Earlier releases and the pre-1.10.0 public git history carried the removed resources and were cleaned up: the public repository now carries the 1.10.0 state as a single commit with v1.10.0 as its only tag and release. A local backup of the earlier history was kept for audit.

The features below, first shipped in 1.9.0 and 1.9.1, remain part of 1.10.0.

MAP IMAGE EXPORT
- Export plasmid and linear maps as vector PDF and SVG (paths and glyph outlines, resolution independent, no pixel limit).
- Map watermark, on by default: the GeneCraft logo plus editable text (initially "Generated by GeneCraft"), bottom right. Switch it off or change the text; both choices are remembered between sessions.
- Map view primers are drawn as slim arrows (a thin shaft with a small solid arrowhead at the 3' end) instead of full feature-sized arrows, inside the ring on circular maps and in their own lane above the features on linear maps.

MUTATION-AWARE FEATURES
- Features remember their reference sequence. Base substitutions, insertions and deletions are detected and labelled on the map, the sequence view, the feature table and the description panel: c.123A>G, c.45_47del, c.60_61insT, p.L72M, p.E4*, p.E4fs, silent changes, and more.

AUTOMATIC PRIMER DESIGN
- New Auto Primer Design dialog. Pick a vector and inserts and get an end-to-end protocol for Gibson or Golden Gate assembly: primers with homology arms or Type IIS sites and overhangs, PCR programmes for every amplicon, the workflow steps, and in-silico validation by PCR and re-assembly.
- Mutagenesis primers from a protein change such as L72M: both a whole-plasmid inverse PCR / Gibson design and a two-fragment Golden Gate design are produced and validated in silico.
- Batch mutagenesis: enter several changes at once (for example "L72M, E8K, D23A"); each change gets its own validated Gibson and Golden Gate designs and any incomplete entry is called out.
- Codon usage is optional: pick a species (E. coli by default, plus human, mouse, rat, yeast, S. pombe, fly, zebrafish, worm, Arabidopsis) or keep the closest codon. The dialog remembers the last species and the five most recent ones.
- Ignore WT: a new checkbox, off by default and remembered as a user setting, lets a change be designed even when the stated wild-type residue does not match the sequence.
- Export the mutagenesis protocol as PDF or Word (.docx) with key parameters and the PCR conditions (annealing, extension, cycles) highlighted.
- Golden Gate mutagenesis automatically falls back to another Type IIS enzyme (BsmBI, BbsI, PaqCI, BtgZI) when BsaI cannot be used, and explains an internal site if one blocks a design.

PRIMER ORDER SHEETS (XLSX)
- Register your own .xlsx order template whose sheet has a row with placeholders such as {{id}}, {{primer_name}}, {{primer_seq}}, {{length}}, {{tm}}, {{gc}}, {{description}}, {{date_added}} or {{template}}. Pick primers from the open document and from the Primer Database and export them into the template; a starter template can be saved from the dialog. The registered template is remembered.

PROTEIN TOOLS
- Protein properties computed locally (ExPASy-style): molecular weight, theoretical pI, net charge, extinction coefficient and A280, aliphatic index, GRAVY, atomic and amino-acid composition, plus a motif search with X wildcards.
- Gel simulation for SDS-PAGE (8–15 % and 4–20 % gradient, log-linear Rf by molecular weight) and native PAGE (mobility from net charge at pH 8.3 and mass), with molecular-weight ladders.

CODE REVIEW FIXES (1.9.0 review)
- Imports are read-only sources: opening a GenBank, FASTA, plain-text or SCF file and pressing Save (or answering the unsaved-changes question with Save) asks for a new .dna file; the original file is never overwritten. Saving over an existing file that is not a .dna document is refused. Saves are staged next to the destination and renamed into place, so a failed write reports an error and leaves the previous file intact.
- Native .dna files keep the blocks GeneCraft does not interpret (enzyme cache, per-base metadata, sticky ends, ...) verbatim while the sequence is unchanged, and mutated features store their reference sequence in the file, so mutation labels survive saving and reopening.
- Editing: equal-length substitutions never move features (replacing bases with identical bases is a no-op); replacement and deletion move feature boundaries correctly and no longer shrink or lose origin-wrapping features; renaming or recolouring keeps a joined segment list, its codon_start and its mutation baseline. Stored CDS translations, protein alignment inputs, GenBank export, search hits and BLAST alignment columns all follow the current sequence.
- Closing several documents at once: "Don't Save" for one tab no longer clears the unsaved state of tabs asked about later, and cancelling the question leaves every tab dirty. Closing the window with the title-bar button or the OS quit command asks about unsaved changes first.
- GenBank round trips: long /translation qualifiers stay complete, origin-wrapping features export as join(16..18,1..3), and a CDS without a translation gets one derived from the sequence.
- Truncated or damaged .dna files and damaged XML are reported as errors instead of being opened; XML references in notes (&amp; and friends) are decoded.
- Protein FASTA downloads stay protein records and align directly; BLAST alignments keep mismatch blanks and print every column of the query and subject.
- Primer Database: storage errors are reported (the entry is rolled back and the form kept for retry) instead of claiming success; an unreadable database file is reported rather than silently replaced; writes are staged.
- Self-upgrade: downloads are checked against the size the release reports; on Windows a detached helper waits for GeneCraft to really exit, verifies the copied executable and restores the saved original when the copy does not check out.
- Team portal uploads are staged and published atomically: concurrent uploads of one name give one success, one conflict and one intact file.
- Alignments whose traceback table would not fit in memory (over 256 MB) are refused with a message instead of exhausting memory, and typing non-ASCII text in the map export colour field no longer crashes.

PACKAGING
- The macOS DMG background artwork is rendered from vector at 1x (660x420, the window size, so it fits the window exactly) and at 2x (1320x840) for Retina displays, where Finder swaps in the sharper picture without enlarging it.

FIXES
- PCR evaluation on circular templates when the reverse primer site wraps past the origin.
- Mutagenesis primers for genes on the reverse strand now carry the mutated codon in the correct orientation.
- Release notes now appear in the upgrade dialog for every new version.
