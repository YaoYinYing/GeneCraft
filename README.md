<p align="center">
  <img src="assets/genecraft-256.png" width="112" alt="GeneCraft logo">
</p>

<h1 align="center">GeneCraft</h1>

GeneCraft is a native, cross-platform DNA analysis and cloning workbench written in Rust.
It opens SnapGene `.dna`, GenBank, EMBL, FASTA, UniProt, PIR and FASTQ files and SCF/ABI sequencing
traces, draws plasmid maps and annotated
sequences, simulates cloning experiments, runs sequence analyses (alignment, Neighbor-Joining trees and PSSMs with ColabFold MSA search, ORF finding, codon
usage and optimization, sequence properties, CRISPR guide design, contig assembly, RNA secondary structure folding
with a 3D molecule viewer), keeps a local experiment workspace with projects, batch review and
result provenance, keeps a personal primer database, browses a built-in reagent library of 18
manufacturer catalogs with a personal list of lab reagents and per-project reagent snapshots, can
upgrade itself from GitHub Releases and
can share a folder of sequence files with collaborators through a built-in team web portal.

The desktop interface is built with [`eframe`/`egui`](https://github.com/emilk/egui) and renders
with OpenGL, so one code base produces Linux, macOS and Windows builds with no runtime
dependencies.

<p align="center">
  <a href="FEATURE.md"><img src="https://github.com/YaoYinYing/GeneCraft/releases/download/documents/feature_plasmid_map.png" alt="GeneCraft plasmid map of pFA6-kanMX4 with annotated features, restriction sites and the description panel" width="820"></a>
</p>

### Highlights

| | |
| :---: | :---: |
| <img src="https://github.com/YaoYinYing/GeneCraft/releases/download/documents/feature_codon_optimization.png" width="430" alt="Reverse Translate with codon optimization"><br>**Codon optimization** — back-translate a protein with the codon table of your choice and swap synonymous codons to remove restriction sites and homopolymer runs while keeping the protein identical (here: 7 swaps, 4 → 0 restriction sites, 98 % preferred codons). | <img src="https://github.com/YaoYinYing/GeneCraft/releases/download/documents/feature_primer_design.png" width="430" alt="Auto Primer Design for a two-change mutagenesis batch"><br>**Auto Primer Design** — a batch of protein changes becomes the fewest primer pairs (proximal changes merged into one reaction), each validated in silico, with PCR programmes, a workflow and PDF / Word / SVG reports with a cloning-process diagram. |
| <img src="https://github.com/YaoYinYing/GeneCraft/releases/download/documents/feature_trace_viewer.png" width="430" alt="Sanger sequencing trace viewer"><br>**Sanger trace viewer** — `.ab1` / `.scf` chromatograms with called bases over their peaks, confidence bars on a high-contrast green → red scale, a hover read-out and selection. | <img src="https://github.com/YaoYinYing/GeneCraft/releases/download/documents/feature_rna_structure.png" width="430" alt="RNA secondary structure folding"><br>**RNA secondary structure** — folding with an arc diagram and dot-bracket layout; one click builds a 3D model. |
| <img src="https://github.com/YaoYinYing/GeneCraft/releases/download/documents/feature_molecule_viewer.png" width="430" alt="3D molecule viewer"><br>**Molecule viewer** — the folded RNA as a 3D coarse-grained model (stick or sphere style, base or element colouring) to rotate, zoom and export as PDB. | <img src="https://github.com/YaoYinYing/GeneCraft/releases/download/documents/feature_protein_gel.png" width="430" alt="Protein tools with a simulated SDS-PAGE gel"><br>**Protein tools** — local protein properties, motif search and simulated SDS-PAGE / native PAGE gels with ladders. |
| <img src="https://github.com/YaoYinYing/GeneCraft/releases/download/documents/feature_reagent_library.png" width="430" alt="Reagent Library with a catalog product"><br>**Reagent library** — 18 manufacturer catalogs with cited sources, My Reagents and per-project snapshots. | <img src="https://github.com/YaoYinYing/GeneCraft/releases/download/documents/ws_documents.png" width="430" alt="The GeneCraft experiment workspace"><br>**Experiment workspace** — projects, batch runs, review and result provenance. |

> GeneCraft is an independent project. It is not affiliated with, or endorsed by, SnapGene or
> Dotmatics. All bundled data is original or canonical published data — see the
> [developer docs](docs/development.md#provenance-and-clean-room-policy) and
> [Acknowledgements](#acknowledgements).

## Documentation

This README is only a short introduction. Everything else lives in its own document:

| Document | What is inside |
| --- | --- |
| [FEATURE.md](FEATURE.md) | Every feature in detail, sorted into sections with a content menu: experiment workspace, views, file formats, editing and annotation, cloning and analysis tools, team web portal, interface |
| [User manual](docs/user-manual.md) | Installing and starting the app, command line options, keyboard shortcuts, where settings are kept |
| [MCP server](docs/mcp.md) | Running GeneCraft as a Model Context Protocol server (`genecraft --mcp`) so AI agents can open sequence files and call the analyses and bench calculators (18 tools) |
| [Developer docs](docs/development.md) | Building from source, packaging, project layout, continuous integration, version tags and releases, provenance and clean-room policy, shift-left testing |
| [Experiment workspace and project format](docs/project-workspace.md) | Workspace workflow and the `project.gcproj` format contract |
| [Reagent library](docs/reagent-library.md) | Manufacturer catalog packages (18 data-only providers), My Reagents, project reagent snapshots, package and snapshot formats, the future Tm integration contract |
| [Reagent catalog sources](docs/reagent-sources.md) | Every bundled reagent product, its official source page, retrieval date, fields supported, redistribution basis, limitations and coverage gaps (generated from the registry) |
| [Interoperability notes](docs/interoperability.md) | How the supported formats and sequence sites are handled |
| [Development provenance](docs/development-provenance.md) | Provenance of bundled resources and the clean-room policy in practice |
| [Development lessons](LESSONS.md) | Lessons learned while building GeneCraft |
| [Release notes](RELEASE_NOTES.md) | What changed in each version |
| [Contributing](CONTRIBUTING.md) | How to contribute, including the clean-room policy |

## Quick start

Prebuilt packages are attached to every [GitHub Release](../../releases): a `.deb` package for
Debian/Ubuntu, a universal `.dmg` for macOS (Apple silicon and Intel) and an `.exe` for Windows.

```sh
cargo build --release --locked
./target/release/genecraft
```

Run the test suite with `cargo test --locked`. Build prerequisites, packaging and the release
process are described in the [developer docs](docs/development.md).

## Acknowledgements

- The molecule viewer's command-driven workflow is inspired by
  [patinae](https://github.com/zmactep/patinae); GeneCraft's viewer is an independent, lightweight
  implementation drawn with egui shapes and shares no code with it.
- The Japanese and Simplified Chinese interface — and any Chinese/Japanese text in documents —
  uses [Droid Sans Fallback](https://android.googlesource.com/platform/frameworks/base/+/master/data/fonts/DroidSansFallbackFull.ttf)
  (`assets/fonts/DroidSansFallback.ttf`), digitized data © Google, licensed under the Apache
  License 2.0.
- Thanks to the `egui`/`eframe`, `winit`, `image` and `quick-xml` maintainers.
- SnapGene is a trademark of Dotmatics or its affiliates; Gateway is a trademark of Thermo Fisher
  Scientific. GeneCraft is an independent project and is not affiliated with or endorsed by those
  owners; their names are used only to describe file formats and cloning methods that GeneCraft
  interoperates with.

## License

GeneCraft is released under the [MIT License](LICENSE). Copyright, trademark and third-party notices are in [NOTICE](NOTICE) and [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md).
