# GeneCraft features

This page describes GeneCraft's features in detail. For a short introduction see the
[README](README.md); for the experiment workspace workflow and the project-format contract see
[docs/project-workspace.md](docs/project-workspace.md).

## Contents

- [Experiment workspace](#experiment-workspace)
- [Views](#views)
- [File formats](#file-formats)
- [Editing and annotation](#editing-and-annotation)
- [Cloning and analysis tools](#cloning-and-analysis-tools)
- [Team Web Portal](#team-web-portal)
- [AI agents (MCP server)](#ai-agents-mcp-server)
- [Interface](#interface)

## Experiment workspace

**File ▸ Experiment Workspace…** opens a local project folder that keeps a whole experiment
together: documents with stable ids (linked or copied into the project), folders, project-defined
metadata, dynamic saved collections, durable results with provenance and freshness, sample review
with linked evidence, and reusable presets that run as background batches. Standalone file
opening is unchanged.

![Experiment workspace — documents view](https://github.com/YaoYinYing/GeneCraft/releases/download/documents/ws_documents.png)

- **Project folder and documents** — a project is a folder with `project.gcproj` (plain text,
  format 1). Documents are imported by **Link** (the entry points at the file where it is) or
  **Copy** (stored in `copies/<id>/` inside the project). Every document has a stable id, a
  revision that grows when its content changes, kind, length, folder, review state and note.
  **Refresh** checks every file against its recorded fingerprint; missing files are reported,
  never dropped. Saves are atomic (`.new` → primary, the last valid primary becomes `.bak`) and a
  damaged primary falls back to the backup with a visible notice.
- **Table, folders and selection** — folder navigator, sortable table (name, kind, length, folder,
  revision, review, updated), text / kind / review / metadata filters, single, Ctrl and
  Shift-click range selection, keyboard arrows; the selection is saved with the project.
- **Metadata, collections and review** — project-defined fields (text, number with unit, date,
  category) with missing ≠ zero; per-document and batch edits are single undoable steps; keyed
  CSV/XLSX metadata import with a preview of ready / overwrite / duplicate / unmatched / ambiguous
  / conversion-error rows and per-item outcomes; CSV export. Saved collections are dynamic queries
  (text, kinds, folder, review state, metadata) evaluated against the current documents.
- **Results and provenance** — operations (document report, pairwise alignment) run from the
  workspace produce durable results that record the operation version, resolved parameters, each
  input's document id, revision and content key, the preset reference when one was used, and the
  output. A result is fresh only while every input still has the content key it was computed
  from; staleness and missing sources are shown per input.

![Results — freshness, provenance and review](https://github.com/YaoYinYing/GeneCraft/releases/download/documents/ws_results.png)

- **Batch review with linked evidence** — samples are linked to a reference document and a
  sequencing trace; the workspace aligns the trace read against the reference (local alignment,
  best of forward and reverse complement), lists discrepancies with both coordinates, shows the
  alignment around a discrepancy together with the chromatogram strip, keeps missing or
  unreadable evidence from ever counting as a pass, records the reviewer decision and exports a
  plain-text report. A sample sheet (CSV) can be loaded and its rows resolved by unique name,
  candidates or manual linking.
- **Presets and batches** — operations with resolved parameters are saved as versioned presets;
  a batch runs a preset over several documents on a background thread with per-item states saved
  as they arrive (done with its result, failed with the reason, pending, cancelled). Cancel stops
  the worker and leaves the batch retryable; a late result for an input that changed in the
  meantime is discarded. Presets used by a batch cannot be deleted (edit them for a new version).

![Presets and batches](https://github.com/YaoYinYing/GeneCraft/releases/download/documents/ws_presets.png)

- **Review screen** — sample table, evidence status, aligned discrepancy strip, chromatogram,
  reviewer decision and report export:

![Batch review with linked evidence](https://github.com/YaoYinYing/GeneCraft/releases/download/documents/ws_review.png)

- Dark appearance and the Japanese interface:

<p><img src="https://github.com/YaoYinYing/GeneCraft/releases/download/documents/ws_documents_dark.png" width="49%" alt="Workspace in dark mode"> <img src="https://github.com/YaoYinYing/GeneCraft/releases/download/documents/ws_review_ja.png" width="49%" alt="Workspace in Japanese"></p>

See [docs/project-workspace.md](docs/project-workspace.md) for the user guide and the
project-format contract.

## Views

- **Map** – circular and linear plasmid maps with arrow-shaped features (short coloured
  features such as operators, promoters or tags are drawn as small compressed arrows instead of
  full-sized bands), primer binding sites
  drawn as slim purple primer arrows (a thin shaft with a small arrowhead at the 3′ end: inside
  the ring for circular maps, in their own lane above the features for linear maps), restriction
  site labels, zoom/pan, draggable feature labels, and a display-options legend that can be
  folded away to a small **Display Options** button (▾ / ▸). The **Enzyme Set** picker chooses which
  enzyme sites and labels the map draws (Unique 6+ Cutters, All Enzymes, …); highlighted enzymes
  are always drawn on top of it, however many times they cut. **File → Export → Map Image…**
  (`--dialog mapexport`) opens an Export Map Image dialog: image format (PNG, JPEG, TIFF, BMP, or **vector PDF / SVG** — the file extension decides the
  format for PNG, JPEG, TIFF and BMP), image type (colour or grayscale), resolution (Screen 96 ppi, Medium 150 ppi, High 300 ppi
  or any custom 48–600 ppi), background (white, transparent or a custom colour), aspect ratio
  (Auto, 1:1, 4:3, 3:2, 16:9) and JPEG quality. Raster maps are redrawn off-screen at the chosen
  resolution — crisp text and lines at 300 ppi, no on-screen controls, pan or zoom — and PDF / SVG
  exports are real vectors: every line, arc and label is written as a path or glyph outline, so
  they stay sharp at any zoom. A **watermark** is drawn by default in the bottom-right corner: the
  GeneCraft logo beside editable text (initially `Generated by GeneCraft`). Untick *Watermark* to
  export without it; the on/off choice and the text are remembered between sessions. The dialog
  shows the output size (and printed size) before exporting.
- **Sequence** – colour-coded, wrap-to-fit sequence view with numbered rows, feature bars,
  amino-acid translations, selection, copy/paste, insert/replace editing, IUPAC-aware search and
  an optional reverse-complement (bottom strand) display.
- **Enzymes** – restriction sites grouped by enzyme/cutter set, with highlight controls and
  simulated digests. The search box looks through every enzyme, not only the current set, so an
  enzyme that cuts more than once (or not at all) can be found and highlighted from any set;
  highlighting shows all of its sites on the map and in the sequence view, even for frequent
  cutters with many sites.
- **Features / Primers** – the Features view shows every feature as a card, not a plain table:
  a colour accent bar and strand badge (→ / ← / ↔ / •), the name in bold, a coloured type chip, the
  location and length (with ↻ for features that span the origin), a gene/product summary, a
  visibility switch and a miniature map track, with the selected feature's gene, product,
  translation and note in a details pane underneath. A row of type chips (All, CDS, promoter, …)
  filters the list, and search, Add / Edit / Duplicate / Delete, Show All / Hide All and the
  right-click menu work as before. The primer table shows length, Tm, GC content and binding
  sites.
- **History** – an annotated, timestamped history graph of the edits made to a document.
- **Gel** – in-app agarose gel simulation of one or more digests.
- **Trace** – four-dye Sanger chromatogram viewer for `.scf` and ABI `.ab1`/`.fsa` files with base calls, confidence bars coloured on a high-contrast green → red scale (green ≥ 85 %, yellow-green 70–85 %, amber 50–70 %, red below 50 %; the legend sits in the header strip),
  hover read-out, zooming, panning and selection.


## File formats

| Format | Open | Save / export |
| --- | --- | --- |
| SnapGene `.dna` | yes | yes (save / save as) |
| GenBank `.gb`, `.gbk`, `.gbff`, `.gp` | yes (DNA or protein records) | export |
| EMBL `.embl`, `.imgt` | yes (DNA or protein records) | – |
| FASTA `.fa`, `.fasta`, `.fna`, `.faa`, `.ffn`, `.fas`, `.seq`, `.fst` | yes (DNA or protein) | export |
| UniProt flat files `.txt` | yes (protein) | – |
| PIR `.pir` | yes (DNA, RNA or protein) | – |
| FASTQ `.fastq`, `.fq` | yes (first read's sequence) | – |
| Plain sequence text | yes | – |
| SCF trace `.scf` | yes (Trace view) | – |
| ABI trace `.ab1`, `.fsa` | yes (Trace view) | – |
| Feature / primer tables | – | CSV export |
| Plasmid map image | – | PNG, JPEG, TIFF or BMP export at 96–600 ppi, or vector PDF / SVG; colour or grayscale, white / transparent / custom background, several aspect ratios, optional watermark (**File → Export → Map Image…**) |
| Primer order sheet | – | XLSX export filled into your own template (or the built-in one) (**Actions → Primer Order Sheet (XLSX)…**) |
| Protocol document | – | PDF or Word (`.docx`) export with key parameters, PCR conditions highlighted and the cloning-process diagram (**Auto Primer Design → Export PDF / Export Word**); the diagram alone as SVG (**Export SVG…**) |


## Editing and annotation

- Add, edit and delete features and primers; detect common features (promoters, origins, tags,
  etc.) by DNA match against a built-in feature database. **Actions → Gels & Features → Common
  Feature Database…** (`--dialog featuredb`) lists the built-in entries with a search box and
  details (type, orientation, length, colour, note, translation, sequence) and keeps your own
  entries: give a name, type (CDS, promoter, terminator, rep_origin, enhancer, LTR,
  misc_feature, …), orientation (forward or reverse), sequence in A, C, G and T (at least
  10 bp) and a note; Detect Common Features searches them after the built-in database. The
  entries are stored in `my_common_features.json` in the configuration folder; a file that
  cannot be read is reported and blocks edits until it is fixed. When nothing is detected the
  dialog offers **Search InterPro domains online…** (see Online Tools), which opens the
  InterPro Domains tab with the document's UniProt accession filled in; consent to the InterPro
  terms in Preferences is required first.
- **Mutation-aware features** – each feature remembers its reference sequence when the document
  is opened or a feature is added. After base edits (substitutions, insertions, deletions, also on
  the reverse strand) the map, the sequence view, the feature cards and the description panel
  detect which features changed and label every change: DNA changes as `c.123A>G`,
  `c.45_47del`, `c.60_61insT`, protein changes as `p.L72M`, `p.E4*`, `p.E4fs`, plus silent
  changes (for example `p.L72=`); the feature card and description show a summary such as
  “c.214A>G · p.L72M”. In native `.dna` files the reference of an edited feature is stored with
  the file, so the labels survive saving and reopening; documents imported from GenBank, EMBL,
  FASTA or text establish their reference when they are opened. The stored `translation` of a CDS is
  kept in step with the sequence on every edit (sequence view, GenBank export and protein
  alignment all read the same, current translation). Edits move annotations as one step, not as
  delete-then-insert: an equal-length substitution never moves a feature (replacing bases with
  the identical bases is a no-op), replacing or deleting bases moves boundaries before the edit
  not at all, boundaries after it by the length change and a boundary inside the edited stretch
  onto the replacement, and an origin-wrapping feature is split at the origin, transformed piece
  by piece and joined again. Renaming, recolouring or re-noting a feature keeps a joined or
  origin-wrapping segment list, its `codon_start` and its mutation reference; moving it to a
  different stretch re-annotates it on the current sequence.
- **Imports are read-only sources** – a document opened from GenBank, EMBL, FASTA, UniProt, PIR,
  FASTQ, plain text or an SCF/ABI trace never has a save destination: **Save** (and Save from the close question) asks for a new
  `.dna` file, the original bytes stay untouched, and a destination equal to the source file or
  an existing file that is not a `.dna` document is refused with an explanation. Saves are staged
  in a temporary file next to the destination and renamed into place, so a failed write reports
  an error and leaves the previous file as it was. Native `.dna` files save in place as before;
  blocks of the original file that GeneCraft does not interpret (enzyme cache, per-base metadata,
  sticky ends, …) are written back verbatim while the sequence is unchanged, and dropped after a
  sequence edit when their coordinates would be stale.
- Undo/redo with snapshots, full history recording, multiple open documents in tabs. Closing a
  tab (`Ctrl+W` on Linux/Windows, `⌘W` on macOS, the tab's × button, **Close Tab**, **Close
  Other Tabs**, **Close All Tabs** or quitting) checks for unsaved edits first and asks whether
  to **Save**, **Don't Save** or **Cancel**; after **Save** the requested action continues (a
  document that has never been saved asks for a file name first). Closing several tabs at once
  asks about each unsaved document in turn, and a document answered **Don't Save** stays marked
  as unsaved until the whole operation goes through — cancelling the question on a later tab
  leaves every tab as it was, so nothing is discarded silently later. Closing the window with
  its title-bar button (or the OS quit command) runs the same question before the window goes
  away, and after an upgrade has been installed the app closes itself the same way.
- Search hits follow the sequence they were found on: after an edit, undo, redo or rotation that
  removes or moves the matches, **Find Next** uses the recomputed hits instead of the old
  positions.
- Find DNA patterns (including IUPAC ambiguity codes), select all, copy, cut, paste, insert,
  replace and delete bases.
- Right-click context menus throughout the map, sequence view, tables, document tabs and the
  project browser (for example: drag-select bases → right-click → **New Primer from Selection**).
- **Biosamples collection** – **Actions → Biosamples…** browses the DNALinux/biosamples reference
  collection (pinned as the `third_party/biosamples` git submodule, never vendored into the
  repository): FASTA (DNA and protein), GenBank, SnapGene, EMBL, ABI trace, UniProt, PIR and
  FASTQ files grouped by format with their size and a preview of the first lines (files of the
  newer formats that cannot be read, such as a text file named `.ab1` or a trace without base
  calls, are skipped); **Open as Document** reads the selected file through the normal readers as
  an imported document (it is never saved in place). GeneCraft ships no bundled sample files. If the
  submodule is not checked out, **Fetch from GitHub** shallow-clones the collection into the
  config folder; `GENECRAFT_BIOSAMPLES_DIR` points at another checkout. The common-features
  library used by *Detect common features* is derived from two plasmids of the collection
  (pBAD30 and addgene plasmid 11664), so the detection finds real genes, promoters, origins and
  terminators (araC, AmpR/bla, CmR, DsRed-Express, P15A/ColE1/M13 origins, CMV promoter, …) in an
  unannotated copy of either plasmid.
- **SnapGene data sync** – **Actions → SnapGene Sync…** migrates a SnapGene data folder
  (Collections and `.dna` documents) into GeneCraft. The dialog finds the usual SnapGene folders
  automatically (or takes any folder), lists every `.dna` file with its status — new, changed,
  up to date or unreadable — and **Sync Now** copies new and changed files into a GeneCraft
  library folder (`snapgene_library/` in the config folder), records a manifest
  (`snapgene_sync.db`) and imports the SnapGene primers into the Primer Database (duplicates by
  sequence are skipped). Files in the SnapGene folder are never changed or deleted, and later
  syncs only pick up what is new or changed.


## Cloning and analysis tools

- **Restriction and insertion cloning** – pick a vector and insert, choose enzymes, simulate the
  ligation product with features and primers carried over.
- **PCR** – pick a template and primers, check annealing and product size, add 5′ tails, save
  edited primers back to the document.
- **Reaction Setup (bench recipes)** – **Actions → Reaction Setup (PCR Master Mix, Ligation, Agarose Gel)…**
  (`--dialog recipe`) turns the in-silico design into pipetting volumes. The **PCR master mix**
  tab takes the reaction volume (20, 25 or 50 µL), the number of reactions and an overage and
  lists every component per reaction and in total: 10× PCR buffer, dNTP mix (0.2 mM each),
  forward and reverse primer (0.4 µM each), polymerase (1.25 U per 25 µL) and nuclease-free
  water to volume, with the template DNA (1 µL) added to each tube separately; volumes below
  1 µL are called out so they are prepared in the mix rather than tube by tube. The **Ligation**
  tab computes a T4 DNA ligase reaction from the vector and insert lengths (the open document
  prefills the vector), the vector DNA amount, the insert : vector molar ratio (1:1, 3:1, 5:1 or
  8:1) and the stock concentrations: insert ng = vector ng × ratio × insert bp / vector bp,
  pmol (pmol = ng × 1000 / (bp × 660)), the µL of vector, insert, 10× ligase buffer, ligase and
  water to volume, a dilution hint when a DNA volume is below 1 µL, and a warning when the DNA
  overfills the reaction. The **Agarose gel** tab casts and runs a horizontal gel from the
  smallest and largest fragment, the gel volume, the buffer (TAE 1×, TBE 0.5× or TPE 1×) and
  the electrode spacing, and shows it as a plain table: the agarose percentage from the
  standard low-EEO resolution table (Sambrook & Russell, Table 5-5: 0.3 % for
  5–60 kb, 0.6 % for 1–20 kb, 0.7 % for 0.8–10 kb, 0.9 % for 0.5–7 kb, 1.2 % for 0.4–6 kb,
  1.5 % for 0.2–3 kb, 2.0 % for 0.1–2 kb) and the agarose to weigh, the stock (50× TAE, 5× TBE
  or 10× TPE) and water to make the volume, ethidium bromide (0.5 µg/mL final from a 10 mg/mL
  stock, added at 55 °C), 6× loading buffer (0.2 volumes) and the running voltage (1–5 V/cm
  across the electrode spacing), with a warning when no single percentage resolves both
  fragment sizes, when fragments are over 60 kb (PFGE) or under 100 bp (polyacrylamide), for a
  fragile gel below 0.5 %, and for borate in TBE that inhibits ligation. The dialog is inputs
  and numbers only — no explanatory paragraphs.
- **Hybridization Calculator** – **Actions → Hybridization Calculator…** (`--dialog probe`) gives
  the melting temperature and working temperatures of a DNA oligonucleotide probe. Enter or
  paste the probe sequence (the selected region of the open document prefills it), the Na⁺
  concentration and the percentage of mismatched base pairs, and pick an equation:
  **Bolton–McCarthy / Baldino** (`Tm = 81.5 + 16.6 log10[Na⁺] + 0.41 (%G+C) − 675/n − 1.0 m`,
  stated for Na⁺ ≤ 0.5 M and 30–70 % G+C), **Guessmer (Hall et al.)** (`− 500/n − 1.0 m`, for
  Na⁺ ≤ 1.0 M) or the **Wallace rule** (`2(A+T) + 4(G+C)`, 15–20 nt perfect duplexes at high
  ionic strength; Sambrook & Russell, Molecular Cloning, 3rd ed., Chapter 10). The table
  lists the length, G+C content, Tm, the hybridization temperature (Tm − 12 to Tm − 5 °C), the
  stringent wash temperature (Tm − 5 °C) and amber warnings when the entered values fall
  outside the stated limits of the chosen equation.
- **Oligo Calculator** – **Actions → Oligo Calculator…** (`--dialog oligo`) gives the molecular
  mass, yield conversion and resuspension volume of an oligonucleotide. Paste the sequence (the
  selected region of the open document prefills it), the amount in nmol and the target
  concentration in µM: the table lists the length, G+C content, molecular mass
  (313·A + 304·T + 289·C + 329·G Da), pmol per µg (10⁶ / Mr; Appendix 6, Table A6-13), the mass
  of the entered amount and the volume of water or TE to add for the target concentration.
- **Media & Antibiotics** – **Actions → Media & Antibiotics…** (`--dialog media`) is a bench
  reference from Appendix 2. The **Media** tab scales the liquid media for *E. coli* (LB, 2× YT,
  SOB, SOC, Terrific Broth, NZCYM, NZYM, NZM, M9 minimal, GYT) to the entered volume and adds
  agar for plates (15 g/L) or top agar (7 g/L) when chosen; the **Antibiotics** tab lists the
  stock solutions and the stringent / relaxed working concentrations of Table A2-1 (ampicillin,
  carbenicillin, chloramphenicol, kanamycin, streptomycin, tetracycline) with the filter and
  Mg²⁺ notes.
- **Golden Gate assembly** – simulate a BsaI-type assembly from compatible fragments.
- **Gibson assembly (homology cloning, In-Fusion / NEBuilder style)** – pick a circular or linear
  vector backbone and one or more inserts that share short homology arms (15–40 bp by default,
  adjustable 8–120 bp). For a circular vector the linearization site is found from the first
  insert's 5′ arm (including arms that span the origin); the inserts are trimmed, joined in order
  and the product is reported with every junction, its overlap length and sequence. Features and
  primers on the backbone and inserts are carried into the seamless circular product, which is
  created as a new document with a history entry; a live diagram shows the assembly and explains
  any broken junction.
- **Gateway cloning (BP and LR recombination)** – site-specific recombination between attB, attP,
  attL and attR sites. The dialog recognizes the canonical attachment sites and their common
  variants (attB1–6, attP1–6, attL1–6, attR1–6) in any open document and lists
  them next to each vector and insert; each site recombines only with the partner of the same
  number. **BP** combines a circular donor vector (attP1/attP2 flanking a stuffer cassette) with
  an attB-flanked PCR product or fragment to give a circular **entry clone** flanked by attL
  sites; **LR** combines the entry clone with a circular destination vector (attR1/attR2) to give
  the **expression clone** flanked by attB sites. Both
  strands and circular or linear fragments are handled, the replaced cassette becomes the
  reported byproduct, features from the backbone and the insert are carried over, the new attL or
  attB sites are annotated, the product keeps the vector origin, and a live diagram shows the
  layout and each recombination event.
- **Agarose gel simulation** – compare digests or PCR products side by side. The gel dialog
  picks the ladder lane: the built-in 1 kb ladder or the user's own ladders registered in
  **Tools → Reagent Library… → Ladders** (name and band sizes in bp, stored in
  `my_ladders.json`).
- **Auto Primer Design (assembly and mutagenesis)** – **Actions → Auto Primer Design (Assembly /
  Mutagenesis)…** (`--dialog primerdesign`) is an end-to-end primer and protocol pipeline.
  The **Assembly** tab takes a vector and one or more inserts (fragments from open documents or
  files) and a strategy — **Gibson** (primers with 25 bp homology arms) or **Golden Gate**
  (Type IIS enzyme BsaI, BsmBI, BbsI, PaqCI, BtgZI, Esp3I, SapI, AarI or BspQI, with 4-nt
  overhangs) — and produces the primers for every fragment, a PCR programme for each amplicon
  (Tannealing from primer Tm, extension time from length, cycles), the ordered assembly workflow
  and in-silico validation: every primer is checked by PCR against its template and the
  resulting products are re-assembled to confirm the junction sequences. The **Mutagenesis**
  tab turns protein changes into experimental mutagenesis primers: enter one change or a batch
  (`L72M`, or `L72M, E8K, D23A` — comma, semicolon, slash or whitespace separated) for a CDS
  feature and get both a Gibson-style whole-plasmid inverse-PCR design and a two-fragment Golden
  Gate design, each validated in silico with the mutated residue and codon shown (`CTG → ATG`).
  The codon is the **closest codon** to the original, or the preferred codon of a chosen
  **species** (*E. coli* by default, plus human, mouse, rat, yeast, *S. pombe*, fly, zebrafish,
  worm and *Arabidopsis*); the dialog remembers the last species used and the five most recent
  ones. If the starting residue does not match the reference sequence a warning explains the
  mismatch; tick **Ignore WT** (off by default, remembered as a user setting) to mutate that
  position anyway. When a plasmid contains a BsaI site, the Golden Gate design automatically
  falls back to BsmBI, BbsI, PaqCI or BtgZI. The batch designer fits the whole input into the
  **fewest reactions**: proximal changes — codons within 18 bp of each other whose combined
  primer stays within 90 bases — are merged into one reaction (`L45F, Q48W` becomes the single
  reaction `L45F + Q48W`), so one primer pair (Gibson) or one Golden Gate pot installs them
  together; the merged Golden Gate design keeps the overhang on one change and carries the
  others as mismatched bases in the 3′ annealing part of the neighbouring primer (at least 12
  matching bases stay at the 3′ end). Distant changes stay separate reactions, results are shown
  per reaction, the summary counts changes and reactions (for example 3 changes in 2 reactions),
  and incomplete entries are named. In the result cards the mismatched (mutagenesis) bases are highlighted in
  red right in the primer sequences (with a legend), and the key parameters — product size,
  enzyme, annealing temperature, extension time and cycles — are emphasised. **Export PDF…** and
  **Export Word (.docx)…** write the complete protocol — primers, PCR programmes, workflow,
  validation results and a cloning-process diagram (templates with each primer on its own line,
  amplicons, junctions, mutation positions and the assembled product; numbered step badges,
  the method in a pill, a junction/mutation legend card and a circularisation-overlap label for
  whole-plasmid inverse PCR) — with the key parameters and the annealing /
  extension / cycle conditions highlighted in yellow; **Export SVG…** saves the cloning-process
  diagram as a standalone vector image. The designed output, protocol text, report headings and
  printed documents follow the interface language (English, Japanese, Simplified Chinese).
- **Primer Order Sheet (XLSX)** – **Actions → Primer Order Sheet (XLSX)…** (`--dialog order`)
  exports the primers you pick (from the open document and from the Primer Database) into an
  Excel `.xlsx` order sheet. **Register Template…** accepts your own workbook: any row containing
  placeholders such as `{{id}}`, `{{primer_name}}`, `{{primer_seq}}`, `{{length}}`, `{{tm}}`,
  `{{gc}}`, `{{description}}`, `{{date_added}}` or `{{template}}` is repeated once per primer
  (cells resolve shared strings, keep their styles and following rows are shifted down). The
  template path is remembered; **Save Starter Template…** writes the built-in template, and
  **Export XLSX…** fills the registered template (or the built-in one). No Excel installation is
  needed — the workbook is written directly.
- **Protein Properties & Motif Search** – **Actions → Protein Properties & Motif Search…**
  (`--dialog proteintools`) computes ExPASy ProtParam-style properties locally, with no internet
  connection: molecular weight, theoretical pI and net charge (Bjellqvist pKa set), extinction
  coefficient at 280 nm and A280 of a 0.1 % solution (reduced/oxidized), aliphatic index, GRAVY,
  atomic composition with molecular formula and the full amino-acid composition. It works on any
  CDS feature of the open document or a pasted sequence, and the motif search finds every match
  of a pattern (`X` = any residue, e.g. `KLXG`) with its positions. **Copy Report** copies a
  plain-text summary.
- **Protein Gel Simulation (SDS-PAGE and Native PAGE)** – the second tab of Protein Tools
  (`--dialog proteingel`, also `--dialog sds` / `--dialog native`) simulates SDS-PAGE (8 %, 10 %,
  12 %, 15 % or 4–20 % gradient; log-linear Rf against molecular weight) and native PAGE
  (mobility from net charge at pH 8.3 and mass, so basic proteins migrate towards the cathode,
  which is flagged), with a choice of molecular-weight ladders (PageRuler Plus 10–250, Broad
  range 6.5–212, Low range 6.5–97) or none. Load one or more CDS features or a pasted protein,
  see the simulated slab gel with labelled bands, apparent molecular weight or Rf / charge per
  lane, and an explanation of the model.
- **Align Sequences** – pairwise global (Needleman–Wunsch) and local (Smith–Waterman) alignment
  with affine gap penalties, or centre-star multiple alignment, using the standard substitution
  matrices (DNAFULL, NUC44, BLOSUM62, PAM250; canonical published tables, see
  `THIRD_PARTY_LICENSES.md`). DNA or protein input; copy the alignment as FASTA.
- **Phylogeny & PSSM** – **Actions → Analysis → Phylogeny & PSSM…** (`--dialog phylo`; `pssm`
  opens the PSSM tab, `msa` the MSA tab) turns an alignment into a tree and a scoring matrix, and
  can fetch a homologous-sequence MSA first. **MSA Search** sends the chosen protein — a protein
  document or the translation of a DNA document's CDS — to the public ColabFold MMseqs2 server
  (`api.colabfold.com`) through `curl`, waits for the job, downloads the result archive with
  `curl -o` and unpacks it with the system `tar`, then reads `uniref.a3m` up to 400 sequences.
  **Tree** builds a Neighbor-Joining tree (Saitou–Nei) from pairwise p-distances (gaps ignored
  pairwise, negative branches clamped to 0) of the first *n* sequences (default 40, adjustable),
  draws it as a phylogram with the query highlighted, and offers the Newick text with **Copy
  Newick**. **PSSM** builds a log-odds position-specific scoring matrix from every alignment row
  (protein 20-letter or DNA A/C/G/T alphabet, background from the alignment's own composition,
  pseudocount 0.5): a shaded matrix of blocks of 20 columns with consensus and per-column
  information content, the total score of every sequence in bits, and **Copy PSSM (TSV)** for the
  whole matrix. An alignment can also come from the Align dialog's **Tree & PSSM…** button, or
  from **Align open documents** (centre-star multiple alignment of the open documents with the
  default matrix of their molecule).
- **Find ORFs** – search the six reading frames for open reading frames (minimum length, start
  codon requirement, reverse strand optional), then add the selected ORFs as CDS features with
  translations. A six-frame map above the results table draws every ORF as an arrow on its frame
  track (+1…+3 above, −1…−3 below; forward arrows green pointing right, reverse arrows amber
  pointing left, the arrowhead at the 3′ end): hover an arrow for its range, length and protein
  start, and click an arrow (or its checkbox) to select or deselect that ORF.
- **Codon Usage Table** – codon counts, per-1,000 frequency, within-amino-acid share, GC and GC3
  for the whole sequence or any CDS feature; copy as a tab-separated table.
- **Reverse Translate (protein → DNA)** – paste a protein in one-letter (`MVSKGEEL…`) or
  three-letter (`Met Val Ser Lys…`) codes and get coding DNA written with the most frequent
  codons of *E. coli*, human or *S. cerevisiae*, or with the codon usage of the open document
  (amino acids the document does not use fall back to the chosen table). The dialog opens
  prefilled with the translation of the active document's CDS, reports length, GC content and
  any skipped characters, and creates a new linear DNA document with the CDS feature annotated.
  Tick **Optimize for expression (codon optimization)** to keep the host's codons but swap
  synonymous ones where the sequence would carry restriction sites to avoid (a comma-separated
  enzyme list, prefilled with the common cloning and Golden Gate Type IIS sites EcoRI, BamHI,
  HindIII, XbaI, SalI, PstI, KpnI, SmaI, SacI, NotI, XhoI, NdeI, NcoI, SpeI, BglII, NheI, EcoRV,
  BsaI, BsmBI and BbsI) or runs of five or more identical bases. Each repair takes the synonymous
  codon that loses the least host preference (the codon's share among its amino acid relative to
  the most used one; with a document reference the codon adaptation index, CAI, is reported) and
  a swap is only taken when it removes more sites or runs than it creates. The dialog reports the
  restriction sites and homopolymer runs before → after, the number of synonymous swaps, the
  share of preferred codons, the CAI when a document codon usage is used, and any site that no
  synonymous codon can remove or unknown enzyme name; the created CDS document carries the
  optimized sequence ("Created by codon optimization").
- **RNA Secondary Structure** – Nussinov-style folding prediction with stacking bonus, dot-bracket
  output and an arc diagram; copy the dot-bracket string.
- **Primer Database** – a personal library of primers shared by every document and saved in
  `primers.tsv` in the user's configuration folder. **Actions → Primer Database…**
  (`--dialog primerdb`, also on the **Primer Database…** button of the Primers view) lists the
  stored primers with their label, note, length, Tm and GC content, and shows for the selected
  primer whether — and where — it binds in the active document. Add primers with the
  **+ Add Primer to Database…** form (name, sequence, label, note; labels already in use are
  offered as chips) or straight from a document with **Add to Primer Database** in a primer's
  right-click menu; duplicates are recognised by sequence and refused. **Annotate Sequence**
  adds every database primer that binds in the active document to its Primers (with undo and a
  history entry), and stored primers can be copied to the clipboard or deleted. Set
  `GENECRAFT_PRIMER_DB` to keep the database in a file of your choice.
- **Sequence Properties** – **Actions → Sequence Properties…** (`--dialog props` for the DNA tab,
  `--dialog props_protein` for the protein tab) reports the physical properties of the active
  document, its selection or any feature. The **DNA** tab shows length, GC content (with A+T),
  base composition, single- and double-stranded molecular weight, extinction coefficient at
  260 nm, the mass of 1 A260 unit and three melting temperatures (nearest-neighbour SantaLucia
  1998 at 50 mM Na⁺, the GC-content formula and the Wallace rule for short oligomers). The
  **Protein** tab computes from a CDS translation or a pasted sequence: length, molecular weight,
  isoelectric point (EMBOSS pKa set), net charge at pH 7.0, extinction coefficient at 280 nm
  (reduced and with cystines, Pace et al. 1995), A280 of a 0.1 % solution, GRAVY hydropathy
  (Kyte–Doolittle), aliphatic index and the full 20-amino-acid composition. **Copy properties**
  puts a plain-text summary on the clipboard.
- **CRISPR Guide Design** – **Actions → CRISPR Guide Design…** (`--dialog crispr`) finds every
  20-nt protospacer next to a PAM on both strands of the active document (circular sequences
  included) and lists the guides in a table with target, PAM, position, strand, GC %, a 0–100
  score and the number of off-targets. Choose the PAM from NGG (SpCas9), NAG, NGA, NRG or NG
  (SpCas9-NG), sort by best score or by position, and select a guide to **Copy target**,
  **Copy target + PAM** or **Add as Feature** (a `CRISPR Guide` feature with `target`, `pam` and
  `note` qualifiers, on the right strand and colour, recorded in Undo and History). The score is
  a transparent local heuristic (GC content near 50 %, no poly-T tract, 5′ G bonus) and the
  off-target count compares all protospacers of the sequence within two mismatches — no cloud
  service is involved.
- **Molecule Viewer (folding pipeline)** – press **Open in Molecule Viewer** in the RNA folding
  dialog to turn the dot-bracket structure into a coarse-grained 3D model (phosphate `P` and
  `C1'` beads, A-form-like stems, loop caps and radiating multi-branch stems) and explore it in an
  interactive canvas: drag to rotate, scroll to zoom, double-click to reset, switch between
  *Trace*, *Stick* and *Spheres* styles and *Base* / *Element* colouring. A command line in the
  spirit of [patinae](https://github.com/zmactep/patinae) reproduces any view
  (`rotate x 30`, `zoom 1.2`, `style spheres`, `color element`, `spin on`, `reset`, `help`), and
  **Copy PDB** exports the model as PDB text (`ATOM`, `CONECT` and base-pair `REMARK` records).
- **Assemble Contigs** – merge overlapping sequencing reads (for example Sanger `.scf` or `.ab1` reads of a
  plasmid and its regions) with a greedy overlap–layout–consensus assembler. Choose the reads, minimum overlap and
  minimum identity; reads are oriented forward or reverse-complemented as needed, mismatches in
  overlaps are counted, and the result shows a read layout track, per-join identity and the
  colour-coded consensus, which can be copied or opened as a new linear document. Every ticked
  read has **Ignore start** / **Ignore end** fields: bases skipped before assembly (low-quality
  heads and tails, vector or primer sequence, …) with a live kept-length read-out. Trace reads
  also show a small confidence strip on the trace view's green → red scale with the ignored ends
  veiled, and **Trim low confidence (< Q*N*)** sets both fields to the first and last base at or
  above the chosen quality threshold; the product's history notes the ignored bases per read.
- **Online Tools** – **Actions → Online Tools (BLAST, SWISS-MODEL, Downloads)…** (`--dialog online`;
  `--dialog blastp`, `--dialog swissmodel` and `--dialog download` open the other tabs) brings the
  web services a cloning project usually needs into one dialog. **NCBI BLAST** submits nucleotide
  or protein searches to the NCBI BLAST URL API — programs megablast, blastn, blastx, blastp,
  tblastn and tblastx, against nucleotide (core_nt, nt) or protein (nr, refseq_protein,
  swissprot, pdb) databases — using the whole document, the selection, the translation of any CDS
  or a pasted sequence as query. The search runs in the background and can be cancelled (which
  deletes the request at NCBI); when it finishes the dialog lists the hits and shows the
  statistics (E-value, bit score, identities, positives, gaps, ranges) and the best-scoring
  alignment of the selected hit, and **Copy Results** copies a plain-text report. **Open in NCBI
  BLAST Website** hands the same program, database and query to the browser. **SWISS-MODEL**
  copies the protein sequence (CDS translation or pasted) to the clipboard and opens the
  SWISS-MODEL modelling page, with the same hand-off for UniProt BLAST and AlphaFold DB.
  **Download Sequence** fetches records by accession number — GenBank records from NCBI
  Nucleotide, FASTA from NCBI Protein or UniProt — and opens each one as a new document with a
  history entry; several accessions can be downloaded at once. Requests go through the system
  `curl` program, like the self-upgrade; sequences are sent to NCBI (BLAST, downloads) over the
  internet, and reach SWISS-MODEL, UniProt BLAST or AlphaFold only when you paste them there in
  your browser. **Database Search** (`--dialog uniprot`, `--dialog rcsb`, `--dialog addgene`,
  `--dialog databases`) searches three more resources and opens a hit as a new document with
  **Open as New Document**: **UniProt** (REST search: accession, protein name, organism and
  length; opens the FASTA record), **RCSB PDB** (full-text structure search, titles and chain
  counts from the data API; opens the FASTA of the entry's first polymer chain) and **Addgene**
  (plasmid catalog search: number, name, purpose and depositor; opens the GenBank record of the
  published full sequence through Addgene's file-collection API). The queries are sent to the
  chosen database over the internet through `curl`. **InterPro Domains** (`--dialog interpro`,
  `--dialog pfam`) looks up the protein domains of a UniProt accession — typed, or filled in
  from a protein record's `sp|P42212|…` name or a feature's `UniProtKB:` cross-reference — in
  the EBI InterPro API: integrated InterPro entries first, then member databases (Pfam, SMART,
  CDD, SUPERFAMILY, CATH-Gene3D, PRINTS, …) with their residue ranges, E-values and parent
  entries; it is also offered from **Detect Common Features** when nothing is found. InterPro
  and Pfam are third-party services whose terms of use the user has to accept personally, so
  the lookup stays disabled until **Preferences → Online services → Allow InterPro/Pfam online
  domain search** is ticked (off by default, saved in the settings). The Phylogeny & PSSM
  dialog's MSA Search sends the query protein to the public ColabFold MMseqs2 server at
  `api.colabfold.com` the same way.
- **Self-upgrade** – **Help → Check for Updates…** asks GitHub Releases for the latest version,
  compares it with the running build, shows the release notes (only this release's section, as
  formatted headings, bullets and bold/code text) and downloads the package for your
  platform. On Linux it installs the `.deb` through `pkexec dpkg -i` (or shows the exact
  `sudo dpkg -i` command when no graphical prompt is available), on macOS it opens the `.dmg` so
  you can drag GeneCraft into Applications, and on Windows it swaps the executable and restarts.
  `genecraft --check-update` performs the same check from a script.


## Team Web Portal

GeneCraft includes a small HTTP server that turns a shared folder into a collaboration space for
everyone who can reach it:

- Start it from **Actions → Team Web Portal…**, pick the shared folder and port, and press
  **Start Sharing**. The dialog shows the local and network addresses, how many files, comments
  and requests it has served, and a live activity feed. Closing the dialog stops sharing.
- Or run it headless on a server or workstation:

  ```sh
  genecraft --portal /path/to/shared/folder --port 8787
  ```

- Collaborators open the address in any browser. They can browse the shared folder, inspect a
  sequence's length, topology, GC content, features, primers and bases, download and upload
  `.dna`, GenBank, EMBL, FASTA, UniProt, PIR, FASTQ and SCF/ABI trace files (uploads are validated before they are saved), and post
  comments that everyone sees. Links of the form `http://host:8787/#file=name.dna` open a specific
  file directly.
- The portal has **no authentication or encryption**: anyone who can reach the address can read
  the folder, upload files and comment. Run it only on trusted networks.


## AI agents (MCP server)

- GeneCraft is also an **MCP (Model Context Protocol) server**: `genecraft --mcp` (or
  `genecraft mcp`) speaks JSON-RPC 2.0 over stdin/stdout, so an AI agent can open sequence files
  and call GeneCraft's own code without a window or a display. Any MCP client that starts stdio
  servers can use it.
- **Document tools** — `open_file`, `list_documents`, `close_document`, `get_sequence`,
  `get_features`, `get_primers`, `detect_common_features` (built-in library plus your Common
  Feature Database), `find_orfs`, `restriction_sites` and `pcr`. Files are loaded exactly as
  **File ▸ Open** loads them and stay in memory for the session; nothing is written back.
- **Bench calculators** — `primer_tm` (five Tm models), `reverse_translate`, `pcr_master_mix`,
  `ligation_setup`, `agarose_gel`, `oligo_calculator`, `probe_tm` and `medium_recipe`: the same
  numbers the dialogs and the PDF report show, returned as tab-separated text.
- Errors keep the dialogs' wording (for example `PCR failed:` with one bullet per problem);
  protocol details, the full tool list and client configuration are in
  [docs/mcp.md](docs/mcp.md).


## Interface

- Light and dark themes; the default *System* mode follows the operating system.
- All 31 toolbar, appearance, history, preference and dialog icons are SVG files in
  `assets/icons/`, drawn by the built-in SVG renderer and tinted with the current text colour.
- The GeneCraft logo (`assets/genecraft.svg`) is rendered to PNG (`assets/genecraft-256.png`,
  `assets/genecraft-1024.png`) and used as the window and taskbar icon, the desktop icon in the
  `.deb`, the `AppIcon.icns` of the macOS app bundle, the logo at the top of this README, and is
  also drawn beside the **GeneCraft** wordmark in the menu bar.
- Interface languages: English, 日本語 (Japanese) and 简体中文 (Simplified Chinese), with
  independently written translations. Switch the language in **Edit → Preferences…** (or the
  Language section of the Preferences dialog) at runtime, or start with `--lang ja` / `--lang zh`;
  the bundled CJK fallback font is the full Droid Sans Fallback (Apache-2.0, ~28k characters), so
  Chinese and Japanese text in documents, feature names, notes and file names renders too. The
  menus, toolbar, view tabs, dialogs — including the About box, the Keyboard Shortcuts list, the
  Preferences dialog, the unsaved-changes question and every dialog added later (Sequence
  Properties, CRISPR Guide Design, …) — are translated.
- **Guided tour** – **Help → Take the Quick Tour** (or `--tour [STEP]`) walks through the main
  window one region at a time: the menu bar, project panel, tabs and toolbar, map view, view tabs
  and description panel are dimmed and highlighted in turn while a card explains each area
  (Next / Back, arrow keys, Skip). The tour opens automatically on the first start without a file
  only; once it has been seen (or closed) it does not appear again on later launches — tick *Show
  the quick tour on startup* in Preferences, or replay it any time from there.
- **Preferences** – **Edit → Preferences…** (`--dialog prefs`) gathers every setting in one
  dialog, laid out like a system preferences window with group tags on the left (Appearance, Language,
  Panels, Map view, Sequence view, Primers, Reagents, File associations, Online services, Tour): appearance (System / Light / Dark, and a **Color-blind friendly palette** switch that remaps the feature, enzyme, primer and tool colours to a colour-blind-safe palette), language, project and description panels, map
  display options (enzymes, features, primers, labels, colours, translations), sequence view
  options (reverse complement, all restriction sites), the **Tm model** and the tour. The
  **Primers** group chooses the melting-temperature model used for every primer Tm in the
  application: SantaLucia 1998 nearest-neighbour with the classical 16.6·log10[Na⁺] salt
  correction (default), SantaLucia 1998 with the length-dependent 0.368·(N−1)·ln[Na⁺] salt
  correction, Breslauer 1986, the GC-content formula (81.5 + 16.6·log10[Na⁺] + 0.41·GC% −
  675/N) or the Wallace rule 2(A+T) + 4(G+C) — all at 50 mM Na⁺ and 250 nM oligo. The same
  choice is offered as a **Tm model** picker in the Auto Primer Design dialog; it applies to the
  primer list, primer design (annealing length and PCR annealing temperature), order sheet and
  exported protocols, and is remembered in the settings. The **Online services** group holds the
  InterPro/Pfam consent switch (see Online Tools). The dialog shows where the
  settings file is saved. Choices made inside other dialogs are remembered too: the map watermark
  (on/off and text), the registered Primer Order Sheet template, and — for mutagenesis primer
  design — the codon-usage species (last used and the five most recent), and the **Ignore WT**
  option (off unless you tick it).
- **File dialogs** – Open, Save As and Export use the operating system's own file chooser
  (`zenity` or `kdialog` on Linux, the standard macOS panels through `osascript`, PowerShell's
  dialogs on Windows) with a file-type filter for the format being opened or exported. The
  dialog opens in the folder of the last file you opened, saved or exported (remembered in the
  settings file), so you do not have to navigate there again. When no system dialog program is
  available — or `GENECRAFT_BUILTIN_DIALOG=1` is set — GeneCraft falls back to its built-in file
  browser, which starts in the same remembered folder.
- **Settings and cache** – preferences (theme, language, tour, panel visibility, last folder) are
  stored per user and restored on the next launch:

  | OS | Settings | Cache (downloaded updates) |
  | --- | --- | --- |
  | Linux | `$XDG_CONFIG_HOME/genecraft/settings.db` (default `~/.config/genecraft/`) | `$XDG_CACHE_HOME/genecraft/` (default `~/.cache/genecraft/`) |
  | macOS | `~/Library/Application Support/GeneCraft/settings.db` | `~/Library/Caches/GeneCraft/` |
  | Windows | `%APPDATA%\GeneCraft\settings.db` | `%LOCALAPPDATA%\GeneCraft\cache\` |

  `GENECRAFT_CONFIG_DIR` and `GENECRAFT_CACHE_DIR` override both locations (useful for portable
  setups and tests). Settings are stored in a small SQLite database (`settings.db`, table `settings` with one `key`/`value` row per preference); an older `settings.conf` text file is imported once and renamed to `settings.conf.migrated`. The primer database is stored
  next to it in `primers.tsv` (tab-separated text, one line per primer) unless
  `GENECRAFT_PRIMER_DB` names another file.
- Integrated screenshot mode for automated UI checks (`--screenshot`).
- Resizable layout that adapts down to a compact toolbar and narrow sequence view.
- Easter egg: click the **GeneCraft** wordmark seven times.
