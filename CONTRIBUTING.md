# Contributing to GeneCraft

Contributions are welcome: bug reports, fixes, new analysis tools, translations and
documentation. This file explains how to build and test GeneCraft and the clean-room development
policy every contribution must follow.

## Clean-room development policy

GeneCraft is an independent project. To keep it that way, all work on the repository follows this
standing rule:

1. **Use legitimate sources only.** Implement features from published scientific literature,
   public file-format specifications, independently generated test data and appropriately
   licensed open-source references.
2. **Do not extract from proprietary software.** Do not decompile, disassemble or extract
   resources (sample files, templates, artwork, text, data tables) from proprietary applications
   or their installation bundles.
3. **Do not reproduce proprietary material.** Do not copy proprietary source code, artwork,
   interface localisation strings, sample projects, documentation or distinctive user-interface
   designs. Write original code, original assets and original translations.
4. **Record provenance.** Every external asset you add (data file, font, image, test sequence,
   table) must be listed in `assets/SOURCES.toml` with its origin (URL, publication or generator),
   license, redistribution status and SHA-256 checksum. If you cannot state a license that permits
   redistribution, do not commit the file.
5. **Document interoperability decisions.** When behaviour is chosen to interoperate with another
   tool's file format or conventions, describe the public specification or observation it is based
   on in `docs/interoperability.md` and keep the implementation independent of that tool.

By opening a pull request you confirm that your contribution was produced under this policy and
can be released under the project's MIT License.

## Building and testing

The project is a plain Cargo package in this directory:

```sh
cargo build --locked
cargo test --locked          # unit tests, end-to-end flows, regression tests
cargo build --release --locked
cargo run --locked -- --screenshot shots/window.png
```

The dependencies in `Cargo.toml` are pinned to exact versions and `Cargo.lock` is committed, so
`--locked` builds always resolve the same versions; CI and the release workflow run
`cargo test --locked`. Please keep it that way and add tests for new behaviour.

## Test data and the biosamples collection

GeneCraft ships no bundled sample documents. The tests open real files from the
[DNALinux/biosamples](https://github.com/DNALinux/biosamples) reference collection, pinned as the
git submodule `third_party/biosamples` (the fork `YaoYinYing/biosamples` is the backup
remote). Check it out before running the tests; CI and the release workflow do the same step:

```sh
git submodule update --init --depth 1 third_party/biosamples
cargo test --locked
```

The shared fixtures live in `src/test_fixtures.rs` and `src/biosamples.rs` (`fixture_doc`,
`fixture_path`, `fixture_bytes`): unit tests and `tests/flows.rs` open `genbank/pBAD30.gb` and
`genbank/addgene-plasmid-11664-sequence-180430.gbk` (or FASTA files of the collection) and build
purpose-made constructs — a Golden Gate acceptor/insert, a Gateway donor, destination and attB
product, a restriction-cloning pair, SCF reads — from those sequences plus deterministic filler.
For SCF bytes, project folders and small FASTA/GenBank snippets prefer writing them inside the
test (`test_fixtures::scf_bytes`, `DnaDoc::new`).

`assets/common_features.tsv` is a static asset curated from the feature annotations of those two
biosample plasmids (20 entries; see `assets/SOURCES.toml` for the exact origin). When you change
it, update its size and SHA-256 in `assets/SOURCES.toml` and mention the change in
`docs/development-provenance.md`. Do not add real-world sequences, published vectors or
third-party sample files unless their license clearly permits redistribution and they are
recorded in `assets/SOURCES.toml` with the accession, source and license.

## Adding an external asset

1. Confirm the license allows redistribution inside an MIT-licensed project and in binary builds.
2. Add the file under `assets/` (or `docs/`).
3. Add an entry to `assets/SOURCES.toml`: path, kind, origin, license, redistribution and SHA-256.
4. If a license requires attribution, add the notice to `THIRD_PARTY_LICENSES.md` and `NOTICE`.

## Pull requests

- Keep changes focused and describe what changed and why.
- Run `cargo test --locked` before submitting.
- Do not commit build output, `shots/` screenshots or editor files.
