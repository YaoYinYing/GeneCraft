# GeneCraft developer docs

Building, packaging, the source layout, continuous integration and releases, and the provenance
and clean-room policy. For installing and running the app see the [user manual](user-manual.md);
for every feature see [FEATURE.md](../FEATURE.md).

## Contents

- [Building from source](#building-from-source)
- [Packaging locally](#packaging-locally)
- [Project layout](#project-layout)
- [Development and releases](#development-and-releases)
- [Provenance and clean-room policy](#provenance-and-clean-room-policy)
- [Shift-left testing](#shift-left-testing)

## Building from source

You need a stable Rust toolchain (edition 2021) and the usual desktop build tools for your OS
(on Linux: X11 and OpenGL development libraries, e.g. `libx11-dev libxi-dev libgl1-mesa-dev
libxkbcommon-dev`).

```sh
cargo build --release --locked
./target/release/genecraft
```

Run the test suite with:

```sh
git submodule update --init --depth 1 third_party/biosamples
cargo test --locked
```

The tests read reference files from the biosamples collection (`third_party/biosamples`, a git
submodule); CI and the release workflow check out the same submodule before running the tests.

> The checked-in `.cargo/config.toml` redirects crates.io to the third-party `rsproxy.cn` mirror
> (`sparse+https://rsproxy.cn/index/`). It is an online mirror, not an offline cache, and there
> is no vendored copy of the dependencies: the first build downloads the pinned crates from
> that mirror. Delete the file to use crates.io directly — the CI and release workflows do that
> on their runners.

## Packaging locally

- **Debian package** (from a Linux machine): `cargo install cargo-deb && cargo deb`
  → `target/debian/genecraft_<version>_amd64.deb`.
- **macOS app / DMG**: the release workflow wraps the release binary in `GeneCraft.app` using
  `packaging/macos/Info.plist`, builds `AppIcon.icns` from `assets/genecraft-1024.png` with
  `iconutil`, and creates a drag-and-drop `.dmg` with `hdiutil`: the disk image holds
  `GeneCraft.app`, an `Applications` shortcut and the background artwork from
  `packaging/macos/dmg_background.svg`, rendered to `dmg_background.png` at the 660×420 window
  size and to `dmg_background@2x.png` at 1320×840 for Retina displays — Finder draws the base
  image 1 pixel per point, so it fits the window, and swaps in the @2x picture on high-DPI
  screens). A Finder AppleScript sets the window size, icon size and icon
  positions so the app sits on the left, Applications on the right, and a dashed
  *Drag to install* arrow points from one to the other.
- **Windows**: the release workflow ships the standalone `genecraft.exe` and a `.zip` with the
  README and license.

## Project layout

```text
src/
  main.rs            entry point, command-line options, window icon, --portal, --mcp and --check-update modes
  lib.rs             library crate root
  mcp.rs             MCP (Model Context Protocol) server on stdin/stdout: JSON-RPC 2.0 methods and the 18 document / bench-calculator tools
  json.rs            small JSON reader / writer used by the MCP server and other data files
  model.rs           documents, features, primers, history, undo snapshots
  io_dna.rs          SnapGene .dna reader/writer
  io_seq.rs          format dispatch (GenBank, EMBL, FASTA, UniProt, PIR, FASTQ, traces) plus CSV and GenBank/FASTA writers
  sequtil.rs         sequence helpers (reverse complement, translation, IUPAC, formatting)
  enzymes.rs         restriction enzymes and digest simulation
  cloning.rs         restriction cloning, PCR and Golden Gate logic
  homology.rs        Gibson / In-Fusion homology-arm assembly (linearization, overlaps, product)
  gateway.rs         Gateway BP / LR recombination (att site detection, cut-and-join, products)
  i18n.rs            interface translations (English, Japanese, Simplified Chinese)
  features_db.rs     built-in part library (assets/common_features.tsv) and detection
  samples.rs         file loading into documents (native .dna, GenBank, EMBL, FASTA, UniProt, PIR, FASTQ, traces)
  biosamples.rs      biosamples collection: discovery, listing, loading and test fixtures
  snapgene_sync.rs   SnapGene folder sync: manifest database, library copies, primer import
  cloning_svg.rs     cloning-process diagram model and SVG / PNG / PDF rendering
  test_fixtures.rs   shared test fixtures built from the biosamples collection
  trace.rs           SCF and ABI (ABIF) chromatogram parsers
  align.rs           substitution matrices, pairwise and multiple alignment
  orf.rs             open reading frame finder
  codon.rs           codon usage statistics
  revtrans.rs        reverse translation (back-translation): preferred-codon tables and document codon usage
  codon_opt.rs       codon optimization: synonymous swaps to remove restriction sites and homopolymer runs, CAI
  recipe.rs          bench reaction recipes: PCR master mix, ligation and agarose gel volumes, pmol/ng conversion
  probe.rs           DNA oligonucleotide probe Tm: Bolton–McCarthy/Baldino, guessmer and Wallace equations, hybridization and wash temperatures
  oligo.rs           oligonucleotide molecular mass, pmol per µg and resuspension volume
  media.rs           bench media (Appendix 2) scaled by volume and antibiotic working concentrations (Table A2-1)
  ladders.rs         DNA ladders for the agarose gel simulation: built-in 1 kb ladder and the user's my_ladders.json
  props.rs           sequence properties: base/amino-acid composition, MW, extinction, Tm, pI, charge
  crispr.rs          CRISPR guide design: PAM scanning on both strands, heuristic score, off-target count
  primer_db.rs       personal primer database: primers.tsv storage, search, binding sites on a sequence
  online.rs          online tools: NCBI BLAST URL API (submit, status, XML report), ColabFold MMseqs2 MSA server client (ticket, status, a3m), database search (UniProt REST, RCSB PDB search + GraphQL, Addgene pages), InterPro domain lookup (EBI InterPro API by UniProt accession), SWISS-MODEL links, NCBI/UniProt/RCSB/Addgene downloads
  phylo.rs           phylogeny: pairwise p-distance, Neighbor-Joining, Newick export and tree layout
  pssm.rs            position-specific scoring matrices (log-odds, information content) from an alignment
  settings.rs        user settings file and per-OS config/cache folders
  file_assoc.rs      file-format registration with the OS: Linux MIME package/desktop entry/mimeapps.list, macOS Info.plist, Windows registry
  reagents.rs        reagent catalog packages (schema, validation), provider selection, My Reagents, project snapshots
  rnafold.rs         RNA secondary structure prediction
  structure3d.rs     folding pipeline: dot-bracket → coarse-grained 3D model → PDB writer/parser
  assemble.rs        contig assembly (greedy overlap–layout–consensus) and read trimming (ignored heads/tails, low-confidence trim)
  upgrade.rs         self-upgrade: GitHub release check, asset choice, download and install plans
  portal.rs          team web portal HTTP server
  mutations.rs       feature-aware mutation detection (c. and p. labels against the annotated baseline)
  primer_design.rs   automatic primer design: Gibson/Golden Gate assembly primers, mutagenesis primers, in-silico validation
  protein_gel.rs     SDS-PAGE and native PAGE gel simulation
  protein_props.rs   local protein properties (ProtParam set: MW, pI, extinction, aliphatic index, GRAVY) and motif search
  report.rs          printable primer-design protocols as vector PDF and Word .docx
  xlsx.rs            primer order sheets in Excel .xlsx format driven by user-defined templates
  workspace.rs       experiment workspace project model (project.gcproj): documents, metadata, collections, results, presets, batches
  workflow.rs        workspace operations (document report, pairwise alignment) with validated parameters
  meta_import.rs     keyed CSV/XLSX metadata import preview and CSV export
  review.rs          sample review evidence: alignment, discrepancies, sample-sheet proposals
  ui/                egui desktop interface (views, dialogs, themes, SVG icons, actions)
    actions.rs       action handling: every state change requested by the UI goes through App::apply
    align_dialog.rs  pairwise (Needleman-Wunsch / Smith-Waterman) and centre-star multiple sequence alignment dialog
    analysis_dialogs.rs  analysis dialogs: ORF finder, codon usage table and the icon gallery
    app.rs           application shell: panels, menus, toolbar, project browser, view tabs and dialogs
    assemble_dialog.rs  contig assembly dialog: merge overlapping sequencing reads into consensus contigs
    biosamples_dialog.rs  Biosamples dialog: browse and open files of the biosamples collection, fetch it from GitHub
    cloning_dialogs.rs  cloning simulation dialogs: restriction cloning, PCR, Golden Gate assembly and gel setup
    crispr_dialog.rs CRISPR guide design dialog: PAM scanning on both strands, heuristic score, add guide as feature
    ctx_menu.rs      shared right-click context menus used by the map, sequence view, tables and project panels
    dialogs.rs       modal dialogs: state structs, shared modal helpers, feature/primer editors, common-feature detection
    files.rs         in-app file browser used for opening files and saving / exporting documents
    gateway_dialog.rs  Gateway cloning dialog: BP (donor vector + attB fragment) and LR (entry clone + destination vector) recombination
    homology_dialog.rs  Gibson Assembly / In-Fusion dialog: join a vector backbone and inserts that share short homology arms
    icons.rs         vector icons authored as SVG files (assets/icons/*.svg) and painted with egui shapes
    map_export.rs    off-screen map renderer (headless egui + software rasteriser) and PNG/JPEG/TIFF/BMP encoders
    map_export_dialog.rs  Export Map Image options dialog (format, image type, ppi, background, aspect ratio)
    map_view.rs      plasmid map view: circular and linear representations with features, enzymes, primers
    mod.rs           the GeneCraft desktop UI: application shell, views, dialogs and actions
    molview.rs       interactive 3D molecule viewer for folded RNA models
    online_dialog.rs online tools dialog: NCBI BLAST searches, SWISS-MODEL hand-off, NCBI/UniProt downloads
    order_dialog.rs  primer order sheet dialog: pick primers and export them into an .xlsx template
    os_dialog.rs     system (native) file dialogs (zenity/kdialog, osascript, PowerShell)
    portal_dialog.rs team web portal dialog: start/stop the built-in sharing server and show its address
    file_assoc_ui.rs Preferences → File associations page: one checkbox per format (tick registers, untick removes)
    prefs_dialog.rs  preferences dialog (Edit → Preferences…): appearance, language, panels, map and sequence options, primers, reagents, file associations, tour
    reagent_dialog.rs  Reagent Library dialog (Catalog, My Reagents, project snapshots) and Preferences → Reagents page
    primer_db_dialog.rs  Primer Database dialog: personal persistent primer library (primers.tsv) and sequence annotation
    primer_design_dialog.rs  Auto Primer Design dialog: assembly and mutagenesis primer protocols, reports and order export
    props_dialog.rs  Sequence Properties dialog: physico-chemical properties of DNA and protein sequences
    protein_tools_dialog.rs  Protein Tools dialog: local protein properties, motif search, SDS-PAGE / native PAGE simulation
    revtrans_dialog.rs  Reverse Translation (back-translation) dialog: preferred-codon tables or document codon usage, codon optimization
    recipe_dialog.rs Reaction Setup dialog: PCR master mix, ligation and agarose gel bench recipes
    probe_dialog.rs  Hybridization Calculator dialog: DNA probe Tm, hybridization and wash temperatures
    oligo_dialog.rs  Oligo Calculator dialog: molecular mass, pmol per µg, resuspension volume
    media_dialog.rs  Media & Antibiotics dialog: scaled E. coli media recipes and Table A2-1 antibiotics
    feature_db_dialog.rs  Common Feature Database dialog: browse the built-in features, add and remove your own (my_common_features.json)
    seq_view.rs      sequence view: bases, rulers, translations, restriction sites, feature and primer bands
    snapgene_sync_dialog.rs  SnapGene Sync dialog: scan a SnapGene folder, list new / changed / up-to-date files and import them
    tables.rs        tabular views: Enzymes, Features, Primers, History, Gel
    theme.rs         visual theme: colors (light / dark), fonts and egui style setup
    tour.rs          guided tour of the main GeneCraft window
    trace_view.rs    trace view: chromatogram of a Sanger sequencing read (SCF file) with called bases and quality bars
    upgrade_dialog.rs  upgrade dialog: check GitHub Releases, download and install a newer GeneCraft
    vector_export.rs vector export (SVG and PDF) of the map picture
    workspace_ui.rs  experiment workspace screen: chooser, documents, results, review, presets and the batch worker
assets/
  icons/             SVG interface icons
  fonts/             UI fonts (Lato, DejaVu, and the Droid Sans Fallback CJK fallback)
  matrices/          canonical published substitution matrices (BLOSUM62, PAM250, DNAFULL, NUC44)
  common_features.tsv  common-features library derived from two biosample plasmids
  SOURCES.toml       origin, license, redistribution status and SHA-256 of every external asset
  portal/            single-page web portal (HTML/CSS/JS)
  genecraft.svg      application icon (vector source)
  genecraft-256.png  application icon / README logo (rendered from the SVG)
  genecraft-1024.png large icon used to build AppIcon.icns for the macOS bundle
third_party/
  biosamples/        git submodule: the DNALinux/biosamples collection (sample files and test data)
  patinae/           git submodule: upstream reference for the molecule viewer
docs/
  user-manual.md          installing and running GeneCraft: command line, keyboard shortcuts
  development.md          this guide: building, packaging, layout, releases, provenance
  project-workspace.md    experiment workspace guide and the project.gcproj format contract
  interoperability.md     how the supported file formats and sequence sites are handled
  development-provenance.md  provenance of bundled resources and the clean-room policy in practice
packaging/           Linux desktop entry, macOS Info.plist and DMG background (SVG + PNG) used for release artifacts
tests/flows.rs       end-to-end tests of the action layer
tests/review_regressions.rs  regression tests from the independent code review
tests/workspace_flow.rs  headless end-to-end tests of the experiment workspace UI
NOTICE               copyright, trademark and third-party notice summary
THIRD_PARTY_LICENSES.md  licenses of bundled third-party components (fonts, crates, data tables)
CONTRIBUTING.md      how to contribute, including the clean-room development policy
FEATURE.md           every feature in detail
LESSONS.md           development lessons
.github/workflows/   CI and release workflows
```

## Development and releases

### Continuous integration

`.github/workflows/ci.yml` runs on every push to `main` and on pull requests. It runs the test
suite and builds the release binary on Ubuntu, macOS and Windows. The release workflow
(`.github/workflows/release.yml`) runs `cargo test --locked` in its own `test` job and the
`release` job depends on it, so a tag cannot publish binaries from a commit whose tests fail.
Both workflows first check out the `third_party/biosamples` submodule (shallow) because the test
fixtures open files of the collection:
`git submodule update --init --depth 1 third_party/biosamples`.

### Version tags and release channel

Releases are driven by git tags:

1. Set the new version in `Cargo.toml` (for example `1.3.1`) and update `Cargo.lock`
   (`cargo build` does this automatically). The app reads its version from `Cargo.toml`
   (`env!("CARGO_PKG_VERSION")`), so the About box, the window, `--version` and the
   self-upgrade check all report the same number as the release tag.
2. Commit the change and tag it: `git tag v1.3.1 && git push origin v1.3.1`.

Pushing a tag that starts with `v` runs `.github/workflows/release.yml`. The workflow checks that
the tag matches the `Cargo.toml` version, then builds and attaches:

| Artifact | Built on | Contents |
| --- | --- | --- |
| `genecraft_<version>_amd64.deb` | Ubuntu 22.04 | Debian package with desktop entry and application icon; built on Ubuntu 22.04 (glibc 2.35) so it installs on Debian 12/13 and Ubuntu 22.04 or newer |
| `genecraft-<tag>-windows-x64.zip` + `genecraft.exe` | Windows | Standalone executable |
| `genecraft-<tag>-macos-universal.dmg` | macOS | `GeneCraft.app` (arm64 + x86_64) with `AppIcon.icns` in a drag-and-drop disk image with background artwork and an Applications shortcut |

and publishes them to the GitHub **Releases** page. Tags without a suffix (`v1.3.0`) go to the
stable channel; tags with a pre-release suffix (`v1.4.0-rc.1`) are published as pre-releases, so
you can watch a release candidate before promoting it. The in-app self-upgrade reads the latest
non-prerelease release from this page.

`RELEASE_NOTES.md` holds the full history as one section per version ("GeneCraft X.Y.Z — what's
new"). The release workflow publishes only the newest section as the GitHub release body (from
the first heading to the next one), and the upgrade dialog cuts a stacked body to the release's
own section and renders it as headings, bullets and bold/code spans. Keep a new section short —
one or two lines per item — because the dialog shows it in a small "What's new" box.

## Provenance and clean-room policy

GeneCraft is developed clean-room: code, artwork, interface text and test data are written from
published scientific literature, public file-format specifications, independently generated test
data and appropriately licensed open-source references. No resources are extracted or copied from
proprietary applications, sample projects or resource bundles; every external asset is recorded
with its origin, license, redistribution status and checksum in `assets/SOURCES.toml`. The
standing policy is written down in [CONTRIBUTING.md](CONTRIBUTING.md), the format decisions are
described in [docs/interoperability.md](docs/interoperability.md) and the resource history in
[docs/development-provenance.md](docs/development-provenance.md).

- **Sample data** (`third_party/biosamples`): the DNALinux/biosamples reference collection,
  pinned as a git submodule (fork backup `YaoYinYing/biosamples`), MIT licensed. It is not
  vendored: GeneCraft opens its files at run time through **Actions → Biosamples…** and the tests
  read them as fixtures. No sample documents ship with the app.
- **Common-features library** (`assets/common_features.tsv`): 20 curated entries derived from the
  feature annotations of two plasmids of that collection (`genbank/pBAD30.gb` and
  `genbank/addgene-plasmid-11664-sequence-180430.gbk`); "Detect common features" finds them again
  in unannotated copies of those plasmids.
- **Substitution matrices** (`assets/matrices/`): canonical published scoring tables — BLOSUM62
  and PAM250 as distributed with NCBI BLAST (public-domain data), DNAFULL and NUC44 as standard
  EMBOSS DNA tables (factual data). Each file carries its source header.
- **Fonts** (`assets/fonts/`): DejaVu Sans / DejaVu Sans Mono (Bitstream Vera and Arev
  licenses), Lato (SIL Open Font License 1.1) and Droid Sans Fallback (Apache License 2.0);
  details in [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md).
- **Icons, logo, DMG background, portal page and interface translations**: original GeneCraft
  work, MIT licensed with the rest of the application.

## Shift-left testing

Tests are written next to the change that needs them, not after the fact: every bug fix and every
review finding lands with a regression test that fails on the code before the fix (for example
the five storage-model findings and the four follow-up findings of the experiment workspace are
pinned by `workspace::tests` and `tests/workspace_flow.rs`), model logic is tested without a
window (`cargo test --locked --lib`), interface flows are driven headlessly through the same
`WorkspaceUi` methods and actions the screen uses, and the whole suite runs before each push and
in CI on Linux and Windows. Document fixtures come from the biosamples submodule (`biosamples::fixture_doc`) or are assembled in
`src/test_fixtures.rs` from those sequences, so the tests exercise the real file readers on real
reference files. Lessons learned along the way are kept in [LESSONS.md](../LESSONS.md).
