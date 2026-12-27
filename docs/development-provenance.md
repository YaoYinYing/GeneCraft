# Development provenance

This document records where GeneCraft's bundled resources come from, what changed in version
1.10.0 and how the project keeps its provenance clean from here on.

## Summary (version 1.10.0 and later)

| Resource | Where | Origin | License |
| --- | --- | --- | --- |
| Sample documents (FASTA, GenBank, …) | `third_party/biosamples` (git submodule, not vendored) | DNALinux/biosamples reference collection; pinned as a submodule, fork backup `YaoYinYing/biosamples`; opened at run time and used by the tests | MIT |
| Common-features library (20 curated parts) | `assets/common_features.tsv` | Derived from the feature annotations of two plasmids of the biosamples collection (`genbank/pBAD30.gb`, `genbank/addgene-plasmid-11664-sequence-180430.gbk`) | MIT (derived) |
| Substitution matrices | `assets/matrices/` | Canonical published scoring tables: BLOSUM62 and PAM250 (NCBI BLAST distribution, public-domain data); DNAFULL and NUC44 (standard EMBOSS DNA tables, factual data). Headers in each file name the source. | published scientific data |
| Fonts | `assets/fonts/` | DejaVu Sans / DejaVu Sans Mono, Lato, Droid Sans Fallback | DejaVu Fonts License, SIL OFL 1.1, Apache-2.0 |
| Icons, logo, DMG background, portal page, interface translations | `assets/icons/`, `assets/genecraft*`, `packaging/`, `assets/portal/`, `src/i18n.rs` | Original GeneCraft work | MIT (original work) |

Every file under `assets/` is listed in `assets/SOURCES.toml` with its origin, license,
redistribution status and SHA-256 checksum. `THIRD_PARTY_LICENSES.md` and `NOTICE` carry the
corresponding notices.

## Update: no bundled sample files — samples come from the biosamples collection

GeneCraft no longer ships bundled sample documents. The 27 synthetic demonstration files, their
generator (`examples/gen_samples.rs`) and the "Sample Projects" browser were removed:

- **Samples at run time.** Documents are opened from the user's own files, from the pinned
  `third_party/biosamples` git submodule (the fork `YaoYinYing/biosamples`, a backup of
  `DNALinux/biosamples`, MIT) through **Actions → Biosamples…**, or migrated from a SnapGene
  data folder through **Actions → SnapGene Sync…**. The collection is not vendored: the
  submodule pins the commit, and the dialog can also shallow-clone the collection from GitHub
  into the user's config folder.
- **Common-features library.** `assets/common_features.tsv` is now curated from the feature
  annotations of two plasmids of the collection: `genbank/pBAD30.gb` (araC, araC and araBAD
  promoters, rrnB T1/T2 terminator, AmpR bla, P15A and M13 origins) and
  `genbank/addgene-plasmid-11664-sequence-180430.gbk` (CMV promoter and enhancer, DsRed-Express,
  cat promoter, CmR, WPRE, ColE1 ori, AmpR, AmpR promoter, HIV-1 5' LTR, Psi, RRE, cPPT/CTS) —
  20 entries in total. "Detect common features" finds them again in an unannotated copy of
  either plasmid.
- **Tests.** The unit tests and the end-to-end flows open files from the submodule through
  `biosamples::fixture_doc` (for example `genbank/pBAD30.gb` and the addgene plasmid) and build
  purpose-made constructs in `src/test_fixtures.rs` from those sequences: a restriction-cloning
  pair, a Golden Gate acceptor and insert, Gateway donor / destination / attB-PCR documents, a
  mutagenesis plasmid, SCF reads, and alignment homologs. The other readers are tested on files
  of the collection itself: EMBL (`embl/`), SnapGene (`snapgene/`), ABI traces (`abi/`), UniProt
  (`uniprot/`), PIR (`pir/`), FASTQ (`fastq/`) and the protein records `fasta/NC_005816.faa` and
  `genbank/protein_refseq.gb`. CI and the release workflow check out the submodule before running
  the tests:
  `git submodule update --init --depth 1 third_party/biosamples`.

## What changed in 1.10.0

An internal legal-risk review of the project (issue tracker: "resource provenance") identified
that releases up to and including 1.9.1 bundled demonstration files, scoring-matrix files and a
feature table that had been taken from an installed proprietary application's sample project and
resource bundle. That material has been removed completely and replaced:

- **Demonstration samples.** The 27 bundled files (sample plasmids, PCR and cloning constructs,
  reporter genes, vectors, Sanger traces, Gateway vectors and the attB PCR product) were replaced
  by synthetic, independently generated files with new names and folder layout. Every base of
  every sequence, every feature annotation, every primer, every chromatogram and the GenBank file
  is produced by `examples/gen_samples.rs` from fixed seeds. The constructs use GeneCraft's own
  `GC` part set (synthetic origin of replication, promoters, terminators, marker, reporter genes
  RepA–RepE, primer sites, tag, stuffer cassette, linkers) and published Gateway attachment-site
  sequences; the reporter proteins and the marker protein were authored for this project.
- **Part library.** `assets/common_features.tsv` was replaced by the synthetic `GC` part set used
  by the generated samples, so "Detect common features" works on the bundled demonstrations
  without shipping any third-party feature collection.
- **Substitution matrices.** The four matrix files were re-entered from their canonical published
  sources with provenance headers (`blosum62.txt`, `pam250.txt` from the NCBI BLAST tables;
  `dnafull.txt`, `nuc44.txt` from the standard EMBOSS tables).
- **Documentation and notices.** README wording that described resources or interface text as
  derived from the other application was removed. `NOTICE`, `THIRD_PARTY_LICENSES.md`,
  `CONTRIBUTING.md` (clean-room development policy), `docs/interoperability.md`, this document and
  `assets/SOURCES.toml` were added.
- **Version.** The release that carries the remediation is 1.10.0 (`v1.10.0`). The MIT license of
  GeneCraft's own work, the open-source development model and `.dna` read/write interoperability
  are unchanged.

### Earlier history and releases

Releases up to 1.9.1, their attached artifacts and the earlier git history contained the removed
resources. Before cleanup, a full local backup of the repository (history, tags and notes) was
made outside the working tree for audit purposes. The public repository was then reset to a
single commit carrying the 1.10.0 state with the `v1.10.0` tag as its only tag and release, and
the earlier GitHub Actions runs were deleted. The old bundled files are therefore not part of the
public repository or any current release. If you obtained an older copy (clone, fork or downloaded
artifact), do not redistribute its `assets/samples/`, `assets/common_features.tsv` or
`assets/matrices/` files; use a 1.10.0 or later copy instead.

## Checksums, the part library and the biosamples submodule

There is no bundled sample data to regenerate. `assets/common_features.tsv` is a static asset:
when it changes, refresh its size and SHA-256 in `assets/SOURCES.toml`. The test-suite needs the
biosamples collection checked out:

```sh
git submodule update --init --depth 1 third_party/biosamples
cargo test --locked
```

To verify the registered assets against their recorded checksums:

```sh
# Linux: compare every sha256 in SOURCES.toml with the file on disk
python3 - <<'PY'
import hashlib, tomllib, pathlib
root = pathlib.Path('.')
data = tomllib.loads((root / 'assets/SOURCES.toml').read_text())
bad = 0
for path, meta in data['assets'].items():
    digest = hashlib.sha256((root / path).read_bytes()).hexdigest()
    if digest != meta['sha256']:
        print('MISMATCH', path)
        bad += 1
print('checked', len(data['assets']), 'assets,', bad, 'mismatches')
PY
```

## Policy going forward

All future contributions follow the clean-room policy in `CONTRIBUTING.md`: use published
scientific literature, public specifications, independently generated test data and appropriately
licensed open-source references; never decompile, disassemble or extract resources from
proprietary applications; never reproduce proprietary source code, artwork, localisation strings,
sample projects, documentation or distinctive interface designs; record origin, license,
redistribution status and checksum of every external asset in `assets/SOURCES.toml`; and document
interoperability decisions in `docs/interoperability.md`.
