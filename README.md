<p align="center">
  <img src="assets/genecraft-256.png" width="112" alt="GeneCraft logo">
</p>

<h1 align="center">GeneCraft</h1>

GeneCraft is a native, cross-platform DNA analysis and cloning workbench written in Rust.
It opens SnapGene `.dna`, GenBank, EMBL, FASTA, UniProt, PIR and FASTQ files and SCF/ABI sequencing
traces, draws plasmid maps and annotated
sequences, simulates cloning experiments, runs sequence analyses (alignment, ORF finding, codon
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
  <a href="FEATURE.md"><img src="https://github.com/YaoYinYing/GeneCraft/releases/download/documents/ws_documents.png" alt="The GeneCraft experiment workspace" width="720"></a>
</p>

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
