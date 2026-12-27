# Interoperability notes

GeneCraft reads and writes several file formats that other molecular-biology tools also use. This
document records what each interoperability decision is based on. All implementations are original
Rust code written from public specifications, published scientific literature and community
documentation; no code or resources were taken from another application (see
[`CONTRIBUTING.md`](../CONTRIBUTING.md) and [`development-provenance.md`](development-provenance.md)).

## Native `.dna` documents (SnapGene-compatible format)

- **What it is.** A binary container of tagged blocks (a 1-byte block type, a 4-byte big-endian
  length and the payload). The block types GeneCraft interprets are 0x00 (topology flags and DNA
  sequence), 0x05 (primers, XML), 0x06 (notes, XML), 0x09 (file header) and 0x0A (features, XML).
  The XML element and attribute names (`Features`, `Feature`, `Segment`, `Q`, `Primers`, `Primer`,
  `BindingSite`, `Notes`, ...) and the range notation (`a-b`, `join(...)`, `complement(...)`) are
  part of the format definition. The header block starts with the ASCII bytes `SnapGene`, which
  other tools test for when detecting the format; it identifies the file format, not the origin
  of the document.
- **Basis.** The format has been publicly described and implemented by community projects (for
  example Biopython's `Bio.SeqIO.SnapGeneIO` reader/writer, which established the precedent for
  third-party `.dna` interoperability tools) and is documented in public format notes and the
  observed structure of files exchanged between laboratories. GeneCraft's reader and writer
  (`src/io_dna.rs`) were written from that public description.
- **Uninterpreted blocks.** Blocks GeneCraft does not model (enzyme caches, per-base metadata,
  sticky-end descriptions and similar) are kept verbatim while the sequence is unchanged and
  written back in their original order, so saving an untouched document does not discard data
  that other readers may use. After a sequence edit the coordinate-bearing blocks are stale and
  are dropped.
- **Compatibility choices.** Features and primers annotated by GeneCraft are written with the
  standard XML elements so other readers see them; a stored CDS translation, `codon_start`,
  `transl_table`, notes and reference-sequence attribute (used for GeneCraft's mutation labels)
  are ordinary qualifiers.

## GenBank, EMBL, FASTA, UniProt, PIR and FASTQ

- GenBank flat files follow the public INSDC feature-table specification (LOCUS, DEFINITION,
  FEATURES with location operators `complement`, `join`, qualifiers such as `/gene`, `/product`,
  `/note`, `/translation`, and the ORIGIN block). A LOCUS line that counts `aa` instead of `bp`
  marks a protein record: its sequence is kept as amino acids.
- EMBL flat files follow the public EMBL/ENA layout (ID, DE, OS, AC, FT features, SQ sequence
  block). The `FT` feature lines use the same columns as a GenBank feature table, so `FT   ` is
  replaced by five spaces and the shared feature parser reads their locations (`complement`,
  `join`, `<`/`>` partial ends, `a^b` between-base points) and qualifiers; `PRT` in the ID line
  marks a protein record.
- FASTA follows the universal `>name` / sequence convention. A FASTA record that contains
  amino-acid-only letters (E, F, I, L, P, Q, …) or has an `.faa` name is kept as a protein
  document (for alignment and protein tools).
- UniProtKB `.txt` flat files are read as protein documents: the entry name and accession come
  from `ID`/`AC`, the `RecName: Full=` name and `OS` organism fill the description, and the
  sequence after `SQ   SEQUENCE` is kept as amino acids.
- PIR records (`>P1;`/`>F1;` protein, `>DL;`/`>DC;` DNA, `>RL;`/`>RC;` RNA) are read from their
  first record; the type code sets the molecule kind and `DC`/`RC` are circular.
- FASTQ reads (`.fastq`, `.fq`) load the first record's sequence lines up to the `+` separator;
  the quality line is not loaded.
- GenBank, EMBL, FASTA, UniProt, PIR and FASTQ files are treated as imports: GeneCraft never
  overwrites them in place. Saving asks for a new `.dna` file.

## SCF and ABI chromatograms

- The SCF trace format (`.scf`, versions 2.x and 3.0) is a public specification: a 128-byte
  big-endian header, four planar 16-bit sample channels (A, C, G, T; optionally delta-encoded),
  and base calls stored either as 12-byte records (peak, probability, base) or as parallel peak
  and letter tables. GeneCraft's parser (`src/trace.rs`) accepts both layouts and both channel
  encodings (it picks the decoding that agrees best with the called bases at the peaks).
- ABI chromatograms (ABIF, `.ab1`/`.fsa`) follow the public ABIF layout: a 128-byte header with
  a `tdir` root directory entry, then 28-byte directory entries (tag name, number, element type
  and size, count, data size, data offset); values of four bytes or fewer are stored inline in
  the entry. GeneCraft's parser (`src/trace.rs`) reads the called bases `PBAS(1)`, their peaks
  `PLOC(1)`, Phred scores `PCON(1)` (falling back to peak height when a run stores only zeros),
  the four channels `DATA(9..12)` and the dye order `FWO_(1)` (`GATC`: channel 0 is G, 1 A, 2 T,
  3 C). Without `FWO_` the channel-to-base mapping is the one that agrees best with the called
  bases; ambiguous IUPAC calls become `N` and traces without base calls (such as fragment-analysis
  `.fsa` files) are refused with a message.
- GeneCraft ships no sample traces. The `.scf` files used by the tests are synthetic chromatograms
  written by `test_fixtures::scf_bytes`: absolute 16-bit channels and 12-byte base records whose
  called bases are reads of plasmids from the biosamples collection (`third_party/biosamples`).
  The ABI traces in the tests are the collection's public files `abi/310.ab1`, `abi/3100.ab1` and
  `abi/3730.ab1`; a small ABIF writer in the unit tests covers a trace without `FWO_`.

## Substitution matrices

- `assets/matrices/` contains the canonical published scoring tables: BLOSUM62 and PAM250 (as
  distributed by NCBI BLAST) and the standard DNA tables DNAFULL and NUC44. Each file's header
  names its source; see `THIRD_PARTY_LICENSES.md`. The files use the common EMBOSS lower-triangle
  text layout (alphabet line followed by the lower triangle of the symmetric matrix) with `#`
  comment lines added for provenance.

## Gateway recombination sites

- BP and LR reactions are simulated from the published attachment-site sequences of the Gateway
  recombination system (attB1–6, attP1–6, attL1–6, attR1–6), which are scientific sequence data
  from the recombination literature and lambda phage sequence. `src/gateway.rs` recognises those
  sequences (including the common variants found in donor, entry and destination vectors) and
  performs a cut-and-join at the shared core; the recombination engine is GeneCraft's own code.
- The bundled donor/destination vectors and attB product are synthetic constructs built around the
  published site sequences; they are not copies of any commercial vector.

## Other biological data

- Restriction enzyme names, recognition sites and cut positions (`src/enzymes.rs`) are factual
  biochemical data of the kind catalogued in REBASE and the standard enzyme literature.
- CRISPR PAM patterns, codon tables, amino-acid properties and molecular-weight constants are
  standard published values.
- The feature/part library (`assets/common_features.tsv`) is derived from the feature annotations
  of two plasmids of the DNALinux/biosamples collection (MIT, pinned as the `third_party/biosamples`
  submodule): `genbank/pBAD30.gb` and `genbank/addgene-plasmid-11664-sequence-180430.gbk`. It holds
  20 curated entries, so "detect common features" finds those genes, promoters, origins and
  terminators again in an unannotated copy of either plasmid. No other third-party feature
  collection is included.

## Adding an interoperability feature

When adding support for another format or convention, describe here the public specification or
observation it rests on, keep the code original, and add test data built in code or read from
the biosamples collection (`third_party/biosamples` submodule) or from an asset recorded in
`assets/SOURCES.toml` with a redistributable license. Do not reverse-engineer proprietary
software to obtain format details, resources or sample data.
