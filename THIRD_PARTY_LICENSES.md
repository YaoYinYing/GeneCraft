# Third-party licenses and notices

GeneCraft's own code, documentation, artwork and interface translations are MIT licensed (see
`LICENSE`). The components below are bundled with, or required to build, GeneCraft. GeneCraft
ships no sample documents: sample data is opened at run time from the DNALinux/biosamples
collection, pinned as the git submodule `third_party/biosamples` (MIT License, Copyright (c)
2026 DNALinux; fork backup `YaoYinYing/biosamples`). The part library
`assets/common_features.tsv` is derived from the feature annotations of two plasmids of that
collection (`genbank/pBAD30.gb`, `genbank/addgene-plasmid-11664-sequence-180430.gbk`). The icons,
the logo, the DMG background and the team-portal page are original GeneCraft work (see
`assets/SOURCES.toml`).

## Bundled fonts (`assets/fonts/`)

| Files | License | Copyright |
| --- | --- | --- |
| `DejaVuSans.ttf`, `DejaVuSans-Bold.ttf`, `DejaVuSansMono.ttf`, `DejaVuSansMono-Bold.ttf` | DejaVu Fonts License (Bitstream Vera Fonts Copyright + Arev Fonts Copyright; permissive, permits redistribution and modification) | © 2003 Bitstream, Inc.; changes © Tavmjong Bah; Arev portion © 2004 Tavmjong Bah |
| `Lato-Regular.ttf`, `Lato-Bold.ttf`, `Lato-Italic.ttf` | SIL Open Font License, Version 1.1 | © 2010–2014 Łukasz Dziedzic (tyPoland Lukasz Dziedzic) |
| `DroidSansFallback.ttf` | Apache License, Version 2.0 | © Google Inc. |

The DejaVu Fonts License permits use, copying, modification and redistribution provided the
copyright notice and license are retained; the fonts are provided "as is" without warranty. The
SIL Open Font License 1.1 permits use, study, modification and redistribution (including bundling
with software) provided the font is not sold by itself and the copyright notice and license
accompany it; the full text is available at <https://openfontlicense.org>. The Apache License 2.0
permits use and redistribution provided the license and notices are retained; its full text is
available at <https://www.apache.org/licenses/LICENSE-2.0>.

## Published data tables (`assets/matrices/`)

These files contain scoring values from the scientific literature; the values are factual data.
Each file carries a header naming its source.

| File | Origin |
| --- | --- |
| `blosum62.txt` | BLOSUM62 substitution scores, Henikoff & Henikoff (1992), *Proc. Natl. Acad. Sci. USA* 89:10915, in the table layout distributed with NCBI BLAST (public-domain data) |
| `pam250.txt` | PAM250 substitution scores, Dayhoff, Schwartz & Orcutt (1978), *Atlas of Protein Sequence and Structure* 5:345, in the table layout distributed with NCBI BLAST (public-domain data) |
| `dnafull.txt` | DNAFULL (EDNAFULL) nucleotide scoring table, the standard EMBOSS table (Rice, Longden & Bleasby 2000, *Trends Genet.* 16:276) |
| `nuc44.txt` | NUC44 (NUC4.4) nucleotide scoring table, the standard NCBI/EMBOSS-compatible table (Rice, Longden & Bleasby 2000, *Trends Genet.* 16:276) |

## Reagent catalog data (`assets/reagents/`)

The reagent library ships 18 data-only manufacturer catalog packages (`assets/reagents/<provider-id>/package.json`)
and their index (`assets/reagents/index.json`). They are not third-party software: each package
holds independently compiled factual identifiers (product names, catalog numbers, package sizes,
reported specifications) and original GeneCraft descriptions, compiled from the official product
pages cited inside the package. No vendor marketing text, manuals, images or logos are bundled,
and no vendor calculator code is used. The complete per-manufacturer list of products, source
document URLs, retrieval dates, document revisions, fields supported, redistribution basis,
limitations and recorded gaps is in [`docs/reagent-sources.md`](docs/reagent-sources.md); the
format and the provenance policy are described in [`docs/reagent-library.md`](docs/reagent-library.md).
Per-file sizes and SHA-256 checksums are recorded in `assets/SOURCES.toml`.

Manufacturer and product names (for example NEB, Q5, Thermo Fisher Scientific, Invitrogen,
Platinum, Takara, PrimeSTAR, Promega, GoTaq, Bio-Rad, iProof, SsoAdvanced, Zymo Research, IDT,
QIAGEN, Roche, LightCycler, Merck, Sigma-Aldrich, Jena Bioscience, Solis BioDyne, FIREPol, EURx,
Vazyme, Phanta, TransGen, TOYOBO, KOD, Yeasen, Bioneer, AccuPower) are trademarks of their
respective owners and are used only to identify the catalog products they designate. GeneCraft is
not affiliated with, sponsored by or endorsed by any of these manufacturers.

## Rust crates

Direct dependencies (pinned exact versions in `Cargo.toml`):

| Crate | Version | License |
| --- | --- | --- |
| `eframe` | 0.31.1 | MIT OR Apache-2.0 |
| `egui` | 0.31.1 | MIT OR Apache-2.0 |
| `image` | 0.25.10 | MIT OR Apache-2.0 |
| `ab_glyph` | 0.2.32 | Apache-2.0 |
| `flate2` | 1.1.10 | MIT OR Apache-2.0 |
| `crc32fast` | 1.5.4 | MIT OR Apache-2.0 |
| `quick-xml` | 0.41.0 | MIT |

Transitive dependencies are pinned in `Cargo.lock`. Their copyright notices and licenses (MIT,
Apache-2.0, BSD-2-Clause, BSD-3-Clause, ISC, Zlib, BSL-1.0, MPL-2.0, Unicode-3.0, CC0-1.0 and
similar permissive licenses, as declared in each crate's metadata on crates.io) apply to those
crates; they are not vendored into this repository. Build with `cargo deny` or `cargo about` if you
need a full machine-readable bill of materials for a binary distribution.
