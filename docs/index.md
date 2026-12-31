# GeneCraft

**GeneCraft is a native, cross-platform DNA analysis and cloning workbench written in Rust.**

It opens SnapGene `.dna`, GenBank, EMBL, FASTA, UniProt, PIR and FASTQ files and SCF/ABI sequencing
traces, draws plasmid maps and annotated
sequences, simulates cloning experiments, runs sequence analyses, keeps a local experiment
workspace with projects, batch review and result provenance, keeps a personal primer database,
can upgrade itself from GitHub Releases and can share a folder of sequence files with
collaborators through a built-in team web portal.

<p align="center">
  <img src="https://github.com/YaoYinYing/GeneCraft/releases/download/documents/ws_documents.png" alt="The GeneCraft experiment workspace" width="720">
</p>

The desktop interface is built with `eframe`/`egui` and renders with OpenGL, so one code base
produces Linux, macOS and Windows builds with no runtime dependencies. GeneCraft is an
independent project, not affiliated with or endorsed by SnapGene or Dotmatics; all bundled data
is original or canonical published data.

## Intro & features

- **[Features](features.md)** — every feature in detail, sorted into sections with a content
  menu: experiment workspace, views, file formats, editing and annotation, cloning and analysis
  tools, team web portal, interface.
- **Experiment workspace** — **File ▸ Experiment Workspace…** opens a local project folder with
  documents (linked or copied), folders, metadata, saved collections, durable results with
  provenance and freshness, sample review with linked evidence, and versioned presets that run as
  background batches. See the [workspace and project format](project-workspace.md) guide.
- **Views** — circular and linear plasmid maps, colour-coded sequence view, enzyme and feature
  cards, primer table, history graph, gel simulation and SCF chromatogram viewer.
- **Cloning and analysis** — restriction, PCR, Golden Gate, Gibson and Gateway cloning; automatic
  primer design; alignments, Neighbor-Joining trees and PSSMs with ColabFold MSA search, ORF finding, codon usage, reverse translation with codon optimization,
  PCR master mix and ligation bench recipes, sequence and protein
  properties, CRISPR guide design, contig assembly, RNA folding with a 3D molecule viewer, and
  PDF / Word protocol reports.

<p align="center">
  <img src="https://github.com/YaoYinYing/GeneCraft/releases/download/documents/ws_results.png" alt="Results — freshness, provenance and review" width="720">
</p>

## User manual

- [User manual](user-manual.md) — installing and starting GeneCraft, command line options,
  keyboard shortcuts and where settings are kept.
- [Experiment workspace and project format](project-workspace.md) — the workspace workflow and the
  `project.gcproj` format contract.
- [Reagent library](reagent-library.md) — manufacturer catalog packages, My Reagents, project
  reagent snapshots and the future Tm integration contract.
- [Reagent catalog sources](reagent-sources.md) — official product pages, retrieval dates,
  redistribution basis and coverage gaps of the bundled reagent catalogs.
- [Release notes](../RELEASE_NOTES.md) — what changed in each version.

## Developer docs

- [Developer docs](development.md) — building from source, packaging, project layout, continuous
  integration, version tags and releases, provenance and clean-room policy, shift-left testing.
- [Interoperability notes](interoperability.md) — how the supported file formats and sequence
  sites are handled.
- [Development provenance](development-provenance.md) — provenance of bundled resources and the
  clean-room policy in practice.
- [Development lessons](lessons.md) — lessons learned while building GeneCraft.

## Quick start

Prebuilt packages are attached to every
[GitHub Release](https://github.com/YaoYinYing/GeneCraft/releases): a `.deb` package for
Debian/Ubuntu, a universal `.dmg` for macOS (Apple silicon and Intel) and an `.exe` for Windows.

```sh
cargo build --release --locked
./target/release/genecraft
```

Run the test suite with `cargo test --locked`. Source code, issues and release packages live at
[github.com/YaoYinYing/GeneCraft](https://github.com/YaoYinYing/GeneCraft).
GeneCraft is released under the [MIT License](https://github.com/YaoYinYing/GeneCraft/blob/main/LICENSE).
