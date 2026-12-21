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

## Bundled demonstration data

Everything under `assets/samples/` and `assets/common_features.tsv` is generated, not hand-edited.
To change a demonstration file, edit `examples/gen_samples.rs` and regenerate:

```sh
cargo run --locked --example gen_samples
```

The generator uses fixed seeds, so its output is byte-for-byte reproducible. After regenerating,
update the SHA-256 checksums in `assets/SOURCES.toml` (for example with
`sha256sum assets/samples/**/*.dna`) and mention the change in `docs/development-provenance.md` if
new kinds of data are introduced. Do not add real-world sequences, published vectors or third-party
sample files unless their license clearly permits redistribution and they are recorded in
`assets/SOURCES.toml` with the accession, source and license.

## Adding an external asset

1. Confirm the license allows redistribution inside an MIT-licensed project and in binary builds.
2. Add the file under `assets/` (or `docs/`).
3. Add an entry to `assets/SOURCES.toml`: path, kind, origin, license, redistribution and SHA-256.
4. If a license requires attribution, add the notice to `THIRD_PARTY_LICENSES.md` and `NOTICE`.

## Pull requests

- Keep changes focused and describe what changed and why.
- Run `cargo test --locked` before submitting.
- Do not commit build output, `shots/` screenshots or editor files.
